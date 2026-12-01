from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "ci"))

import ferroui_studio_pages as pages


def _seed_site(site: Path) -> None:
    for rel in pages.REQUIRED_ASSETS:
        target = site / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        if rel == "index.html":
            target.write_text(
                '<!doctype html><html><head>'
                '<meta name="shadow-wasm-encoding" content="raw">'
                '<link rel="preload" href="./netdxf_ferroui_studio_browser.wasm" '
                'as="fetch" type="application/wasm" crossorigin>'
                '</head><body></body></html>\n',
                encoding="utf-8",
            )
        else:
            target.write_bytes(b"placeholder:" + rel.encode("utf-8"))
    # Synthetic compressible WASM-like payload
    (site / pages.WASM_FILENAME).write_bytes(b"\x00asm\x01\x00\x00\x00" + b"ABCD1234" * 4096)


class FerrouiStudioPagesTests(unittest.TestCase):
    def test_prepare_compresses_wasm_to_brotli_and_rewrites_index(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp) / "site"
            _seed_site(site)
            raw_size = (site / pages.WASM_FILENAME).stat().st_size

            pages.prepare(site, brotli_quality=4)

            self.assertFalse((site / pages.WASM_FILENAME).exists())
            self.assertTrue((site / pages.WASM_BR_FILENAME).is_file())
            br_size = (site / pages.WASM_BR_FILENAME).stat().st_size
            self.assertGreater(br_size, 0)
            self.assertLess(br_size, raw_size)

            html = (site / "index.html").read_text(encoding="utf-8")
            self.assertIn('<meta name="shadow-wasm-encoding" content="br">', html)
            self.assertIn('<link rel="preload" href="./netdxf_ferroui_studio_browser.wasm.br" as="fetch" crossorigin>', html)
            self.assertNotIn("netdxf_ferroui_studio_browser.wasm\"", html)

            manifest = json.loads((site / "studio-manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["wasmEncoding"], "br")
            self.assertEqual(manifest["wasmPublishedBytes"], br_size)
            self.assertEqual(manifest["wasmRawBytes"], raw_size)

            # Re-running prepare on an already-compressed site is idempotent.
            pages.prepare(site, brotli_quality=4)
            self.assertTrue((site / pages.WASM_BR_FILENAME).is_file())


if __name__ == "__main__":
    unittest.main()
