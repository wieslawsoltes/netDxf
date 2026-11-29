# netDxf.Shadow FerroUI Desktop Studio

Standalone native desktop application wiring `netdxf-shadow-studio-ui` (`FerroStudioApp`),
`netdxf-shadow-studio-core`, and `netdxf-shadow-mcp` to the sibling `FerroUI` Rust UI framework.

This crate is intentionally excluded from `rust/Cargo.toml` so the core `netdxf` and `netdxf-shadow-*`
workspace builds and tests cleanly without requiring a local checkout of `FerroUI`.

## Prerequisites

Clone `FerroUI` alongside `netDxf`:

```text
<parent>/
  netDxf/
  FerroUI/
```

## Build & Run

```bash
cargo run --manifest-path rust/apps/ferroui-studio/Cargo.toml -- pid
```
