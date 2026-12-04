//! The risk gate in front of every command that changes the camera.
//!
//! The level comes from [`pmca_app::risk`], the table the window reads too.
//! A change asks `[y/N]` and is skipped by `--yes` (or the command's own
//! `--confirm`); a danger asks `[y/N]` too, but always, whatever the flags say.

use crate::*;
use pmca_app::risk::{Action, Risk};

/// What a command is about to do, and how it asks.
pub(crate) struct Gate {
    /// The action and with it its level.
    pub action: Action,
    /// Catalogue key of the text that says what changes.
    pub warning: Option<&'static str>,
    /// Already agreed to on the command line (`--yes`, `--confirm`).
    pub confirmed: bool,
    /// The command asks a stricter question of its own; only the header is printed.
    pub asks_itself: bool,
}

/// The level's symbol and word, the same the window shows.
pub(crate) fn risk_tag(l: &Localizer, risk: Risk) -> String {
    format!("[{} {}]", symbol(risk), l.tr(risk_key(risk)))
}

/// The shape the window draws, so the level reads without colour.
fn symbol(risk: Risk) -> &'static str {
    match risk {
        Risk::Safe => "●",
        Risk::Change => "▲",
        Risk::Danger => "■",
    }
}

fn risk_key(risk: Risk) -> &'static str {
    match risk {
        Risk::Safe => "risk-safe",
        Risk::Change => "risk-change",
        Risk::Danger => "risk-danger",
    }
}

/// Ask before the action as its level demands; `Err` when the user declined.
pub(crate) fn pass_gate(l: &Localizer, gate: &Gate) -> Result<(), Box<dyn std::error::Error>> {
    let risk = gate.action.risk();
    let header = match risk {
        Risk::Safe => return Ok(()),
        Risk::Change => "risk-change-header",
        Risk::Danger => "risk-danger-header",
    };
    // On stderr so it stays visible even when the run is being logged.
    eprintln!("{} {}", symbol(risk), l.tr(header));
    if let Some(key) = gate.warning {
        eprintln!("{}", l.tr(key));
    }
    if gate.asks_itself {
        return Ok(());
    }
    let agreed = match risk {
        Risk::Change => gate.confirmed || ask_yes(l),
        _ => ask_yes(l),
    };
    if agreed { Ok(()) } else { Err(l.tr("risk-declined").into()) }
}

/// `[y/N]`; the localized and the English yes both count.
fn ask_yes(l: &Localizer) -> bool {
    prompt(&l.tr("risk-cli-change-prompt"));
    read_stdin_line().is_some_and(|line| {
        let typed = line.trim().to_lowercase();
        ["y", "yes"].contains(&typed.as_str())
            || typed == l.tr("update-yes-word").to_lowercase()
            || typed == l.tr("analysis-confirm-word").to_lowercase()
    })
}
