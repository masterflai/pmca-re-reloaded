//! `pmca-console` – command-line front-end for the modernized toolkit.
//!
//! This binary exposes the same subcommands as the original Python
//! `pmca-console.py`. Their logic lives in `pmca-app`, which is shared with the
//! GUI; this crate parses arguments and renders results. That holds for the
//! file-only tools (`apk2spk`, `spk2apk`, `print-backup`, `print-usagelog`,
//! `print-camset`, `guess-firmware`, `xpd-checksum`, via `pmca_app::tools`; `dump-backup` and
//! `compare-backups` via `pmca_app::compare`), the community store listing
//! (`apps`) and every camera command.
//!
//! Two parts reach into `pmca-usb` directly, because they exist only in a
//! terminal: `driver`, which must run as a separate elevated process, and the
//! interactive updater-shell REPL with its stdin/TCP tunnel, which runs inside
//! the firmware-write callback.

#![warn(missing_docs)]

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, OnceLock};

use clap::{Parser, Subcommand, ValueEnum};
use pmca_app::tools::ToolRequest;
use pmca_i18n::Localizer;

mod cli;
mod commands;
mod console;
mod dispatch;
mod errors;
mod shell_io;

use cli::*;
use commands::*;
use console::*;
use dispatch::*;
use errors::*;
use shell_io::*;

fn main() -> ExitCode {
    // Clap's derived parser for this many commands outgrows the 1 MiB main
    // stack of an unoptimised Windows build; the work runs on a roomier thread.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(run_main)
        .ok()
        .and_then(|worker| worker.join().ok())
        .unwrap_or(ExitCode::FAILURE)
}

fn run_main() -> ExitCode {
    // Started by this very program as its elevated driver helper: no command
    // line parsing, no console output, just the helper loop.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = pmca_app::drivers::run_helper_if_requested(&raw) {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // Parsed first: `--help`, `--version` and argument errors make clap exit
    // the process, which would skip the guard's destructor and leave the
    // console switched. Those paths print ASCII only, so they need no guard.
    let cli = Cli::parse();
    // Under sudo, files this run creates in the user's folder go back to the user.
    let _ownership = pmca_app::ownership::OwnershipGuard::new();
    // Held for the rest of the run; restores the code page on the way out.
    let _console = ConsoleCodePage::switch_to_utf8();
    // Load whatever key material the user has already imported, so the
    // protected commands find it. Missing keys are not an error here.
    pmca_app::keys::load_from_disk();
    // Before the first Localizer: plugins may add languages and messages.
    pmca_app::plugins::load();
    let lang = cli
        .lang
        .clone()
        .or_else(system_locale)
        .unwrap_or_else(|| pmca_i18n::DEFAULT_LOCALE.to_string());
    let l = Localizer::new(&lang);

    // A run that is killed part-way through — power loss, task manager, a
    // panic — cannot undo its own driver binding, nor tell the camera to leave
    // service mode. A binding left in place stops the camera's mass-storage and
    // updater modes from working at all, and a camera left in service mode
    // stalls the next session's authentication. Sweeping at start rather than
    // only at exit is what makes that self-healing: whatever state the last run
    // died in, this one begins from the delivery state. Silent when there was
    // nothing to find, which is the normal case.
    //
    // `driver` is exempt. `driver bind` would have its own package swept away
    // moments before staging a new one, and `driver unbind` would find nothing
    // left to release and report zero — telling the user nothing happened when
    // in fact everything did. Commands that never reach a camera are exempt
    // too: they have no use for the sweep, and its hints would only confuse.
    if uses_camera(&cli.command) {
        let swept = pmca_app::service_mode::sweep_leftovers();
        if swept.packages > 0 {
            eprintln!("{}", l.tr_arg("driver-swept", "count", &swept.packages.to_string()));
        }
        if swept.camera_restored {
            eprintln!("{}", l.tr("driver-swept-camera"));
        }
        if pmca_usb::winusb_install::pending_packages() > 0 {
            eprintln!("{}", l.tr("driver-leftover-needs-elevation"));
            // Starts the driver helper, so the prompt the hint announces really appears.
            let _ = pmca_app::service_mode::release_leftovers(&l);
        }
        let foreign = pmca_app::drivers::foreign_drivers();
        if !foreign.is_empty() {
            let packages = pmca_app::drivers::describe(&foreign);
            eprintln!("{}", l.tr_arg("foreign-drivers-hint", "packages", &packages));
        }
        let services = pmca_app::interfering_services();
        if !services.is_empty() {
            eprintln!("{}", l.tr("diagnose-services-found"));
            for service in &services {
                eprintln!("  {} ({})", service.display_name, service.name);
            }
            eprintln!("{}", l.tr("diagnose-services-advice"));
            for service in &services {
                eprintln!("  net stop {}", service.name);
            }
        }
    }

    match command_gate(&cli.command, cli.yes).map_or(Ok(()), |gate| pass_gate(&l, &gate)) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("{}: {e}", l.tr("cli-error-prefix"));
            return ExitCode::FAILURE;
        }
    }

    match run(&cli.command, cli.yes, &l) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}: {}", l.tr("cli-error-prefix"), error_text(e.as_ref(), &l));
            if let Some(failed) = e.downcast_ref::<LookupFailed>() {
                return ExitCode::from(failed.code);
            }
            if e.downcast_ref::<pmca_app::Error>().and_then(pmca_app::Error::recovery)
                == Some(pmca_app::RECOVERY_SWITCH_TO_MASS_STORAGE)
            {
                eprintln!("{}", l.tr("cli-hint-mass-storage"));
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_locales_become_language_tags() {
        assert_eq!(posix_locale_tag("de_DE.UTF-8").as_deref(), Some("de-DE"));
        assert_eq!(posix_locale_tag("pt_BR").as_deref(), Some("pt-BR"));
        assert_eq!(posix_locale_tag("sr_RS@latin").as_deref(), Some("sr-RS"));
        assert_eq!(posix_locale_tag("de-DE").as_deref(), Some("de-DE"));
        assert_eq!(posix_locale_tag("C.UTF-8"), None);
        assert_eq!(posix_locale_tag("POSIX"), None);
        assert_eq!(posix_locale_tag(""), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_reports_a_user_locale() {
        assert!(windows_user_locale().is_some_and(|l| l.contains('-')));
    }

    #[test]
    fn numbered_steps_get_lines_of_their_own() {
        assert_eq!(
            numbered_lines("NOW: 1. Unplug. 2. Set “A 2.0”. 10. Done."),
            "NOW:\n1. Unplug.\n2. Set “A 2.0”.\n10. Done."
        );
        assert_eq!(numbered_lines("no steps here"), "no steps here");
    }

    #[test]
    fn shell_lines_lose_the_windows_carriage_return() {
        assert_eq!(shell_line_bytes("ls /\r\n"), b"ls /\n");
        assert_eq!(shell_line_bytes("exit\r\n"), b"exit\n");
        // Unix input must survive unchanged.
        assert_eq!(shell_line_bytes("ls /\n"), b"ls /\n");
        // A line without any terminator still needs one, or the remote shell
        // waits forever.
        assert_eq!(shell_line_bytes("ls /"), b"ls /\n");
        // An empty line is a bare newline, not end of input.
        assert_eq!(shell_line_bytes("\r\n"), b"\n");
        // Only the terminator goes; a CR inside the line is the user's own.
        assert_eq!(shell_line_bytes("echo a\rb\r\n"), b"echo a\rb\n");
    }

    #[test]
    fn transport_errors_are_translated_on_every_route() {
        let l = Localizer::new("de-DE");

        // Straight from pmca-usb, as the updater shell boxes it.
        let usb: Box<dyn std::error::Error> = Box::new(pmca_usb::Error::NoDevice);
        let text = error_text(usb.as_ref(), &l);
        assert_ne!(text, pmca_usb::Error::NoDevice.to_string(), "still English");
        assert_eq!(text, l.tr("err-usb-no-device"));

        // The same condition wrapped by pmca-app must read identically.
        let app: Box<dyn std::error::Error> =
            Box::new(pmca_app::Error::from(pmca_usb::Error::NoDevice));
        assert_eq!(error_text(app.as_ref(), &l), text);

        // Straight from pmca-market.
        let market: Box<dyn std::error::Error> = Box::new(pmca_market::Error::NoApk);
        assert_eq!(error_text(market.as_ref(), &l), l.tr("err-market-no-apk"));
    }

    #[test]
    fn errors_without_a_code_keep_their_english_text() {
        let l = Localizer::new("de-DE");
        let io: Box<dyn std::error::Error> = Box::new(std::io::Error::other("something specific"));
        assert_eq!(error_text(io.as_ref(), &l), "something specific");
    }
}
