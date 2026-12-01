//! FerroUI-based CAD Studio UI shell replacing `netDxf.Shadow.Studio.Web`.

#![forbid(unsafe_code)]

pub mod ferro_studio_app;
pub mod ferro_studio_panel;
pub mod studio_advanced;
pub mod studio_command_catalog;
pub mod studio_controller;
pub mod studio_palettes_model;
pub mod studio_script;
pub mod studio_sysvars;
pub mod studio_web_assets;

pub use ferro_studio_app::*;
pub use ferro_studio_panel::*;
pub use studio_advanced::*;
pub use studio_command_catalog::*;
pub use studio_controller::*;
pub use studio_palettes_model::*;
pub use studio_script::*;
pub use studio_sysvars::*;
pub use studio_web_assets::*;
