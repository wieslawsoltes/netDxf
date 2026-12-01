//! Computes the trimmed `WinUITheme` unit table for `netdxf-ferroui-studio` so unused WinUI
//! controls (media players, cameras, calendars, ratings, managed about dialogs, etc.) are
//! dead-stripped by the linker on both desktop (`dist`) and WebAssembly (`browser`).

fn main() {
    ferroui_build::Build::from_env()
        .type_system(ferroui_build::TypeSystem::Model)
        .theme("WinUITheme")
        .run();
}
