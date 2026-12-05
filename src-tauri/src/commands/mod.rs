//! Tauri command handlers, grouped by domain.
//! Re-exported so `main.rs` (and `crate::name` paths) keep seeing every command.

pub(crate) mod instance;
mod java;
mod install;
mod integrity;
mod system;
mod auth;

pub(crate) use instance::*;
pub(crate) use java::*;
pub(crate) use install::*;
pub(crate) use integrity::*;
pub(crate) use system::*;
pub(crate) use auth::*;
