//! The subcommands, one module per group. `main.rs` parses the arguments and
//! dispatches here.

mod analyze;
mod backup;
mod camera;
mod camsets;
mod compare;
mod files;
mod fonts;
mod luts;
mod network;
mod plugins;
mod projects;
mod reference;
mod risk;
mod service;
mod sources;
mod tweaks;
mod update;
mod updater;
mod wbi;

pub(crate) use analyze::*;
pub(crate) use backup::*;
pub(crate) use camera::*;
pub(crate) use camsets::*;
pub(crate) use compare::*;
pub(crate) use files::*;
pub(crate) use fonts::*;
pub(crate) use luts::*;
pub(crate) use network::*;
pub(crate) use plugins::*;
pub(crate) use projects::*;
pub(crate) use reference::*;
pub(crate) use risk::*;
pub(crate) use service::*;
pub(crate) use sources::*;
pub(crate) use tweaks::*;
pub(crate) use update::*;
pub(crate) use updater::*;
pub(crate) use wbi::*;
