//! Agent Client Protocol (ACP) client (`netDxf.Shadow.Agents.Acp`).

#![forbid(unsafe_code)]

pub mod acp_client;
pub mod acp_contracts;
pub mod acp_json_rpc_connection;

pub use acp_client::AcpClient;
pub use acp_contracts::{
    AcpClientServices, AcpConnectionOptions, AcpException, AcpPermissionRequest, AcpProcessOptions,
};
pub use acp_json_rpc_connection::AcpJsonRpcConnection;
