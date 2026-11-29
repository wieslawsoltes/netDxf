# netDxf · Shadow CAD Studio (Native FerroUI + FerroRibbon + FerroDock Desktop App)

Full native Rust desktop CAD studio matching the original `netDxf.Shadow.Studio.Web` graphite UX/UI design, powered by **netDxf**, **netDxf.Shadow**, **FerroUI** (`external/FerroUI` git submodule), **FerroRibbon**, **FerroDock**, and the reusable **`ferroui-cad-controls`** crate (`rust/apps/ferroui-cad-controls/`).

## Architecture & Highlights

- **Reusable `ferroui-cad-controls` Crate (`rust/apps/ferroui-cad-controls/`, `#![forbid(unsafe_code)]`)**:
  - Exact Shadow Studio graphite design system tokens (`#202328` titlebar, `#353A42` chrome, `#292E36` panels, `#2B3037` cards, `#20272F` viewport, `#202630` Agent workspace, `#68BAFF` accent, `#7BCBFF` Agent accent).
  - All **119 verbatim Shadow Studio SVG stroke icons** (`cad/ui.mjs`, `cad/workspace-shell.mjs`, `cad/palette-docking.mjs`, `agents/render.mjs`) with semantic tones (`#94CCEB` geometry, `#EDCF94` modify, `#C4B9EF` annotation, `#A3D5BC` resource, `#C4D0DE` utility) rendered crisply via `Viewbox -> Canvas -> shapes::Path` and `RibbonIcon::stroke_with_options`.
  - Native custom FerroUI controls: **`CadViewCube`** (`84×98` compass ring + metallic gradient cube + `WCS`), **`CadUcsTriad`** (`Y`/`X`/origin square), translucent **`cad_floating_nav_bar`**, light near-cursor **`cad_dynamic_input_hud`**, and **`CadSchematicCanvas`** (vector schematics for Topology Graph Overview, Reference DAG, and Before/After Edit Previews).
- **Native `FerroRibbon` & Shadow Studio Shell Chrome**:
  - `RibbonTitleBar` (`34px`) with multi-layer crimson `S` Application Menu badge, live document title/dirty indicator, hosted `RibbonQuickAccessToolBar` (New, Open, Save, Undo, Redo, Fit, Workspace switcher), embedded `RibbonSearchBox` (searching all ribbon controls + all 110 AutoCAD commands & aliases), `LOCAL CAD` badge, native `CUI` (`RibbonCustomizeDialog`), and Help (`F1`).
  - Toggleable **Classic CAD Menu Bar (`MENUBAR=1`)** with all 11 native FerroUI `Menu` / `MenuItem` dropdowns (`File`, `Edit`, `View`, `Insert`, `Format`, `Tools`, `Draw`, `Dimension`, `Modify`, `Window`, `Help`).
  - **9 Permanent Ribbon Tabs** (`Home`, `Insert`, `Annotate`, `Graph`, `View`, `Manage`, `Output`, `Modules`, `Agents`) + **4 Reactive Contextual Tabs** (`Selection`, `Block Editor`, `Hatch Creation`, `Text Editor`), `RibbonApplicationMenu`, `RibbonSplitButton`s, `RibbonGroup::slide_out_items()`, and inline Current Layer `RibbonComboBox`.
  - Shadow Studio **Document Bar** (`#drawing-list` switcher, `#3F4855`/`#63B8EE` document tabs, `+` New, dedicated `Agents` launcher badge, `Workspaces`, `Dock`, Palettes toggle, and Clean Screen toggle).
  - Native **`RibbonStatusBar`** + **`RibbonZoomControl`** with 8 SVG drafting aid toggles, **9-mode OSNAP `MenuFlyout`**, **4-bit `LOCKUI` `MenuFlyout`**, Status Bar Customize `MenuFlyout`, and green `Local` status badge.
- **Native `FerroDock` Workspace & Independent Shadow Agent Dock**:
  - Real `FerroDock` `DockControl` (`DockFluentTheme` `Compact` + Shadow Studio graphite tokens, `ControlRecycling`, and `ManagedHostWindow` in-window floating) supporting drag-and-drop docking, directional splitting, tab reordering, native Auto-Hide pinning, proportional splitters, and JSON layout export/import (`WorkspaceTransfer`).
  - All 13 CAD palettes (`Properties`, `Layers`, `Blocks`, `Symbols`, `Explorer`, `Graph`, `References`, `Health`, `Modules`, `Workspaces`, `Edit Previews`, `Workflows`, `Diagnostics`) plus an independent toggleable **Shadow Agent** `ToolDock` (`#202630`, `+ New`, `Chat`, `MCP (22)`, `Local RPC`, `Context`, `Settings`).
- **Interactive CAD Viewport (`CadViewportControl`) & Real-World DXF Rendering Parity**:
  - Frustum-culled vector rendering via FerroUI Skia `DrawingContext` (multi-contour `EvenOdd`/`NonZero` solid hatches, scanline-clipped pattern hatches, analytic `StrokePattern` dashes, mm-to-96dpi lineweights, rotated world-scaled `RichTextLayout` with `%%u`/`%%o`/`%%k` rules, OCS `Normal` transforms, `ByLayer`/`ByBlock` style inheritance, and anonymous `*D` dimension block expansion) + live `SkiaRaster` (`WriteableBitmap`) and SVG export modes.
  - Full-viewport crosshair + pickbox, all **9 AutoCAD OSNAP modes**, `OTRACK` alignment guides, translucent Block/Symbol insertion ghost preview, full rubber-band previews, Edit Preview colored diff overlays, and modal managers (`LayerFilters`, `LinetypeManager`, `TextStyleManager`, `AnnotationScale`, `CUI`, `BlockManager`, `Preferences`, `Shortcuts`, etc.).

## Prerequisites

Initialize the `external/FerroUI` submodule if cloning fresh:

```sh
git submodule update --init --recursive external/FerroUI
```

`FerroRibbon` requires Rust **1.93+** (configured via [rust-toolchain.toml](rust-toolchain.toml)).

## Run

```sh
cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid
cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --file path/to/drawing.dxf
```

## CLI Flags & Visual Verification

```sh
# Open a specific sample, initial palette, and independent Shadow Agent dock
cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- \
  --sample electrical --palette explorer --agent-open

# Render a live macOS screenshot via RenderTargetBitmap and exit cleanly
cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- \
  --sample pid --palette graph --screenshot /tmp/studio_graph.png

# Headless/automated smoke test (exits cleanly after 2000 ms)
FERROUI_SMOKE_EXIT_MS=2000 cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid
```
