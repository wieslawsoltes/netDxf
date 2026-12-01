"""Check consolidated workflow routing, dependencies and publication boundaries."""
import ast
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / '.github/workflows'


def job(text, name):
    match = re.search(r'^  ' + re.escape(name) + r':\n(.*?)(?=^  [\w-]+:\n|\Z)', text.split('jobs:\n', 1)[1], re.M | re.S)
    if match is None:
        raise AssertionError('Missing job: ' + name)
    return match[1]


def gate(section):
    match = re.search(r'^    if: (.+)$', section, re.M)
    if match is None:
        raise AssertionError('Missing job gate')
    return match[1]


def evaluate(expression, values):
    """Evaluate only the Boolean/attribute subset used by the real routing gates."""
    expression = expression.replace('&&', ' and ').replace('||', ' or ')
    expression = re.sub(r'!(?!=)', 'not ', expression)
    def visit(node):
        if isinstance(node, ast.Constant): return node.value
        if isinstance(node, ast.Name): return values[node.id]
        if isinstance(node, ast.Attribute): return visit(node.value)[node.attr]
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.Not): return not visit(node.operand)
        if isinstance(node, ast.BoolOp):
            operands = [bool(visit(value)) for value in node.values]
            return all(operands) if isinstance(node.op, ast.And) else any(operands)
        if isinstance(node, ast.Compare) and len(node.ops) == 1:
            left, right = visit(node.left), visit(node.comparators[0])
            if isinstance(node.ops[0], ast.Eq): return left == right
            if isinstance(node.ops[0], ast.NotEq): return left != right
        raise AssertionError('Unsupported gate syntax: ' + ast.dump(node))
    return bool(visit(ast.parse(expression, mode='eval').body))


class CoreWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.build = (WORKFLOWS / 'ci-build.yml').read_text()
        self.release = (WORKFLOWS / 'release.yml').read_text()
        self.pages = (WORKFLOWS / 'shadow-studio-pages.yml').read_text()

    def test_two_core_workflows_plus_pages_and_valid_local_calls(self):
        names = {p.name for p in WORKFLOWS.iterdir() if p.suffix in ('.yml', '.yaml')}
        # Keep the two package/release workflows and explicitly allow the isolated Pages job.
        # An unknown workflow must still fail this inventory contract.
        self.assertEqual({'ci-build.yml', 'release.yml', 'shadow-studio-pages.yml'}, names)
        for text in (self.build, self.release, self.pages):
            for path in re.findall(r'uses: (\./\.github/workflows/[^\s]+)', text):
                self.assertTrue((ROOT / path).is_file(), path)
            self.assertNotIn('dxf-conformance.yml', text)
            self.assertNotIn('nuget-publish.yml', text)
            self.assertNotIn('pull_request_target:', text)

    def test_core_ci_handles_pr_queue_and_main_push_without_path_filters(self):
        triggers = self.build.split('on:\n', 1)[1].split('permissions:', 1)[0]
        self.assertIn('  push:\n    branches: [netstandard]\n', triggers)
        self.assertIn('  pull_request:\n    branches: [netstandard]\n', triggers)
        merge_group = re.search(r'^  merge_group:\n((?:    .*\n)+)', triggers, re.M)
        self.assertIsNotNone(merge_group)
        self.assertEqual('    types: [checks_requested]\n    branches: [netstandard]\n', merge_group[1])
        self.assertIn('  workflow_call:', triggers)
        self.assertNotIn('paths:', triggers)
        release_triggers = self.release.split('on:\n', 1)[1].split('permissions:', 1)[0]
        self.assertNotIn('pull_request:', release_triggers)
        self.assertNotIn('merge_group:', release_triggers)
        self.assertIn("  push:\n    tags: ['v[0-9]*']", release_triggers)
        self.assertIn('  release:\n    types: [published]', release_triggers)

    def test_validation_concurrency_and_release_plan_wiring(self):
        concurrency = self.release.split('concurrency:\n', 1)[1].split('jobs:\n', 1)[0]
        self.assertEqual("  group: release-${{ github.event.release.tag_name || github.ref }}\n  cancel-in-progress: false\n", concurrency)
        self.assertIn("cancel-in-progress: ${{ github.event_name == 'pull_request' || github.event_name == 'merge_group' }}", self.build)
        plan = job(self.release, 'plan')
        self.assertIn("DRY_RUN: ${{ github.event_name == 'pull_request' || github.event_name == 'merge_group' || (github.event_name == 'workflow_dispatch' && inputs.dry_run) }}", plan)
        self.assertIn('EXPECTED_SHA: ${{ github.sha }}', plan)
        self.assertEqual("needs.plan.outputs.publish == 'true'", gate(job(self.release, 'github-release')))

    def test_pages_routes_only_declared_events_and_production_ref(self):
        triggers = self.pages.split('on:\n', 1)[1].split('permissions:', 1)[0]
        events = set(re.findall(r'^  ([\w-]+):', triggers, re.M))
        self.assertEqual({'push', 'pull_request', 'workflow_dispatch'}, events)
        for event in ('push', 'pull_request'):
            self.assertIn('  ' + event + ':\n    branches: [netstandard]\n    paths:', triggers)
        deploy = job(self.pages, 'deploy')
        expression = gate(deploy)
        for event in events:
            for ref in ('refs/heads/netstandard', 'refs/heads/feature/pages', 'refs/pull/252/merge', 'refs/tags/v1.0.0'):
                with self.subTest(event=event, ref=ref):
                    expected = ref == 'refs/heads/netstandard' and event in ('push', 'workflow_dispatch')
                    self.assertEqual(expected, evaluate(expression, {'github': {'event_name': event, 'ref': ref}}))
        self.assertIn('    needs: build\n', deploy)
        self.assertNotIn('always()', deploy)
        self.assertNotIn('continue-on-error:', self.pages)

    def test_pages_permissions_and_artifacts_are_isolated_from_package_release(self):
        permissions = self.pages.split('\npermissions:\n', 1)[1].split('\nconcurrency:', 1)[0]
        self.assertEqual('  contents: read', permissions.strip('\n'))
        build, deploy = job(self.pages, 'build'), job(self.pages, 'deploy')
        self.assertNotIn('permissions:', build)
        deploy_permissions = deploy.split('    permissions:\n', 1)[1].split('    environment:', 1)[0]
        self.assertEqual('      pages: write\n      id-token: write\n', deploy_permissions)
        self.assertIn('      name: github-pages\n', deploy)
        self.assertNotIn('secrets.', self.pages)
        self.assertNotIn('contents: write', self.pages)
        self.assertNotIn('dotnet pack', self.pages)
        self.assertNotIn('nuget push', self.pages)
        self.assertNotIn('uses: ./.github/workflows/', self.pages)
        # Upload only the standalone Rust FerroUI WASM application after build, asset and real-browser checks.
        wasm_build = build.index('external/FerroUI/scripts/build-browser.sh netdxf-ferroui-studio-browser')
        validate = build.index('python3 tools/ci/ferroui_studio_pages.py --prepare artifacts/ferroui-studio-browser')
        smoke_test = build.index('external/FerroUI/scripts/apps/smoke-site.mjs')
        browser_test = build.index('--verify artifacts/ferroui-studio-browser')
        upload_index = build.index('uses: actions/upload-pages-artifact@')
        self.assertLess(wasm_build, validate)
        self.assertLess(validate, smoke_test)
        self.assertLess(smoke_test, browser_test)
        self.assertLess(browser_test, upload_index)
        self.assertIn('FERROUI_BROWSER_WORKSPACE="$PWD/rust/apps"', build)
        self.assertNotIn('python tools/ci/shadow_studio_pages.py', build)
        upload = build.split('uses: actions/upload-pages-artifact@', 1)[1].split('      - name:', 1)[0]
        self.assertIn('          path: artifacts/ferroui-studio-browser\n', upload)

    def test_qualification_requires_tests_and_every_runtime(self):
        self.assertIn('needs: [conformance, runtime-evidence, shadow]', job(self.build, 'qualify'))
        self.assertIn('needs: runtime-smoke', job(self.build, 'runtime-evidence'))
        self.assertIn('needs: package', job(self.build, 'runtime-smoke'))
        self.assertIn('needs: build', job(self.build, 'package'))
        for name in ('qualify', 'runtime-evidence'):
            self.assertNotIn('always()', job(self.build, name))
        self.assertNotRegex(self.build, r'continue-on-error\s*:')
        self.assertIn('needs: [plan, build]', job(self.release, 'github-release'))
        release_build = job(self.release, 'build')
        self.assertIn('uses: ./.github/workflows/ci-build.yml', release_build)
        self.assertIn('    needs: plan\n', release_build)
        for text in (self.build, self.release, self.pages):
            jobs = dict(re.findall(r'^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)', text.split('jobs:\n', 1)[1], re.M | re.S))
            dependencies = {}
            for name, body in jobs.items():
                match = re.search(r'^    needs: (.+)$', body, re.M)
                dependencies[name] = re.findall(r'[\w-]+', match[1]) if match else []
                self.assertTrue(set(dependencies[name]) <= jobs.keys(), (name, dependencies[name]))
            def walk(name, active):
                self.assertNotIn(name, active, 'Cyclic job dependencies')
                for dependency in dependencies[name]: walk(dependency, active | {name})
            for name in jobs: walk(name, set())

    def test_no_duplicate_test_or_qualifier_execution(self):
        text = self.build + self.release + self.pages
        self.assertEqual(1, text.count('run: python tools/run_independent_verifiers.py artifacts/conformance'))
        self.assertEqual(1, text.count('run: python tools/ci/pipeline.py qualify'))
        self.assertEqual(1, text.count('run: dotnet run --project tests/netDxf.Conformance/'))
        self.assertEqual(1, text.count('python tools/ci/runtime_release.py capture'))

    def test_published_assets_do_not_rebuild_or_create_another_draft(self):
        plan = gate(job(self.release, 'plan'))
        publish = gate(job(self.release, 'publish-nuget'))
        for event in ('release', 'workflow_dispatch', 'push', 'pull_request', 'merge_group'):
            for opted_in in (True, False):
                for manual in (True, False):
                    values = {'github': {'event_name': event}, 'inputs': {'publish_nuget': manual},
                              'vars': {'NUGET_PUBLISH_ENABLED': 'true' if opted_in else 'false'}}
                    selected = evaluate(publish, values)
                    expected = opted_in and (event == 'release' or (event == 'workflow_dispatch' and manual))
                    self.assertEqual(expected, selected)
                    if selected:
                        self.assertFalse(evaluate(plan, values), 'Publication-only event would rebuild')
        self.assertNotIn('dotnet pack', job(self.release, 'publish-nuget'))
        self.assertIn('environment: nuget', job(self.release, 'publish-nuget'))
        self.assertIn('environment: release', job(self.release, 'github-release'))

    def test_nuget_manual_dry_run_cannot_push(self):
        section = job(self.release, 'publish-nuget').split('      - name: Publish the verified package', 1)[1]
        expression = re.search(r'^        if: (.+)$', section, re.M)[1]
        for event, dry, expected in (('release', True, True), ('workflow_dispatch', True, False), ('workflow_dispatch', False, True)):
            self.assertEqual(expected, evaluate(expression, {'github': {'event_name': event}, 'inputs': {'dry_run': dry}}))
        self.assertIn('default: true', self.release.split('      dry_run:', 1)[1].split('      publish_nuget:', 1)[0])
        self.assertIn('default: false', self.release.split('      publish_nuget:', 1)[1].split('permissions:', 1)[0])

    def test_credentials_and_pinned_actions_are_scoped(self):
        self.assertIn('permissions:\n  contents: read\n', self.build)
        self.assertNotIn('secrets.', self.build)
        self.assertNotIn('contents: write', self.build)
        self.assertEqual(1, self.release.count('contents: write'))
        self.assertNotIn('secrets.NUGET_API_KEY', self.release)
        self.assertNotIn('id-token: write', self.build)
        self.assertEqual(1, self.release.count('id-token: write'))
        publish = job(self.release, 'publish-nuget')
        self.assertIn('      contents: read\n      id-token: write\n', publish)
        self.assertIn('user: ${{ vars.NUGET_USER }}', publish)
        self.assertIn('NUGET_API_KEY: ${{ steps.nuget-login.outputs.NUGET_API_KEY }}', publish)
        self.assertNotIn('--skip-duplicate', publish)
        verification = publish.index('run: python tools/ci/publication.py')
        login = publish.index('uses: NuGet/login@')
        push = publish.index('dotnet nuget push')
        self.assertLess(verification, login)
        self.assertLess(login, push)
        for text in (self.build, self.release, self.pages):
            for action in re.findall(r'uses: ([^\s]+)', text):
                self.assertTrue(action.startswith('./.github/workflows/') or re.fullmatch(r'[\w.-]+/[\w./-]+@[0-9a-f]{40}', action), action)
            self.assertNotIn('persist-credentials: true', text)

    def test_nuget_dry_run_does_not_request_oidc_or_require_a_profile(self):
        publish = job(self.release, 'publish-nuget')
        for name in ('Require the NuGet trusted-publishing profile',
                     'Exchange GitHub OIDC for a short-lived NuGet key'):
            section = publish.split('      - name: ' + name, 1)[1].split('      - name:', 1)[0]
            expression = re.search(r'^        if: (.+)$', section, re.M)[1]
            for event, dry, expected in (('release', True, True), ('workflow_dispatch', True, False),
                                         ('workflow_dispatch', False, True)):
                self.assertEqual(expected, evaluate(expression, {'github': {'event_name': event}, 'inputs': {'dry_run': dry}}))

    def test_shadow_packages_are_consumed_before_sealing_the_release(self):
        package = job(self.build, 'package')
        pack = package.index('python tools/ci/pipeline.py pack --version "$VERSION"')
        consume = package.index('python tools/ci/pipeline.py shadow-smoke --version "$VERSION"')
        seal = package.index('python tools/ci/pipeline.py package --version "$VERSION"')
        self.assertLess(pack, consume)
        self.assertLess(consume, seal)


if __name__ == '__main__': unittest.main()
