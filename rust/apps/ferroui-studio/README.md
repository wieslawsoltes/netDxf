# netDxf.Shadow — Native FerroUI CAD Studio

Full native desktop CAD Studio application built with **FerroUI** and backed by the complete
Rust port of `netDxf` and all 32 `netDxf.Shadow` crates.

This crate is intentionally excluded from `rust/Cargo.toml` so the core `netdxf` and `netdxf-shadow-*`
workspace builds and tests cleanly without requiring a local sibling checkout of `FerroUI`.

## Features

- **Hardware-Accelerated Interactive CAD Viewport (`CadViewportControl`)**:
  - Direct FerroUI Skia vector rendering (`FerroUI Vector`) + toggleable `SkiaRenderBackend` `WriteableBitmap` raster mode (`Skia Raster`) + SVG export
  - Adaptive world grid & X/Y origin axes, filled hatch polygons (`StreamGeometry`), dashed linetypes, entity text labels, selection halos, draggable entity grips, topology graph overlay
  - Multi-point interactive drafting with rubber-band previews (`LINE`, `PLINE`, `RECTANG`, `CIRCLE`, `ARC`, `ELLIPSE`, `TEXT`, `MTEXT`, `DIMLINEAR`, `DIMALIGNED`, `DIMRADIUS`, `DIMDIAMETER`, `HATCH`, `INSERT`, discipline symbols)
  - Modify & Measure tools (`MOVE`, `COPY`, `ROTATE`, `SCALE`, `MIRROR`, `OFFSET`, `ERASE`, `DIST`, `AREA`) with full multi-step Undo/Redo
  - OSNAP (`Endpoint`, `Midpoint`, `Center`, `Grid`), `ORTHO`, `POLAR`, blue window & green crossing marquee selection, selection cycling (`Shift+Space`), UCS triad, view compass, and dynamic HUD
- **Full CAD Studio Chrome**:
  - Title bar with File menu, Quick Access toolbar, Workspace switcher, fuzzy Command Search (`Ctrl+K`), `LOCAL CAD` badge, and Help (`F1`)
  - Collapsible 8-tab Ribbon (`Home`, `Insert`, `Annotate`, `View`, `Manage`, `Analyze`, `Modules`, `Agents`)
  - Multi-document tab bar (`+` New, open multiple `.dxf`/`.dwg`/sample drawings simultaneously, Clean Screen `Ctrl+0`)
  - AutoCAD-style Command Line with history log (`F2`), autocomplete chips, and coordinate input (`10,20`, `@dx,dy`, `@dist<angle`)
  - Layout tabs (`Model` / Paper Space) and Status bar (live world cursor `X, Y, Z`, revision, zoom, drafting aid toggles, render backend switcher)
- **All 10 Dockable Palettes (Dock Left/Right)**:
  1. `PROPERTIES` — inspect & live-edit selected entity properties
  2. `LAYERS` — Layer Manager (create, filter, set current, On/Off, Freeze/Thaw, Lock/Unlock, Isolate/Unisolate, Layer States)
  3. `BLOCKS` — Block Library, create block from selection, Insert, Block Editor (`BEDIT`/`BSAVE`/`BCLOSE`)
  4. `SYMBOLS` — Discipline Symbol Library (P&ID, Electrical, Piping) with click-to-place vector geometry
  5. `EXPLORER` — Drawing Object Explorer with filter and select-and-zoom
  6. `GRAPH` — Topology & Object Reference Graph analysis + canvas overlay toggle
  7. `HEALTH` — Drawing Health audit & Purge unused objects
  8. `MODULES` — Discipline Modules (P&ID, Electrical, Piping) schedules, connectivity, and validation
  9. `WORKSPACES` — Immutable drawing snapshot branches + saved UI workspace layout profiles
  10. `AGENTS` — Shadow AI Agent chat, live runner for all 22 standard MCP tools, tool approvals, and external stdio JSON-RPC host (`shadow-agent-host`)

## Prerequisites

Clone `FerroUI` alongside `netDxf`:

```text
<parent>/
  netDxf/
  FerroUI/
```

## Build & Run

```bash
# Launch with built-in P&ID sample
cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --sample pid

# Launch opening a local DXF or DWG file
cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- --file path/to/drawing.dxf

# Automated desktop smoke launch (auto-closes after 2 seconds)
FERROUI_SMOKE_EXIT_MS=2000 cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml
```
