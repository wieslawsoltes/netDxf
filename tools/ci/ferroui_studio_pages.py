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
import sys
import threading
import time

ROOT = Path(__file__).resolve().parents[2]

WASM_FILENAME = "netdxf_ferroui_studio_browser.wasm"
WASM_BR_FILENAME = "netdxf_ferroui_studio_browser.wasm.br"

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
    "assets/fonts/Inter-Regular.ttf",
    "assets/fonts/Inter-Medium.ttf",
    "assets/fonts/Inter-SemiBold.ttf",
    "assets/fonts/Inter-Bold.ttf",
    "vendor/brotli/brotli_dec_wasm.js",
    "vendor/brotli/brotli_dec_wasm_bg.wasm",
    "vendor/brotli/LICENSE-MIT.txt",
)


def compress_wasm_brotli(src: Path, dst: Path, quality: int = 11) -> int:
    """Compress `src` to `dst` using Node's built-in Brotli compressor (no external deps)."""
    if not (0 <= quality <= 11):
        raise ValueError(f"Brotli quality must be 0..=11, got {quality}")
    script = (
        "const fs=require('node:fs'), zlib=require('node:zlib');"
        "const [src, dst, q] = process.argv.slice(1);"
        "const raw = fs.readFileSync(src);"
        "const br = zlib.brotliCompressSync(raw, { params: {"
        "  [zlib.constants.BROTLI_PARAM_QUALITY]: Number(q),"
        "  [zlib.constants.BROTLI_PARAM_SIZE_HINT]: raw.length,"
        "} });"
        "fs.writeFileSync(dst, br);"
    )
    subprocess.run(
        ["node", "-e", script, str(src), str(dst), str(quality)],
        check=True,
    )
    size = dst.stat().st_size
    if size <= 0:
        raise ValueError(f"Brotli output is empty: {dst}")
    return size


def rewrite_index_for_brotli(index_path: Path) -> None:
    """Configure `index.html` to preload and stream-decode `netdxf_ferroui_studio_browser.wasm.br`."""
    html = index_path.read_text(encoding="utf-8")
    encoding_meta_raw = '<meta name="shadow-wasm-encoding" content="raw">'
    encoding_meta_br = '<meta name="shadow-wasm-encoding" content="br">'
    if encoding_meta_raw in html:
        html = html.replace(encoding_meta_raw, encoding_meta_br, 1)
    elif encoding_meta_br not in html:
        raise ValueError("index.html is missing <meta name=\"shadow-wasm-encoding\" ...>")

    preload_raw = (
        '<link rel="preload" href="./netdxf_ferroui_studio_browser.wasm" '
        'as="fetch" type="application/wasm" crossorigin>'
    )
    preload_br = (
        '<link rel="preload" href="./netdxf_ferroui_studio_browser.wasm.br" '
        'as="fetch" crossorigin>'
    )
    if preload_raw in html:
        html = html.replace(preload_raw, preload_br, 1)
    elif preload_br not in html:
        raise ValueError("index.html is missing the WebAssembly preload link")

    index_path.write_text(html, encoding="utf-8")


def prepare(site: Path, *, brotli_quality: int = 11, keep_raw_wasm: bool = False) -> None:
    if not site.is_dir():
        raise ValueError(f"Browser site directory does not exist: {site}")
    for rel in REQUIRED_ASSETS:
        if not (site / rel).is_file():
            raise ValueError(f"Missing required FerroUI browser site asset: {rel}")

    wasm_path = site / WASM_FILENAME
    wasm_br_path = site / WASM_BR_FILENAME

    wasm_encoding = "raw"
    raw_wasm_size = 0
    published_wasm_size = 0

    if brotli_quality > 0:
        if wasm_path.is_file():
            raw_wasm_size = wasm_path.stat().st_size
            if raw_wasm_size <= 0:
                raise ValueError("Published WebAssembly payload is empty.")
            published_wasm_size = compress_wasm_brotli(wasm_path, wasm_br_path, quality=brotli_quality)
            if not keep_raw_wasm:
                wasm_path.unlink()
        elif wasm_br_path.is_file():
            published_wasm_size = wasm_br_path.stat().st_size
            if published_wasm_size <= 0:
                raise ValueError("Published Brotli WebAssembly payload is empty.")
        else:
            raise ValueError(
                f"Missing WebAssembly payload: expected {WASM_FILENAME} or {WASM_BR_FILENAME}"
            )
        rewrite_index_for_brotli(site / "index.html")
        wasm_encoding = "br"
    else:
        if not wasm_path.is_file():
            raise ValueError(f"Missing required FerroUI browser site asset: {WASM_FILENAME}")
        raw_wasm_size = wasm_path.stat().st_size
        published_wasm_size = raw_wasm_size
        if published_wasm_size <= 0:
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
        "defaultRenderer": "ProGPU",
        "commit": commit,
        "serverRequired": False,
        "entry": "index.html",
        "wasmEncoding": wasm_encoding,
        "wasmPublishedBytes": published_wasm_size,
        "assets": [],
    }
    if raw_wasm_size > 0:
        manifest["wasmRawBytes"] = raw_wasm_size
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
        f"(encoding={wasm_encoding}, wasm={published_wasm_size:,} bytes"
        + (f", raw={raw_wasm_size:,} bytes" if raw_wasm_size else "")
        + f", commit={commit[:12]})."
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
        if path.endswith(".br"):
            return "application/octet-stream"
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


def _chromium_launch_args() -> list[str]:
    """Chromium flags matching `external/FerroUI/scripts/browser/harness.mjs` for WebGPU + WebGL2."""
    args = [
        "--enable-unsafe-webgpu",
        "--enable-unsafe-swiftshader",
        "--use-gl=angle",
        "--use-angle=swiftshader",
        "--ignore-gpu-blocklist",
    ]
    if sys.platform.startswith("linux"):
        args.extend(
            [
                "--enable-features=Vulkan",
                "--use-vulkan=swiftshader",
                "--use-webgpu-adapter=swiftshader",
                "--disable-dev-shm-usage",
            ]
        )
    return args


def verify(site: Path, screenshot: Path | None) -> None:
    from playwright.sync_api import sync_playwright

    for prefix in ("", "/netDxf"):
        server, port = _start_static_server(site, prefix)
        url = f"http://127.0.0.1:{port}{prefix}/"
        try:
            with sync_playwright() as p:
                browser = p.chromium.launch(
                    headless=True,
                    args=_chromium_launch_args(),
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
                assert initial_state.get("renderKind") in ("webgpu", "webgl", "software"), initial_state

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
                    f"(backend={initial_state.get('renderBackend')}, kind={initial_state['renderKind']}, "
                    f"frames={initial_state['renderFrames']}, "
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
    parser.add_argument(
        "--brotli-quality",
        type=int,
        default=11,
        help="Brotli compression quality for .wasm.br (1..11, or 0 to disable)",
    )
    parser.add_argument(
        "--keep-raw-wasm",
        action="store_true",
        help="Retain the uncompressed .wasm beside .wasm.br during --prepare",
    )
    parser.add_argument("--verify", type=Path, help="Verify built site in headless Chromium")
    parser.add_argument("--screenshot", type=Path, help="Optional screenshot output path")
    args = parser.parse_args()
    if not args.prepare and not args.verify:
        parser.error("Choose --prepare <dir> and/or --verify <dir>.")
    if args.prepare:
        prepare(
            args.prepare.resolve(),
            brotli_quality=args.brotli_quality,
            keep_raw_wasm=args.keep_raw_wasm,
        )
    if args.verify:
        verify(args.verify.resolve(), args.screenshot.resolve() if args.screenshot else None)


if __name__ == "__main__":
    main()
