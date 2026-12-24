//! How dangerous each user-visible action is: one table, read by the window
//! and the console alike.
//!
//! An action's level follows its worst possible outcome, not the usual one:
//! - [`Risk::Danger`]: an interruption or a wrong file can leave the camera
//!   unusable, or data is overwritten with no safe way back.
//! - [`Risk::Change`]: something on the camera changes (or a file on this
//!   computer is deleted), and it can be taken back.
//! - [`Risk::Safe`]: the camera is only read, or the work stays on this computer.
//!
//! The level is never weakened by the gate built on it: where a command
//! already asked for more (the analysis write test's confirmation word), it
//! keeps asking.

use serde::Serialize;

/// How dangerous an action is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Risk {
    /// Nothing on the camera changes.
    Safe,
    /// Changes something that can be taken back; asks once.
    Change,
    /// Can make the camera unusable or overwrite data for good; asks for a
    /// checklist and the model name.
    Danger,
}

macro_rules! actions {
    ($($(#[$doc:meta])* $variant:ident = $id:literal => $risk:ident,)*) => {
        /// Every action the program offers that touches the camera or deletes a file.
        ///
        /// Adding a variant without a level does not compile.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
        #[cfg_attr(test, derive(ts_rs::TS), ts(export))]
        pub enum Action {
            $($(#[$doc])* #[serde(rename = $id)] $variant,)*
        }

        impl Action {
            /// All actions, in declaration order.
            pub const ALL: &'static [Action] = &[$(Action::$variant,)*];

            /// The stable identifier the window uses.
            pub fn id(self) -> &'static str {
                match self { $(Action::$variant => $id,)* }
            }

            /// How dangerous the action is.
            pub fn risk(self) -> Risk {
                match self { $(Action::$variant => Risk::$risk,)* }
            }
        }
    };
}

actions! {
    /// Read model, firmware and lens from the camera.
    CameraInfo = "camera-info" => Safe,
    /// Ask an MTP camera to reconnect as mass storage until it is switched off.
    MassStorage = "mass-storage" => Safe,
    /// Download the usage log.
    UsageLog = "usage-log" => Safe,
    /// Read the tweakable settings.
    TweaksRead = "tweaks-read" => Safe,
    /// Read the live-streaming access points.
    WifiRead = "wifi-read" => Safe,
    /// Read the live-streaming settings.
    StreamRead = "stream-read" => Safe,
    /// Save the whole backup image to a file.
    BackupSave = "backup-save" => Safe,
    /// Read a backup image for comparison or the memory view.
    BackupDump = "backup-dump" => Safe,
    /// Read the camera's package list in service mode.
    AppList = "app-list" => Safe,
    /// List the LUTs on a memory card or in a folder.
    LutList = "lut-list" => Safe,
    /// Copy LUTs off a memory card into the library or a folder.
    LutBackup = "lut-backup" => Safe,
    /// List the settings files on a memory card or in a folder.
    CamsetList = "camset-list" => Safe,
    /// Copy settings files off a memory card into the library or a folder.
    CamsetBackup = "camset-backup" => Safe,
    /// Make a camera-ready copy of a LUT in the library.
    LutPrepare = "lut-prepare" => Safe,
    /// The reading steps of the function analysis.
    AnalysisRead = "analysis-read" => Safe,
    /// Check entries of a reference list against the camera.
    ReferenceCheck = "reference-check" => Safe,
    /// Ask the camera whether it accepts a firmware image, without writing.
    FirmwareCheck = "firmware-check" => Safe,
    /// Look for programs that block the camera.
    Diagnose = "diagnose" => Safe,
    /// Run a file tool or a plugin on this computer.
    FileTool = "file-tool" => Safe,
    /// Write a note, tags or titles about a library file into the library's index.
    LibraryNote = "library-note" => Safe,
    /// Write-protect library files, or lift it.
    LibraryProtect = "library-protect" => Safe,
    /// Check whether the Chinese menu fonts are on the camera.
    FontsRead = "fonts-read" => Safe,

    /// Install an app.
    AppInstall = "app-install" => Change,
    /// Switch tweaks on or off.
    TweaksApply = "tweaks-apply" => Change,
    /// Write back the values saved before the first tweak.
    TweaksUndo = "tweaks-undo" => Change,
    /// Store live-streaming access points.
    WifiSave = "wifi-save" => Change,
    /// Store live-streaming settings.
    StreamSave = "stream-save" => Change,
    /// Upload GPS assist data.
    GpsUpload = "gps-upload" => Change,
    /// The function analysis' write test, and writing its value back.
    AnalysisWrite = "analysis-write" => Change,
    /// Write a reference value as a test, and write it back.
    ReferenceWrite = "reference-write" => Change,
    /// Delete the names and notes of one's own in the memory view.
    MemoryClearOwn = "memory-clear-own" => Change,
    /// Delete a file from the library on this computer.
    LibraryDelete = "library-delete" => Change,
    /// Take a changed library file's content as its new baseline.
    LibraryAccept = "library-accept" => Change,
    /// Write a camera update file onto a memory card, for the camera to install.
    CardWrite = "card-write" => Change,
    /// Read the named apps off the camera in service mode; nothing restarts
    /// or is reset.
    AppBackup = "app-backup" => Change,
    /// Write LUT files to a memory card's import folder.
    LutWrite = "lut-write" => Change,
    /// Delete LUT files from a memory card.
    LutDelete = "lut-delete" => Change,
    /// Write a settings file to a memory card for the camera to load.
    CamsetWrite = "camset-write" => Change,
    /// Delete settings files from a memory card.
    CamsetDelete = "camset-delete" => Change,
    /// Rebuild a card's LUT import folder in another order.
    LutOrder = "lut-order" => Change,
    /// Write Sony's missing menu fonts to the camera; never over a file that
    /// is there.
    FontsRestore = "fonts-restore" => Change,

    /// Write tweaks through the whole backup image.
    TweaksWholeImage = "tweaks-whole-image" => Danger,
    /// Restart into updater mode with a temporary payload and copy the apps;
    /// the restart can reset every camera setting.
    AppBackupUpdater = "app-backup-updater" => Danger,
    /// Install an app whose launcher icon is not a bitmap: Sony's launcher
    /// crashes on it at every boot, with no USB mode left to recover through.
    AppInstallUnsafeIcon = "app-install-unsafe-icon" => Danger,
    /// Write a backup image back to the camera.
    BackupRestore = "backup-restore" => Danger,
    /// Flash a firmware image.
    FirmwareFlash = "firmware-flash" => Danger,
    /// Set the firmware version the camera reports.
    FirmwareSetVersion = "firmware-set-version" => Danger,
    /// Open the service-mode shell.
    ServiceShell = "service-shell" => Danger,
    /// Open the firmware-updater shell.
    UpdaterShell = "updater-shell" => Danger,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_kebab_case() {
        let mut seen = std::collections::HashSet::new();
        for action in Action::ALL {
            let id = action.id();
            assert!(seen.insert(id), "duplicate id {id}");
            assert!(id.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{id}");
        }
    }

    #[test]
    fn levels_are_ordered_by_severity() {
        assert!(Risk::Safe < Risk::Change && Risk::Change < Risk::Danger);
    }

    /// Writes the table for the window next to the ts-rs bindings, so both
    /// front-ends read the same levels.
    #[test]
    fn export_action_levels() {
        let mut text = String::from(
            "// Generated by `cargo test -p pmca-app` from crates/pmca-app/src/risk.rs. Do not edit.\n\
             import type { Action } from \"./Action\";\n\
             import type { Risk } from \"./Risk\";\n\n\
             export const ACTION_RISK: Record<Action, Risk> = {\n",
        );
        for action in Action::ALL {
            let risk = serde_json::to_string(&action.risk()).unwrap();
            text.push_str(&format!("  \"{}\": {risk},\n", action.id()));
        }
        text.push_str("};\n");
        let Ok(dir) = std::env::var("TS_RS_EXPORT_DIR") else { return };
        let path = std::path::Path::new(&dir).join("ActionRisk.ts");
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text).unwrap();
        }
    }
}
