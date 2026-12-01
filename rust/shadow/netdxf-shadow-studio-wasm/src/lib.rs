//! FerroUI WebAssembly studio runtime bridge (`netDxf.Shadow.Studio.WebAssembly`).

#![forbid(unsafe_code)]

pub mod browser_agents;
pub mod browser_cad_routes;
pub mod browser_mcp;
pub mod browser_routes;
pub mod browser_runtime;
pub mod wasm_exports;

pub use browser_agents::*;
pub use browser_cad_routes::*;
pub use browser_mcp::*;
pub use browser_routes::*;
pub use browser_runtime::*;
pub use wasm_exports::*;
