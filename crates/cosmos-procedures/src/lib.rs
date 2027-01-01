//! Procedure-domain types and the versioned compatibility IPC contract.

pub mod ipc;
pub mod model;
pub mod process;
pub mod runner;

pub use model::*;
pub use runner::{
    ProcedureBridge, ProcedureBridgeMessage, ProcedureCallbackRequest, ProcedureCapabilityProvider,
    ProcedureResponse,
};
