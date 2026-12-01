#!/usr/bin/env python3
"""Prepare a minimal ICU 68 common data package (icudt68l.dat) for FerroUI browser builds.

FerroRibbon.Platform links Emscripten's ICU 68 port on wasm32-unknown-emscripten for
command-search collation (`ucol_open_68` / `usearch_openFromCollator_68`) and localized
number formatting (`unum_open_68`). Emscripten's upstream `icudt68l.dat` is 28.57 MB
because it includes legacy charset converters (.cnv), CJK/Thai break dictionaries (brkitr),
timezones (zone), currencies (curr), language/region/unit display names, transliterators,
and rule-based number spelling tables that FerroRibbon never queries.

This script:
1. Ensures `embuilder build icu` (or `icu-mt` with `--threads`) has populated Emscripten's
   native cache with the real ICU static libraries.
2. Reads the upstream `icudt68l.dat` common data package and writes a spec-compliant
   little-endian ICU 68 `.dat` package containing only the Unicode properties, normalization,
   collation, and locale number-format tables needed by FerroRibbon.
3. Stages the filtered `icudt68l.dat` and original ICU `LICENSE` under
   `<out>/icu/icu/source/data/in/` so `EM_PORTS=<out>` feeds the smaller data file to
   `FerroRibbon.Platform/build.rs` without modifying the `external/FerroUI` submodule.
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys

ICU_MAGIC = (0xDA, 0x27)
ICU_COMMON_DATA_FORMAT = b"CmnD"

# Root Unicode property / normalization tables required by ICU collation and number formats.
CORE_ROOT_FILES = frozenset(
    {
        "nfc.nrm",
        "nfkc.nrm",
        "nfkc_cf.nrm",
        "uprops.icu",
        "ucase.icu",
        "ubidi.icu",
        "ulayout.icu",
        "numberingSystems.res",
        "pool.res",
        "res_index.res",
        "likelySubtags.res",
        "metadata.res",
        "supplementalData.res",
    }
)

# Locale number-formatting bundles retained (covers major Western, European, East Asian, and RTL locales).
NUMBER_LOCALES = frozenset(
    {
        "root",
        "en",
        "en_US",
        "en_GB",
        "en_AU",
        "en_CA",
        "en_001",
        "en_150",
        "en_US_POSIX",
        "de",
        "de_DE",
        "de_AT",
        "de_CH",
        "fr",
        "fr_FR",
        "fr_CA",
        "fr_CH",
        "es",
        "es_ES",
        "es_MX",
        "es_419",
        "it",
        "it_IT",
        "pl",
        "pl_PL",
        "pt",
        "pt_BR",
        "pt_PT",
        "nl",
        "nl_NL",
        "sv",
        "sv_SE",
        "nb",
        "da",
        "fi",
        "cs",
        "sk",
        "hu",
        "ro",
        "ru",
        "ru_RU",
        "uk",
        "tr",
        "el",
        "ja",
        "ja_JP",
        "ko",
        "ko_KR",
        "zh",
        "zh_Hans",
        "zh_Hans_CN",
        "zh_Hant",
        "zh_Hant_TW",
        "zh_CN",
        "zh_TW",
        "ar",
        "he",
        "hi",
        "vi",
        "th",
        "id",
    }
)

# Collation rules retained alongside the full DUCET root table (`coll/ucadata.icu` + `coll/root.res`).
# CJK/other locales fall back cleanly to `coll/root.res` without embedding ~1.4 MB of CJK stroke tables.
COLL_LOCALES = frozenset(
    {
        "root",
        "en",
        "en_US",
        "en_GB",
        "en_US_POSIX",
        "de",
        "de_AT",
        "de_CH",
        "fr",
        "fr_CA",
        "es",
        "it",
        "pl",
        "pt",
        "nl",
        "sv",
        "nb",
        "da",
        "fi",
        "cs",
        "sk",
        "hu",
        "ro",
        "ru",
        "uk",
        "tr",
        "el",
    }
)


def should_keep_entry(entry_name: str) -> bool:
    """Return True if an ICU common-data TOC entry is needed for FerroRibbon collation/numbers."""
    sub = entry_name.split("/", 1)[1] if "/" in entry_name else entry_name
    if "/" not in sub:
        if sub in CORE_ROOT_FILES:
            return True
        if sub.endswith(".res"):
            return sub[:-4] in NUMBER_LOCALES
        return False
    category, rest = sub.split("/", 1)
    if category == "coll":
        if rest in ("ucadata.icu", "invuca.icu", "res_index.res", "root.res"):
            return True
        if rest.endswith(".res"):
            return rest[:-4] in COLL_LOCALES
    return False


def parse_icu_dat(raw: bytes) -> tuple[bytes, list[tuple[str, bytes]]]:
    """Parse a little-endian ICU common data (.dat) image into (header_bytes, [(name, payload)])."""
    if len(raw) < 24:
        raise ValueError(f"ICU data file too small ({len(raw)} bytes)")
    header_size, magic1, magic2 = struct.unpack_from("<HBB", raw, 0)
    if (magic1, magic2) != ICU_MAGIC:
        raise ValueError(f"Invalid ICU DataHeader magic: ({magic1:#x}, {magic2:#x})")
    _, _, is_big_endian, _, _, _ = struct.unpack_from("<HHBBBB", raw, 4)
    if is_big_endian != 0:
        raise ValueError("Expected little-endian ICU common data image (icudt68l.dat)")
    data_format = raw[12:16]
    if data_format != ICU_COMMON_DATA_FORMAT:
        raise ValueError(f"Unexpected ICU data format: {data_format!r}")
    if header_size > len(raw) - 4:
        raise ValueError(f"Invalid ICU header_size: {header_size}")

    count = struct.unpack_from("<I", raw, header_size)[0]
    toc_entries: list[tuple[str, int]] = []
    for i in range(count):
        name_off, data_off = struct.unpack_from("<II", raw, header_size + 4 + i * 8)
        abs_name = header_size + name_off
        end_name = raw.index(b"\x00", abs_name)
        name = raw[abs_name:end_name].decode("ascii")
        toc_entries.append((name, data_off))

    # Compute each payload's byte slice using sorted data offsets (preserving trailing alignment).
    by_off = sorted(toc_entries, key=lambda item: item[1])
    payloads: dict[str, bytes] = {}
    for idx, (name, data_off) in enumerate(by_off):
        abs_start = header_size + data_off
        abs_end = (
            header_size + by_off[idx + 1][1]
            if idx + 1 < len(by_off)
            else len(raw)
        )
        if abs_end < abs_start or abs_end > len(raw):
            raise ValueError(f"Corrupt ICU entry offset for {name}: {abs_start}..{abs_end}")
        payloads[name] = raw[abs_start:abs_end]

    ordered = [(name, payloads[name]) for name, _ in toc_entries]
    return raw[:header_size], ordered


def _align16(value: int) -> int:
    return (value + 15) & ~15


def build_icu_dat(header: bytes, entries: list[tuple[str, bytes]]) -> bytes:
    """Serialize a spec-compliant, 16-byte-aligned, sorted ICU common data (.dat) image."""
    header_size = len(header)
    if header_size % 16 != 0:
        raise ValueError(f"ICU DataHeader size must be 16-byte aligned, got {header_size}")

    sorted_entries = sorted(entries, key=lambda item: item[0].encode("ascii"))
    count = len(sorted_entries)

    # Offsets inside the UDataOffsetTOC are relative to the start of the TOC (right after header).
    toc_bytes_len = 4 + count * 8
    name_offsets: list[int] = []
    names_blob = bytearray()
    cur_name_off = toc_bytes_len
    for name, _ in sorted_entries:
        name_offsets.append(cur_name_off)
        encoded = name.encode("ascii") + b"\x00"
        names_blob.extend(encoded)
        cur_name_off += len(encoded)

    # Pad between name table and first payload so (header_size + data_off) is 16-byte aligned.
    data_start_rel = _align16(cur_name_off)
    names_padding = bytes(data_start_rel - cur_name_off)

    data_offsets: list[int] = []
    data_blob = bytearray()
    cur_data_off = data_start_rel
    for _, payload in sorted_entries:
        data_offsets.append(cur_data_off)
        data_blob.extend(payload)
        padded_len = _align16(len(payload))
        if padded_len > len(payload):
            data_blob.extend(bytes(padded_len - len(payload)))
        cur_data_off += padded_len

    out = bytearray()
    out.extend(header)
    out.extend(struct.pack("<I", count))
    for name_off, data_off in zip(name_offsets, data_offsets):
        out.extend(struct.pack("<II", name_off, data_off))
    out.extend(names_blob)
    out.extend(names_padding)
    out.extend(data_blob)
    return bytes(out)


def filter_icu_dat_file(src: Path, dst: Path) -> tuple[int, int, int, int]:
    """Filter an ICU .dat file and write the minimal package to `dst`."""
    raw = src.read_bytes()
    header, all_entries = parse_icu_dat(raw)
    kept = [(name, payload) for name, payload in all_entries if should_keep_entry(name)]
    if not kept:
        raise ValueError(f"No entries matched filter in {src}")
    filtered = build_icu_dat(header, kept)
    # Self-verify round-trip parse of the generated package.
    _, verified = parse_icu_dat(filtered)
    if len(verified) != len(kept):
        raise ValueError("Round-trip verification of filtered ICU data failed")
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(filtered)
    return len(raw), len(filtered), len(all_entries), len(kept)


def stage_emscripten_icu(out_dir: Path, threads: bool = False) -> Path:
    """Build Emscripten's ICU port into the real cache and stage minimal icudt68l.dat in `out_dir`."""
    port = "icu-mt" if threads else "icu"
    # Run embuilder WITHOUT any overridden EM_PORTS so Emscripten builds and caches real libicu_*.a.
    clean_env = dict(os.environ)
    clean_env.pop("EM_PORTS", None)

    subprocess.run(["embuilder", "build", port], check=True, env=clean_env)
    cache_dir = Path(
        subprocess.check_output(["em-config", "CACHE"], text=True, env=clean_env).strip()
    )
    src_ports = cache_dir / "ports"
    src_root = src_ports / "icu" / "icu"
    src_dat = src_root / "source" / "data" / "in" / "icudt68l.dat"
    src_license = src_root / "LICENSE"
    src_url_stamp = src_ports / "icu" / ".emscripten_url"
    src_zip = src_ports / "icu.zip"
    if not src_dat.is_file():
        raise FileNotFoundError(f"Missing Emscripten ICU data at {src_dat}")
    if not src_license.is_file():
        raise FileNotFoundError(f"Missing Emscripten ICU LICENSE at {src_license}")

    dst_root = out_dir / "icu" / "icu"
    dst_dat = dst_root / "source" / "data" / "in" / "icudt68l.dat"
    dst_license = dst_root / "LICENSE"

    before_bytes, after_bytes, before_count, after_count = filter_icu_dat_file(src_dat, dst_dat)
    dst_license.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src_license, dst_license)

    # Preserve Emscripten's port URL stamp and archive link so subsequent `embuilder build icu`
    # calls inside `FerroRibbon.Platform/build.rs` recognize the port as already unpacked and do
    # not re-extract the full 28.57 MB upstream `icudt68l.dat` over our filtered package.
    if src_url_stamp.is_file():
        shutil.copy2(src_url_stamp, out_dir / "icu" / ".emscripten_url")
    if src_zip.is_file():
        dst_zip = out_dir / "icu.zip"
        if not dst_zip.exists():
            try:
                os.symlink(src_zip, dst_zip)
            except OSError:
                shutil.copy2(src_zip, dst_zip)

    # Verify idempotence: `embuilder build <port>` under EM_PORTS=<out_dir> must not overwrite dst_dat.
    verify_env = dict(os.environ)
    verify_env["EM_PORTS"] = str(out_dir)
    subprocess.run(["embuilder", "build", port], check=True, env=verify_env)
    if dst_dat.stat().st_size != after_bytes:
        raise RuntimeError(
            f"embuilder overwrote staged ICU data ({dst_dat.stat().st_size} != {after_bytes})"
        )

    saved = before_bytes - after_bytes
    pct = (saved / before_bytes) * 100.0 if before_bytes else 0.0
    print(
        f"PASS: staged minimal ICU 68 data at {dst_dat} "
        f"({after_count}/{before_count} entries, "
        f"{before_bytes / 1e6:.2f} MB -> {after_bytes / 1e6:.2f} MB, "
        f"saved {saved / 1e6:.2f} MB / {pct:.1f}%).",
        file=sys.stderr,
    )
    return out_dir


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        type=Path,
        required=True,
        help="Staging directory to pass as EM_PORTS when running build-browser.sh",
    )
    parser.add_argument(
        "--threads",
        action="store_true",
        help="Ensure the threaded Emscripten ICU port (icu-mt) is built instead of icu",
    )
    args = parser.parse_args(argv)
    staged = stage_emscripten_icu(args.out.resolve(), threads=args.threads)
    print(staged)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
