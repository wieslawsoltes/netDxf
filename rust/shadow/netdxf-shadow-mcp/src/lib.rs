//! Model Context Protocol (MCP) server and CAD tool registry (`netDxf.Shadow.Mcp`).

#![forbid(unsafe_code)]

pub mod drawing_references;
pub mod dxf_type_catalog;
pub mod mcp_json_rpc_session;
pub mod mcp_schema_validator;
pub mod mcp_tool_registry;
pub mod shadow_json;
pub mod shadow_mcp_context;
pub mod shadow_mcp_server;
pub mod shadow_mcp_tools;
pub mod shadow_mcp_tools_drawing;
pub mod shadow_mcp_tools_editing;
pub mod shadow_mcp_tools_graph;

pub use drawing_references::*;
pub use dxf_type_catalog::*;
pub use mcp_json_rpc_session::*;
pub use mcp_schema_validator::*;
pub use mcp_tool_registry::*;
pub use shadow_json::*;
pub use shadow_mcp_context::*;
pub use shadow_mcp_server::*;
pub use shadow_mcp_tools::*;
pub use shadow_mcp_tools_drawing::*;
pub use shadow_mcp_tools_editing::*;
pub use shadow_mcp_tools_graph::*;
