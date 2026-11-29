# netDxf · Shadow CAD Studio (Native FerroUI + FerroRibbon Desktop App)

Full native Rust desktop CAD studio powered by **netDxf**, **netDxf.Shadow**, **FerroUI** (`external/FerroUI` git submodule on `main`), and **FerroRibbon**.

## Features

- **Native `FerroRibbon` Chrome**:
  - `RibbonTitleBar` with custom vector App Logo menu, live document title/dirty badge, hosted `RibbonQuickAccessToolBar` (New, Open, Save, Undo, Redo, Fit, Workspace switcher), embedded live `RibbonSearchBox` (searching all ribbon controls + all 110 AutoCAD commands & aliases), `LOCAL CAD` badge, native `CUI` (`RibbonCustomizeDialog`), and Help (`F1`).
  - `RibbonApplicationMenu` with nested File/Sample/Open/Save/Export/Drawing Utilities/Close menus, quick-launch recent samples, search bar, and footer actions.
  - `Ribbon` with `Compact` density, adaptive `GroupByGroup` reduction, `CycleAll` minimize modes, floating groups (`CanFloatGroups`), right-click tab/panel visibility menu, `Alt` KeyTips, rich CAD `RibbonScreenTip`s, `RibbonSplitButton` drop-downs, `RibbonGroup::slide_out_items()` drawers, and inline Current Layer `RibbonComboBox`.
  - **9 Permanent Tabs** (`Home`, `Insert`, `Annotate`, `Graph`, `View`, `Manage`, `Output`, `Modules`, `Agents`) + **4 Reactive Contextual Tabs** (`Selection`, `Block Editor`, `Hatch Creation`, `Text Editor`).
  - Native `RibbonStatusBar` + interactive `RibbonZoomControl` slider.
- **Interactive CAD Viewport (`CadViewportControl`)**:
  - Vector rendering via FerroUI Skia `DrawingContext` + live `SkiaRaster` (`WriteableBitmap`) and SVG export modes.
  - Clickable top-left heading (`[+]`, Projection `Top / SE Iso / Perspective`, Backend toggle, Layout), clickable top-right View Compass + floating Navigation Bar, View Notices (Block Editor, Read-Only Snapshot, Active Edit Diff Preview), Toast notifications, Selection Cycling floating popup, and Right-Click Context Menu.
  - Full-viewport crosshair + pickbox, all **9 AutoCAD OSNAP modes** (Endpoint, Midpoint, Center, Quadrant, Intersection, Perpendicular, Nearest, Insertion, Tangent) + one-shot overrides (`END`/`MID`/`CEN`/etc.), `OTRACK` alignment guides, translucent Block/Symbol insertion ghost preview, full rubber-band previews (Line, Polyline, Rectangle, Polygon, Circle, 3-pt Arc curve, Ellipse curve, Spline, HatchPoly, Stretch crossing, Grip drag), and Edit Preview colored diff overlays.
- **Complete Draw, Modify & Precision Command Engine (110+ Commands)**:
  - Draw: `LINE`, `PLINE`, `RECTANG`, `POLYGON`, `CIRCLE`, `ARC`, `ELLIPSE`, `SPLINE`, `POINT`, `HATCH`, `HATCHPOLY`, `HATCHEDIT`, `TEXT`, `MTEXT`, `DIMLINEAR`, `DIMALIGNED`, `DIMANGULAR`, `DIMRADIUS`, `DIMDIAMETER`.
  - Modify: `MOVE`, `COPY`, `STRETCH`, `ROTATE`, `SCALE`, `MIRROR`, `OFFSET`, `TRIM`, `EXTEND`, `FILLET`, `CHAMFER`, `BREAK`, `BREAKATPOINT`, `ARRAY`, `ARRAYPOLAR`, `JOIN`, `EXPLODE`, `MATCHPROP`, `QSELECT`, `ERASE`.
  - Command Line with Up/Down history recall, `Tab` autocomplete, `Ctrl+F2` full Text Window, and arithmetic coordinate evaluation (`10+5,20*2`, `@50<45`, `pi*10`).
- **All 14 Dockable Palettes** (Right, Left, or simultaneous Dual dock + resizable width):
  `Properties` (with Drawing Summary & Quick Select), `Layers` (with ACI colors, Isolate/Unisolate, Layer States & LAS Transfer), `Blocks` (`BEDIT`/`BSAVE`/`BCLOSE`/`BATTMAN`/`EATTEDIT`/`ATTSYNC`/Library), `Symbols` (P&ID / Electrical / Piping with Scale & Rotation), `Explorer & Resources`, `Topology Graph`, `Reference Graph`, `Health & Purge`, `Discipline Modules` (4-tab Schedules/CSV, Validation, Connectivity, Symbols), `Workspaces & Branches` (Fork, Switch, Merge, Read-Only Snapshots, UI Profiles JSON), `Edit Previews`, `Workflows`, `Diagnostics`, and `Shadow Agents & MCP` (5-tab Chat, 22-tool MCP Catalog, Local stdio RPC Host, `@Ref` Context, Settings).
- **File I/O & Persistence**:
  - Cross-platform native Open/Save pickers, DXF ASCII/Binary/R12, DWG import, SVG, PNG (1600×1000 Skia raster), Shadow Snapshot JSON, Schedule CSV, SHX font loading, and automatic preferences persistence to `~/.config/netdxf-shadow-studio/preferences.json`.

## Prerequisites

Initialize the `external/FerroUI` submodule if cloning fresh:

```sh
git submodule update --init --recursive external/FerroUI
```

`FerroRibbon` requires Rust **1.93+** (configured via [rust-toolchain.toml](rust-toolchain.toml)).

## Run

```sh
cd rust/apps/ferroui-studio
cargo run -- --sample pid
```

Or from the repository root:

```sh
cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid
cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --file path/to/drawing.dxf
```

Headless/automated smoke test (exits cleanly after 2000 ms):

```sh
FERROUI_SMOKE_EXIT_MS=2000 cargo +1.93 run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid
```
