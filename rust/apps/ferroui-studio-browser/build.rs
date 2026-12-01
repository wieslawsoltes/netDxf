//! Copies the Inter UI font files into `$OUT_DIR/browser-site/assets/fonts/` so `build-browser.sh`
//! ships them alongside the WebAssembly module as independently cacheable files fetched in parallel
//! with module download and streaming compilation (instead of embedding 1.88 MB inside `.wasm`).

use std::path::PathBuf;
use std::{env, fs};

const INTER_FONTS: &[&str] = &[
    "Inter-Regular.ttf",
    "Inter-Medium.ttf",
    "Inter-SemiBold.ttf",
    "Inter-Bold.ttf",
];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let src_dir = manifest_dir
        .join("../../../external/FerroUI/src/FerroUI.Fonts.Inter/Assets");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let dest_dir = out_dir.join("browser-site/assets/fonts");

    fs::create_dir_all(&dest_dir).expect("create browser-site/assets/fonts");
    for font in INTER_FONTS {
        let src = src_dir.join(font);
        assert!(src.is_file(), "missing Inter font asset: {}", src.display());
        println!("cargo::rerun-if-changed={}", src.display());
        fs::copy(&src, dest_dir.join(font)).expect("copy Inter font asset");
    }
}
