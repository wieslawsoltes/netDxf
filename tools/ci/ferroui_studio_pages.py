#!/usr/bin/env python3
"""Prepare and verify the Rust FerroUI Studio WebAssembly site for GitHub Pages."""
from __future__ import annotations

import argparse
import functools
import hashlib
import http.server
import json
import mimetypes
from pathlib import Path
import socketserver
import subprocess
import threading
import time

ROOT = Path(__file__).resolve().parents[2]

REQUIRED_ASSETS = (
    "index.html",
    "main.js",
    "app.css",
    "favicon.svg",
    "ferroui.js",
    "ferroui-loader.js",
    "ferroui-sw.js",
    "storage.js",
    "netdxf-ferroui-studio-browser.js",
    "netdxf_ferroui_studio_browser.wasm",
    "assets/fonts/Inter-Regular.ttf",
    "assets/fonts/Inter-Medium.ttf",
    "assets/fonts/Inter-SemiBold.ttf",
    "assets/fonts/Inter-Bold.ttf",
)


def prepare(site: Path) -> None:
    if not site.is_dir():
        raise ValueError(f"Browser site directory does not exist: {site}")
    for rel in REQUIRED_ASSETS:
        if not (site / rel).is_file():
            raise ValueError(f"Missing required FerroUI browser site asset: {rel}")

    wasm_size = (site / "netdxf_ferroui_studio_browser.wasm").stat().st_size
    if wasm_size <= 0:
        raise ValueError("Published WebAssembly payload is empty.")

    (site / ".nojekyll").write_text("", encoding="utf-8")
    (site / "404.html").write_text(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">"
        "<title>Studio page not found</title>"
        "<h1>Page not found</h1>"
        "<p>Open the repository Pages root to launch netDxf Shadow Studio.</p></html>\n",
        encoding="utf-8",
    )

    commit = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
    ).strip()
    manifest = {
        "runtime": "ferroui-webassembly",
        "engine": "rust-ferroui",
        "commit": commit,
        "serverRequired": False,
        "entry": "index.html",
        "assets": [],
    }
    for file in sorted(site.rglob("*")):
        if file.is_file() and file.name != "studio-manifest.json":
            data = file.read_bytes()
            manifest["assets"].append(
                {
                    "path": file.relative_to(site).as_posix(),
                    "size": len(data),
                    "sha256": hashlib.sha256(data).hexdigest(),
                }
            )
    (site / "studio-manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    print(
        f"PASS: prepared {len(manifest['assets'])} FerroUI WebAssembly assets "
        f"(wasm={wasm_size:,} bytes, commit={commit[:12]})."
    )


class _SubpathHandler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, directory: str, prefix: str = "", **kwargs):
        self._prefix = prefix
        super().__init__(*args, directory=directory, **kwargs)

    def translate_path(self, path: str) -> str:
        clean = path.split("?", 1)[0].split("#", 1)[0]
        if self._prefix:
            if clean == self._prefix:
                clean = "/"
            elif clean.startswith(self._prefix + "/"):
                clean = clean[len(self._prefix) :]
            else:
                return str(Path(self.directory) / "__nonexistent_subpath__")
        return super().translate_path(clean)

    def guess_type(self, path: str) -> str:
        if path.endswith(".wasm"):
            return "application/wasm"
        if path.endswith(".js") or path.endswith(".mjs"):
            return "application/javascript"
        return super().guess_type(path)

    def log_message(self, format: str, *args) -> None:  # noqa: A002
        return


class _ReusableTcpServer(socketserver.TCPServer):
    allow_reuse_address = True


def _start_static_server(site: Path, prefix: str):
    mimetypes.add_type("application/wasm", ".wasm")
    mimetypes.add_type("application/javascript", ".js")
    handler = functools.partial(
        _SubpathHandler, directory=str(site), prefix=prefix
    )
    server = _ReusableTcpServer(("127.0.0.1", 0), handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, port


def verify(site: Path, screenshot: Path | None) -> None:
    from playwright.sync_api import sync_playwright

    for prefix in ("", "/netDxf"):
        server, port = _start_static_server(site, prefix)
        url = f"http://127.0.0.1:{port}{prefix}/"
        try:
            with sync_playwright() as p:
                browser = p.chromium.launch(
                    headless=True,
                    args=[
                        "--use-gl=angle",
                        "--use-angle=swiftshader",
                        "--enable-unsafe-swiftshader",
                    ],
                )
                context = browser.new_context(viewport={"width": 1440, "height": 900})
                page = context.new_page()
                page_errors: list[str] = []
                console_errors: list[str] = []
                http_errors: list[str] = []

                page.on("pageerror", lambda err: page_errors.append(str(err)))
                page.on(
                    "console",
                    lambda msg: console_errors.append(msg.text)
                    if msg.type == "error"
                    else None,
                )
                page.on(
                    "response",
                    lambda resp: http_errors.append(f"{resp.status} {resp.url}")
                    if resp.status >= 400
                    else None,
                )

                response = page.goto(url, wait_until="domcontentloaded", timeout=60000)
                assert response and response.ok, f"Failed to load {url}: {response}"

                page.wait_for_function(
                    "document.documentElement.dataset.shadowReady === 'true' || "
                    "Boolean(document.documentElement.dataset.shadowError)",
                    timeout=180000,
                )
                shadow_err = page.locator("html").get_attribute("data-shadow-error")
                assert not shadow_err, f"Studio startup error at {url}: {shadow_err}"

                page.wait_for_function(
                    "(() => {"
                    "  const c = document.querySelector('canvas');"
                    "  const s = document.querySelector('.ferroui-splash');"
                    "  return Boolean(c) && (!s || s.classList.contains('splash-close'));"
                    "})()",
                    timeout=120000,
                )
                time.sleep(1.5)

                canvas_box = page.locator("canvas").first.bounding_box()
                assert (
                    canvas_box and canvas_box["width"] >= 800 and canvas_box["height"] >= 500
                ), f"Unexpected canvas size at {url}: {canvas_box}"

                initial_state = json.loads(
                    page.evaluate("() => globalThis.shadowStudio.studioState()")
                )
                assert initial_state.get("ready") is True, initial_state
                assert initial_state.get("runtime") == "ferroui-webassembly", initial_state
                assert initial_state.get("entities", 0) > 0, initial_state
                assert initial_state.get("renderFrames", 0) >= 1, initial_state

                if screenshot and prefix == "":
                    screenshot.parent.mkdir(parents=True, exist_ok=True)
                    page.screenshot(path=str(screenshot))

                # Exercise live CAD commands & sysvars in the browser WASM runtime
                page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('FILLETRAD 4.25')")
                page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('NEW')")
                page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('L')")
                page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('0,0')")
                page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('20,0')")
                page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('20,20')")
                after_cmd = json.loads(
                    page.evaluate("() => globalThis.shadowStudio.studioExecuteCommand('C')")
                )
                assert abs(after_cmd.get("filletRadius", 0.0) - 4.25) < 1e-6, after_cmd
                assert after_cmd.get("entities") == 3, after_cmd

                # Exercise .scr CAD scripting in the browser WASM runtime
                script_src = (
                    "; browser verify script\n"
                    "NEW\n"
                    "CLAYER WALLS\n"
                    "PLINE 0,0 100,0 100,60 0,60 C\n"
                    "CIRCLE 50,30 12\n"
                    "ZE\n"
                )
                script_res = json.loads(
                    page.evaluate(
                        "(src) => globalThis.shadowStudio.studioRunScript(src)",
                        script_src,
                    )
                )
                assert script_res.get("completed") is True, script_res
                assert script_res.get("errorCount") == 0, script_res
                assert script_res.get("entities", 0) >= 2, script_res

                # Verify static manifest is served properly
                manifest = page.evaluate(
                    "async () => (await fetch('studio-manifest.json')).json()"
                )
                assert manifest.get("runtime") == "ferroui-webassembly", manifest
                assert manifest.get("serverRequired") is False, manifest

                # Ignore benign WebGL-to-Software2D fallback probe notices when headless GPU is absent
                fatal_console_errors = [
                    e
                    for e in console_errors
                    if "Failed to create render target for mode" not in e
                ]
                assert not http_errors, f"HTTP errors at {url}: {http_errors}"
                assert not page_errors, f"Page errors at {url}: {page_errors}"
                assert not fatal_console_errors, f"Console errors at {url}: {fatal_console_errors}"
                print(
                    f"PASS: verified FerroUI Studio Browser at {prefix or '/'} "
                    f"(frames={initial_state['renderFrames']}, kind={initial_state['renderKind']}, "
                    f"canvas={int(canvas_box['width'])}x{int(canvas_box['height'])}).",
                    flush=True,
                )
                context.close()
                browser.close()
        finally:
            server.shutdown()
            server.server_close()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare", type=Path, help="Prepare and validate GitHub Pages assets")
    parser.add_argument("--verify", type=Path, help="Verify built site in headless Chromium")
    parser.add_argument("--screenshot", type=Path, help="Optional screenshot output path")
    args = parser.parse_args()
    if not args.prepare and not args.verify:
        parser.error("Choose --prepare <dir> and/or --verify <dir>.")
    if args.prepare:
        prepare(args.prepare.resolve())
    if args.verify:
        verify(args.verify.resolve(), args.screenshot.resolve() if args.screenshot else None)


if __name__ == "__main__":
    main()
