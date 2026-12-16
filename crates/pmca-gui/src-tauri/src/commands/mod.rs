//! The Tauri commands, one module per page or concern. `lib.rs` keeps the
//! shared state, the worker-thread helpers and the handler list.

mod analysis;
mod backup;
mod camera;
mod camsets;
mod catalog;
mod compare;
mod dialogs;
mod fonts;
mod install;
mod keys;
mod library;
mod luts;
mod network;
mod plugins;
mod projects;
mod settings;
mod shells;
mod sources;
mod tools;
mod tweaks;

pub(crate) use analysis::*;
pub(crate) use backup::*;
pub(crate) use camera::*;
pub(crate) use camsets::*;
pub(crate) use catalog::*;
pub(crate) use compare::*;
pub(crate) use dialogs::*;
pub(crate) use fonts::*;
pub(crate) use install::*;
pub(crate) use keys::*;
pub(crate) use library::*;
pub(crate) use luts::*;
pub(crate) use network::*;
pub(crate) use plugins::*;
pub(crate) use projects::*;
pub(crate) use settings::*;
pub(crate) use shells::*;
pub(crate) use sources::*;
pub(crate) use tools::*;
pub(crate) use tweaks::*;
