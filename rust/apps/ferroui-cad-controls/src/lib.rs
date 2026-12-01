#![forbid(unsafe_code)]

//! Reusable FerroUI CAD controls and exact Shadow Studio visual design system.
//!
//! Provides:
//! - [`theme`]: Exact Shadow Studio dark graphite color palette, semantic tones, and brushes.
//! - [`icons`]: All 119 verbatim Shadow Studio SVG stroke icons (Ribbon/CAD, Shell/Status,
//!   Palette Docking, and Agent Workspace) rendered via viewBox-accurate `Viewbox -> Canvas -> Path`,
//!   plus `[viewbox=24;stroke=1.4;color=...]` specs for `FerroRibbon`.
//! - [`view_cube::CadViewCube`]: Interactive compass ring + metallic `TOP/ISO/PERSP`
//!   cube + Home hotspot + `WCS` indicator rendered natively via `DrawingContext`.
//! - [`ucs_triad::CadUcsTriad`]: Bottom-left 2D/3D `X`/`Y`/`Z` origin `□` UCS triad control.
//! - [`nav_bar`]: Floating translucent Fluent WinUI CAD viewport navigation bar.
//! - [`schematic`]: Vector schematic canvas (`CadSchematicCanvas`) for Topology Graph thumbnails,
//!   Reference DAGs, Discipline Connectivity schematics, and Edit Preview before/after comparisons.

pub mod icons;
pub mod nav_bar;
pub mod schematic;
pub mod theme;
pub mod ucs_triad;
pub mod view_cube;

pub use icons::{agent_icon, cad_icon, dock_icon, icon_tone_color, ribbon_icon_str, shell_icon};
pub use nav_bar::{cad_floating_nav_bar, cad_floating_nav_bar_with_state, NavBarCallbacks};
pub use schematic::{
    CadSchematicCanvas, SchematicEdge, SchematicModel, SchematicNode, SchematicSegment,
};
pub use ucs_triad::CadUcsTriad;
pub use view_cube::CadViewCube;
