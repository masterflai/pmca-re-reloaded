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

mod commands;
mod console;
mod shell_io;

use commands::*;
use console::*;
use shell_io::*;

/// PMCA-RE RELOADED — a toolkit for Sony cameras (command line).
#[derive(Parser)]
#[command(name = "pmca-console", version, about)]
#[command(after_help = concat!(
    "Ported from Sony-PMCA-RE by ma1co (https://github.com/ma1co/Sony-PMCA-RE),\n",
    "published under the same MIT license. Run `pmca-console license` for the\n",
    "acknowledgements, the reason for the port and the license in full.",
))]
struct Cli {
    /// UI language (BCP-47, e.g. `de-DE`). Defaults to the system locale.
    #[arg(long, global = true)]
    lang: Option<String>,

    /// Answer a change's question with yes (for scripts). A dangerous step
    /// still asks for the model name.
    #[arg(long, short = 'y', global = true)]
    yes: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the acknowledgements, the origin of this port and the license.
    #[command(alias = "about")]
    License {
        /// Print every dependency's license and copyright notice instead.
        #[arg(long)]
        third_party: bool,
    },
    /// Convert an APK file to an SPK package.
    Apk2spk { input: PathBuf, output: PathBuf },
    /// Convert an SPK package back to an APK file.
    Spk2apk { input: PathBuf, output: PathBuf },
    /// Inspect, unpack, or diff offline Sony WBI1 warm-boot memory images.
    Wbi {
        #[command(subcommand)]
        action: WbiAction,
    },
    /// Print the contents of a `Backup.bin` file.
    PrintBackup { file: PathBuf },
    /// Write the whole contents of a `Backup.bin` file out as JSON.
    ///
    /// The same properties `print-backup` lists, in a form that can be
    /// compared with `compare-backups` or kept as a record. Values that may be
    /// sensitive are replaced unless asked for, because these files are meant
    /// to be shared; `privacy` lists what that covers.
    DumpBackup {
        /// The `Backup.bin` image to read.
        file: PathBuf,
        /// Where to write the JSON dump.
        #[arg(long)]
        out: PathBuf,
        /// Keep values that may be sensitive: serial number, owner, network
        /// and account data, other text.
        #[arg(long, aliases = ["with-serial", "with-photographer", "with-copyright"])]
        include_sensitive: bool,
    },
    /// Compare the settings stores of two or more cameras.
    ///
    /// Takes JSON dumps written by `dump-backup`, raw `Backup.bin` images, or
    /// a mixture of both. Every property is sorted into a class: the same
    /// everywhere, near, different, structurally different, apparently unused,
    /// or missing on at least one camera.
    ///
    /// Where two files come from the same camera, whatever differs between
    /// them changed by itself — shutter counts, the clock — and is reported as
    /// noise rather than as a difference between bodies.
    CompareBackups {
        /// Two or more dumps or `Backup.bin` images.
        #[arg(required = true, num_args = 2..)]
        files: Vec<PathBuf>,
        /// Also write the result here as JSON.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Keep only these classes: identical, similar, different, structural,
        /// empty, absent, noise.
        #[arg(long, value_delimiter = ',')]
        include: Option<Vec<String>>,
        /// Keep only properties that could be written.
        #[arg(long)]
        only_writable: bool,
        /// Keep only properties the toolkit has a name for.
        #[arg(long)]
        only_named: bool,
        /// Keep only properties an installed plugin has a firmware name for.
        #[arg(long)]
        only_fw_named: bool,
        /// Keep only properties whose form suggests a setting: one byte that
        /// the cameras disagree about and that holds a small number.
        #[arg(long)]
        only_switches: bool,
        /// Most differing bytes that still count as near.
        #[arg(long)]
        similar_distance: Option<usize>,
        /// Do not treat the drift between two dumps of one camera as noise.
        #[arg(long)]
        no_auto_noise: bool,
        /// Line up different models by firmware name instead of id, where an
        /// installed plugin names the properties.
        #[arg(long)]
        by_name: bool,
        /// Compare and write values that may be sensitive as the files hold
        /// them, instead of replaced.
        #[arg(long)]
        include_sensitive: bool,
    },
    /// List the values that may be sensitive, which every dump and export
    /// replaces unless asked otherwise, and the files that always hold them.
    Privacy,
    /// Print the contents of a `Usagelog.bin` downloaded with `usage-log`.
    ///
    /// Sony does not document what the event numbers mean, so they are shown
    /// as numbers; the header, the timestamps and how often each number occurs
    /// are read out in full.
    ///
    /// Named after the file it reads, the way `print-backup` is named after
    /// `Backup.bin`; clap's default would have spelled it `print-usage-log`.
    #[command(name = "print-usagelog")]
    PrintUsageLog { file: PathBuf },
    /// Print a settings file saved with the camera's Save/Load Settings
    /// (`CAMSET*.DAT`).
    ///
    /// Records are shown by number and value; their meaning differs between
    /// models and is not guessed. With `--against`, only the records that
    /// differ from a second file are listed, which is how one menu change
    /// shows up. With `--backup`, every record is located in a `Backup.bin`
    /// of the same camera, memory sets included. The file can hold a title
    /// name, lens serial numbers and network settings, so treat it like other
    /// personal data.
    PrintCamset {
        /// The settings file to read.
        file: PathBuf,
        /// A later file of the same camera to compare against.
        #[arg(long)]
        against: Option<PathBuf>,
        /// A `Backup.bin` of the same camera, read at about the same time.
        #[arg(long, conflicts_with = "against")]
        backup: Option<PathBuf>,
    },
    /// Locate the firmware payload (FDAT) inside a `.dat` file.
    GuessFirmware { file: PathBuf },
    /// Compute the CIC (HMAC-SHA256) checksum of a file.
    XpdChecksum { file: PathBuf },
    /// Read the shutter count and capture details from a photo (ARW, JPEG, HEIF).
    ///
    /// The camera writes the current count into every photo it saves, so the
    /// newest photo carries the current figure. The file is only read.
    Photo { file: PathBuf },

    // --- Hardware commands (delegated to the USB layer) ---
    /// Display information about the connected camera.
    Info,
    /// Ask a camera in MTP mode to reconnect as a mass-storage device.
    ///
    /// The change lasts until the camera is switched off or unplugged; the USB
    /// mode chosen in its menu stays as it is.
    MassStorage,
    /// Download the camera's usage log ("KikiLog").
    ///
    /// The format is undocumented, so the log is written out verbatim. The
    /// camera is only read from.
    UsageLog {
        /// Write the log here instead of `Usagelog.bin`.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Install an app on the connected camera.
    ///
    /// To investigate a failed TLS handshake, set the environment variable
    /// `PMCA_TLS_DUMP` to a file name: the camera's ClientHello is saved there.
    Install {
        /// Install a local APK file instead of a store app.
        #[arg(long, conflicts_with = "app")]
        apk: Option<PathBuf>,
        /// Install an app from one of your sources by package name.
        #[arg(long, value_name = "PACKAGE")]
        app: Option<String>,
        /// The source (`owner/repo`) to take `--app` from, when several offer it.
        #[arg(long, value_name = "SOURCE", requires = "app")]
        source: Option<String>,
        /// Write the camera's install result (JSON) to this file.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Present this PEM certificate and key instead of generating a
        /// throwaway pair. Only useful for decrypting a capture.
        #[arg(long, value_name = "FILE")]
        cert: Option<PathBuf>,
        /// Install even though the APK's launcher icon is confirmed not to be
        /// a bitmap PNG. Sony's launcher crashes on every boot when it tries
        /// to show such an icon, which boot-loops the camera with no USB mode
        /// left to recover through — pass this only once you understand that.
        #[arg(long)]
        allow_non_bitmap_icon: bool,
    },
    /// List the apps your sources offer, or back up the camera's apps.
    Apps {
        #[command(subcommand)]
        action: Option<AppsAction>,
    },
    /// Show, add, remove or search for the GitHub repositories apps and
    /// plugins come from.
    ///
    /// The program ships no source and checks none: a source is a repository
    /// whose author publishes `pmca-source.yaml`, and its author alone is
    /// responsible for what it offers. Look at a repository before adding it.
    Sources {
        #[command(subcommand)]
        action: SourcesAction,
    },
    /// Follow independent projects on GitHub: search, pin, and show their
    /// newest release.
    ///
    /// A project is a repository whose author publishes `pmca-project.yaml`
    /// and gives it the topic `pmca-project`. Projects are independent: this
    /// program does not select, check, moderate or curate them, nothing of
    /// them is downloaded, and their authors alone are responsible for them.
    Projects {
        #[command(subcommand)]
        action: ProjectsAction,
    },
    /// Launch the firmware-updater debug shell.
    ///
    /// Switching to updater mode and writing the payload modifies the camera
    /// and is therefore only performed when `--flash` is given.
    Updatershell {
        /// Override the detected camera model (selects the bundled firmware).
        #[arg(long)]
        model: Option<String>,
        /// Use a specific firmware image file instead of a bundled one.
        #[arg(long)]
        fdat_file: Option<PathBuf>,
        /// Directory holding the bundled updater firmware images.
        #[arg(long, default_value = "updatershell/bodyfs")]
        fdat_dir: PathBuf,
        /// Confirm the destructive switch-to-updater + payload write.
        #[arg(long)]
        flash: bool,
    },
    /// Launch the service-mode shell.
    ///
    /// Set the camera's USB connection mode to Auto, and choose Mass Storage
    /// (MSC) when it asks after a session: with Mass Storage set permanently
    /// the camera often refuses the next switch to service mode.
    Serviceshell,
    /// Assign or release the WinUSB driver for the camera (Windows only).
    ///
    /// Service mode needs raw USB access, which Windows does not grant through
    /// the mass-storage driver. This does the job Zadig used to be needed for.
    ///
    /// It exists as a command because assigning a driver requires
    /// administrator rights: an unelevated application cannot do it in-process
    /// and has to re-launch this one command elevated instead. Everything else
    /// keeps running without elevation.
    Driver {
        #[command(subcommand)]
        action: DriverAction,
    },
    /// List or change the connected camera's tweakable settings.
    ///
    /// Without `--enable` / `--disable` / `--set` the current state is printed
    /// and the camera is not modified. Changing a tweak rewrites the camera's
    /// backup memory and therefore asks first; `--confirm` or `--yes` answers
    /// for you. Writing through the whole image asks for the model name.
    ///
    /// Tweaks go through service mode: set the camera's USB connection mode to
    /// Auto, and choose Mass Storage (MSC) when it asks after a session.
    ///
    /// For testing, the environment variable `PMCA_TWEAKS_DIRECT` makes every
    /// camera write single values, and `PMCA_TWEAKS_IMAGE` makes every camera
    /// write the whole image, whatever the backup size. With both set,
    /// `PMCA_TWEAKS_DIRECT` wins.
    Tweaks {
        /// Enable a tweak by id (repeatable).
        #[arg(long, value_name = "ID")]
        enable: Vec<String>,
        /// Disable a tweak by id (repeatable).
        #[arg(long, value_name = "ID")]
        disable: Vec<String>,
        /// Select one of a tweak's named states, as `ID=VALUE` (repeatable).
        ///
        /// For settings that are a choice rather than a switch, where
        /// "enabled" would name nothing: `--set palNtsc=PAL`.
        #[arg(long, value_name = "ID=VALUE")]
        set: Vec<String>,
        /// Answer the question before writing with yes.
        #[arg(long)]
        confirm: bool,
        /// Also enable settings the toolkit leaves off by default because
        /// this camera cannot fully support them.
        ///
        /// Currently only affects `language` on Japanese cameras, where two
        /// of the languages restart the camera's language menu. Applies to
        /// every `--enable` in the same run.
        #[arg(long)]
        accept_caution: bool,
        /// Write back the values saved before the first per-property change
        /// (cameras whose backup cannot be read in one piece).
        #[arg(long, conflicts_with_all = ["enable", "disable", "set"])]
        undo: bool,
        /// Write the changes through the whole backup image, for a camera that
        /// refuses them one value at a time. The image read beforehand is
        /// saved first. Asks for the model name.
        #[arg(long, conflicts_with = "undo")]
        whole_image: bool,
    },
    /// Find out which backup value a menu setting is stored in (experimental).
    ///
    /// The complete backup is read once per menu value, in a short service
    /// session each; between the reads you change the setting on the camera.
    /// Without `--write-test` the camera is only read from. The result is
    /// saved as a report without serial number or backup contents.
    ///
    /// Use it on your own camera only: service mode itself is an intervention
    /// Sony does not intend.
    Analyze {
        /// The menu setting, as the camera names it.
        #[arg(long, required_unless_present = "restore")]
        setting: Option<String>,
        /// The menu values, comma-separated. The first is the one set now.
        #[arg(long, value_delimiter = ',', required_unless_present = "restore")]
        values: Vec<String>,
        /// Afterwards write the found value as a test and restore it.
        ///
        /// This CHANGES the camera. Only on your own camera, at your own risk.
        /// Asks for confirmation twice; there is no way to skip that.
        #[arg(long)]
        write_test: bool,
        /// Also save the report to this file.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Write back the value an interrupted write test left on the camera.
        #[arg(long, conflicts_with_all = ["setting", "values", "write_test", "out"])]
        restore: bool,
    },
    /// Save the camera's whole backup image to a file, or write one back.
    ///
    /// `Backup.bin` is the camera's raw settings memory, not a firmware `.dat`.
    /// Saving only reads; restoring overwrites the settings memory and needs
    /// `--confirm` and the model name. A backup of another model is never
    /// written; one of another camera or another region of the same model
    /// only with `--other-camera`.
    #[command(group(clap::ArgGroup::new("backup_action").required(true).args(["save", "restore"])))]
    Backup {
        /// Save the camera's backup image to this file; without a file it goes
        /// into the library.
        #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "library:")]
        save: Option<PathBuf>,
        /// Write this backup image back to the camera. Needs `--confirm`.
        #[arg(long, value_name = "FILE", requires = "confirm")]
        restore: Option<PathBuf>,
        /// Confirm the destructive restore.
        #[arg(long)]
        confirm: bool,
        /// Restore a backup read from another camera or another region of the
        /// same model. Another camera's serial number is replaced by this
        /// camera's own; another region is written as it is.
        #[arg(long, requires = "restore")]
        other_camera: bool,
    },
    /// Upload GPS assist data to the connected camera.
    ///
    /// Without `--file` the current data is downloaded from Sony over HTTPS.
    Gps {
        /// Use a local assist-data file instead of downloading it.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Read or write the access points stored for live streaming.
    ///
    /// This is *not* the camera's general Wi-Fi configuration: the settings
    /// live in the camera's live-streaming plug-in, which bodies without a
    /// streaming feature do not implement at all. Without `--write` the
    /// current settings are printed as JSON and the camera is not modified.
    Wifi {
        /// Write the access points from this JSON file to the camera.
        #[arg(long, value_name = "FILE")]
        write: Option<PathBuf>,
        /// Write the settings read from the camera to this file.
        #[arg(long, conflicts_with = "write")]
        out: Option<PathBuf>,
        /// Use the multi-access-point list instead of the single one.
        #[arg(long)]
        multi: bool,
    },
    /// Read or write the camera's live-streaming settings.
    ///
    /// Without `--write` the current settings are printed as JSON and the
    /// camera is not modified.
    Stream {
        /// Write the settings from this JSON file to the camera.
        #[arg(long, value_name = "FILE")]
        write: Option<PathBuf>,
        /// Write the settings read from the camera to this file.
        #[arg(long, conflicts_with = "write")]
        out: Option<PathBuf>,
    },
    /// Flash an official firmware image (`.dat`) onto the camera.
    ///
    /// This overwrites the camera's firmware. The image is validated
    /// non-destructively first; writing it requires `--flash` and the model
    /// name typed at the prompt.
    Firmware {
        /// The firmware `.dat` file to flash (omit for --restore-version / --set-version).
        file: Option<PathBuf>,
        /// Perform the destructive switch-to-updater and firmware write.
        #[arg(long)]
        flash: bool,
        /// Accepted for older scripts; the model name is asked for regardless.
        #[arg(long)]
        confirm: bool,
        /// Re-flash the same (or a lower) version in two steps: raise the image's
        /// declared version so the camera accepts it, then restore the genuine
        /// version over service mode. Needs the chip's FDAT key and the
        /// service-mode keys.
        #[arg(long)]
        reflash: bool,
        /// Finish an interrupted re-flash: write the remembered genuine version
        /// back to a camera left reporting 9.99.
        #[arg(long)]
        restore_version: bool,
        /// Set the reported firmware version by hand (e.g. 1.10) over service mode.
        #[arg(long, value_name = "VERSION")]
        set_version: Option<String>,
    },
    /// Import or inspect the Sony-derived key material the program does not ship.
    ///
    /// The service-mode keys, the CIC key and the SPK key material are not part
    /// of this program. Supply them from a source of your own choosing. The
    /// program keeps only their digests and recognises the right bytes in
    /// whatever you point it at. Observe the laws that apply where you are and
    /// work only on hardware you own.
    Keys {
        #[command(subcommand)]
        action: KeysAction,
    },
    /// Install, remove, list and run plugins.
    ///
    /// A plugin is a `.pmcaplugin` file from your own disk or from one of your
    /// sources (see `sources`). It can add languages, switches for camera
    /// settings, rows for the compatibility overview, tools and diagnostics.
    /// Its code runs in a sandbox without access to files, network or key
    /// material. Changes take effect at the next start.
    Plugins {
        #[command(subcommand)]
        action: PluginsAction,
    },
    /// The library: one folder for firmware, settings files, backups, apps,
    /// memory images, logs and key files.
    ///
    /// Read from the folder on every call; there is no index. Other commands
    /// take `library:<id|name>` instead of a path, and `--save library:` or
    /// `--out library:` saves into it.
    Files {
        #[command(subcommand)]
        action: FilesAction,
    },
    /// Download and install a newer release of this program.
    ///
    /// Checks GitHub for a newer version and, with your go-ahead, downloads the
    /// build for this platform, verifies its signature against a key compiled
    /// into the program, and replaces the running executable. Only the
    /// downloadable archive builds update themselves: a copy installed by a
    /// package manager is left to that manager. Never runs on its own; `--yes`
    /// installs without the interactive confirmation.
    Update,
}

/// Operations on local Sony warm-boot RAM images (no camera connection).
#[derive(Subcommand)]
enum WbiAction {
    /// Inspect a WBI1 image, including uncompressed section SHA-256 values.
    Inspect {
        /// WBI1 file on the host.
        file: PathBuf,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Write JSON to this new file instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Extract physical memory sections into a new directory.
    Unpack {
        /// WBI1 file on the host.
        file: PathBuf,
        /// New directory to create (must not exist).
        #[arg(long)]
        out: PathBuf,
    },
    /// Compare two WBI1 images by physical address and decoded section bytes.
    Diff {
        /// Baseline WBI1 file.
        before: PathBuf,
        /// New WBI1 file.
        after: PathBuf,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Write JSON to this new file instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

/// What [`Command::Files`] should do.
#[derive(Subcommand)]
enum FilesAction {
    /// List the files, with the columns of their kind.
    List {
        /// Only this group: firmware, camset, backup, apps, memory, logs, keys, other.
        #[arg(long)]
        tab: Option<String>,
        /// Only files that name this model.
        #[arg(long)]
        model: Option<String>,
        /// Only files whose name or path contains this text.
        #[arg(long)]
        find: Option<String>,
        /// Print the stable JSON schema instead of a table. Never holds a serial number.
        #[arg(long)]
        json: bool,
    },
    /// Show everything a file says about itself.
    Info {
        /// The file's id, or its name or path when that is unique.
        query: String,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print a file's absolute path, on one line.
    Path {
        /// The file's id, or its name or path when that is unique.
        query: String,
    },
    /// List the kinds of file the library recognises.
    Kinds {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Copy a file into the folder of its kind; a folder is copied with its
    /// sub-folders, skipping files the library already holds. A `.sha256`
    /// file next to a file is checked against it.
    Import {
        file: PathBuf,
        /// Import a file even though the `.sha256` next to it disagrees.
        #[arg(long)]
        force: bool,
    },
    /// Copy a file out of the library. Key files are not handed out.
    Export {
        /// The file's id, or its name or path when that is unique.
        query: String,
        /// The folder to copy it to.
        folder: PathBuf,
        /// Write a `<name>.sha256` next to it, as `sha256sum` does.
        #[arg(long)]
        sha256: bool,
    },
    /// Move files of the library to the system's recycle bin. Asks first.
    Delete {
        /// The files' ids, or their names or paths where those are unique.
        #[arg(required = true)]
        query: Vec<String>,
        /// Lift the write protection of protected files first.
        #[arg(long)]
        unprotect: bool,
    },
    /// Read files again, every byte, and report changes and damage.
    Verify {
        /// The files' ids, or their names or paths; all files when none.
        query: Vec<String>,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Take a changed file's content as its new baseline. Asks first.
    Accept {
        /// The file's id, or its name or path when that is unique.
        query: String,
    },
    /// Show, set or clear the note of a file.
    Note {
        /// The file's id, or its name or path when that is unique.
        query: String,
        /// The new note.
        #[arg(conflicts_with = "clear")]
        text: Option<String>,
        /// Remove the note.
        #[arg(long)]
        clear: bool,
    },
    /// Add a tag to a file, or remove one.
    Tag {
        /// The file's id, or its name or path when that is unique.
        query: String,
        /// add or remove.
        op: TagOp,
        /// The tag.
        tag: String,
    },
    /// List the memory cards the computer sees, those in a camera first.
    Cards,
    /// Write a camera update file to a memory card as BODYDATA.DAT, for the
    /// camera to install from its Version menu. Asks first.
    ToCard {
        /// The update file's id, or its name or path when that is unique.
        query: String,
        /// The card's top folder; the card in the connected camera when left out.
        #[arg(long)]
        target: Option<PathBuf>,
        /// Replace a BODYDATA.DAT with other content.
        #[arg(long)]
        overwrite: bool,
    },
    /// Show or set a document's label: general, manual, service-manual,
    /// changelog or a word of your own.
    Category {
        /// The document's id, or its name or path when that is unique.
        query: String,
        /// The new label.
        #[arg(conflicts_with = "clear")]
        label: Option<String>,
        /// Remove the label; the suggested one counts again.
        #[arg(long)]
        clear: bool,
    },
    /// Write-protect files, or lift it with --off. Protected files are
    /// neither renamed nor deleted by the library.
    Protect {
        /// The files' ids, or their names or paths where those are unique.
        #[arg(required = true)]
        query: Vec<String>,
        /// Lift the protection.
        #[arg(long)]
        off: bool,
    },
    /// Show or switch write-protecting firmware and backups as they come in.
    AutoProtect {
        /// on or off; shows the setting when left out.
        state: Option<Switch>,
    },
    /// Suggest backups to remove: per camera all but the newest. Files with a
    /// note or tags are kept. Removes them only with --delete, after asking.
    Cleanup {
        /// How many backups to keep per camera.
        #[arg(long, default_value_t = 3)]
        keep: usize,
        /// Move the suggested backups to the recycle bin.
        #[arg(long)]
        delete: bool,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Give a file a new name in its folder. Its id changes with it.
    Rename {
        /// The file's id, or its name or path when that is unique.
        query: String,
        /// The new file name.
        name: String,
    },
    /// List groups of files with identical content, oldest first.
    Duplicates {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the library folder, or choose another.
    Location {
        /// Use this folder from now on.
        #[arg(long, conflicts_with = "reset")]
        set: Option<PathBuf>,
        /// Return to the default folder.
        #[arg(long)]
        reset: bool,
        /// What becomes of the files in the current folder; needed when it holds any.
        #[arg(long, value_enum)]
        files: Option<FilesTransfer>,
    },
}

/// What [`FilesAction::Location`] does with the files of the old folder.
#[derive(Clone, Copy, ValueEnum)]
enum FilesTransfer {
    Move,
    Copy,
    Leave,
}

/// What [`FilesAction::Tag`] does with the tag.
#[derive(Clone, Copy, ValueEnum)]
enum TagOp {
    Add,
    Remove,
}

/// A setting switched on or off.
#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

/// What [`Command::Plugins`] should do.
#[derive(Subcommand)]
enum PluginsAction {
    /// List the installed plugins.
    List,
    /// Check a plugin file and show what it would do, without installing it.
    Inspect { file: PathBuf },
    /// Install or update a plugin from a file.
    Install { file: PathBuf },
    /// Remove an installed plugin.
    Remove { id: String },
    /// Run a plugin tool (with `--input`) or diagnostic (without).
    Run {
        /// Plugin id.
        plugin: String,
        /// Tool or diagnostic id within the plugin.
        entry: String,
        /// The file a tool should read.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Where to write a tool's output (default: beside the input).
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Build a plugin file from a folder, checked as installing would check it.
    Pack {
        dir: PathBuf,
        file: PathBuf,
        /// Sign the plugin with this key (made with `plugins keygen`).
        #[arg(long, value_name = "KEYFILE")]
        key: Option<PathBuf>,
    },
    /// Create a key for signing your plugins. Keep the file secret: whoever
    /// has it can sign plugins in your name, and without it you cannot
    /// publish an update your users' installations accept.
    Keygen { file: PathBuf },
    /// List the plugins your sources offer.
    Available,
    /// Show the firmware name tables installed plugins bring, or search them.
    ///
    /// Without options every table is listed. With `--backup` or the camera
    /// options only the tables that fit that camera are used, best first.
    Names {
        /// Text to look for in the names, ignoring case.
        #[arg(long)]
        find: Option<String>,
        /// A `Backup.bin` to take model and build from.
        #[arg(long)]
        backup: Option<PathBuf>,
        /// Model name, e.g. ILCE-6000.
        #[arg(long)]
        model: Option<String>,
        /// Firmware version, e.g. 3.21.
        #[arg(long)]
        firmware: Option<String>,
    },
    /// Install or update a plugin from one of your sources.
    Get {
        /// Plugin id.
        id: String,
        /// The source (`owner/repo`) to take it from, when several offer it.
        #[arg(long, value_name = "SOURCE")]
        source: Option<String>,
    },
}

/// What [`Command::Apps`] should do.
#[derive(Subcommand)]
enum AppsAction {
    /// List the apps your sources offer (the default).
    List,
    /// Copy the apps installed on the camera to this computer.
    ///
    /// The camera restarts into updater mode, and a payload that lasts until
    /// it is switched off is written to it; its app storage is only read. Each
    /// app is saved as `<package>-<version>.apk` with a `.sha256` file, in a
    /// folder named after the camera's model and serial number. Install a
    /// saved file with `install --apk`. Back up your own camera only.
    Backup {
        /// The folder to create the camera's folder in (default: the folder
        /// chosen in the window, else `app-backups` in the program's data folder).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Directory holding the bundled updater firmware images.
        #[arg(long, default_value = "updatershell/bodyfs")]
        fdat_dir: PathBuf,
        /// Accepted for older scripts; the model name is asked for regardless.
        #[arg(long)]
        confirm: bool,
    },
}

/// What [`Command::Sources`] should do.
#[derive(Subcommand)]
enum SourcesAction {
    /// List your sources and the suggestion you have not switched on.
    List,
    /// Add a source: `owner/repo` or the repository's address on GitHub.
    Add { repo: String },
    /// Remove a source, and the signers remembered for its apps.
    Remove { id: String },
    /// Search GitHub for repositories with the topic `pmca-source`.
    ///
    /// The results are not checked by this program. The stars only say how
    /// many GitHub users have marked a repository.
    Search,
}

/// What [`Command::Projects`] should do.
#[derive(Subcommand)]
enum ProjectsAction {
    /// List the projects you have pinned, without asking GitHub.
    List,
    /// Pin a project: `owner/repo` or the repository's address on GitHub.
    Pin { repo: String },
    /// Unpin a project.
    Unpin { id: String },
    /// Search GitHub for repositories with the topic `pmca-project`.
    ///
    /// The results are not checked by this program and are no recommendation.
    Search,
    /// Ask GitHub about every pinned project and show its newest release.
    Refresh,
}

/// What [`Command::Keys`] should do.
#[derive(Subcommand)]
enum KeysAction {
    /// Show which key material is present and which is still missing.
    Status,
    /// Import key material from one or more sources.
    Import {
        /// A URL to a repository, archive or file that holds the key material.
        #[arg(value_name = "URL", required = true)]
        url: Vec<String>,
    },
}

/// What [`Command::Driver`] should do.
#[derive(Subcommand)]
enum DriverAction {
    /// Assign WinUSB to one device.
    Bind {
        /// Hardware id, for example `USB\VID_054C&PID_0336`.
        ///
        /// Note for interactive use: the `&` needs quoting in most shells.
        #[arg(long, value_name = "ID")]
        id: String,
    },
    /// Release every assignment this program made and restore the in-box
    /// drivers.
    ///
    /// The same sweep runs automatically when a service session ends and again
    /// at every program start, so this is only needed to tidy up by hand.
    Unbind,
    /// List driver packages Zadig or a similar tool installed for Sony devices.
    ///
    /// The original Sony-PMCA-RE had them installed by hand. Windows gives the
    /// camera to them before this program can assign its own driver, which
    /// breaks service mode and can hide the camera's drive.
    Zadig {
        /// Remove the packages listed; the devices return to the drivers
        /// Windows ships. Asks for administrator rights.
        #[arg(long)]
        remove: bool,
    },
}

/// Renders an error in the user's language where a translation exists.
///
/// An unknown key makes [`Localizer::tr`] echo the key back, which would put
/// `err-usb-stall` on screen; that case falls back to the English `Display`
/// text, as does any error that carries no structured code at all (file and
/// argument handling).
fn error_text(error: &(dyn std::error::Error + 'static), l: &Localizer) -> String {
    let Some((code, detail)) = structured_error(error) else {
        return error.to_string();
    };
    let key = format!("err-{code}");
    let translated = l.tr(&key);
    if translated == key {
        return error.to_string();
    }
    match detail {
        Some(detail) => format!("{translated} ({detail})"),
        None => translated,
    }
}

/// The stable code and variable detail of an error that carries them.
///
/// Commands reach the camera on two routes: the orchestrated ones go through
/// `pmca-app`, the console-only updater-shell REPL calls `pmca-usb` directly
/// and boxes those errors as they are.
/// The three types carry the same pair but are unrelated, so each has to be
/// tried in turn — recognizing only `pmca_app::Error` left the direct route
/// printing English next to a translated prefix.
fn structured_error(
    error: &(dyn std::error::Error + 'static),
) -> Option<(&'static str, Option<String>)> {
    if let Some(e) = error.downcast_ref::<pmca_app::Error>() {
        return Some((e.code(), e.detail()));
    }
    if let Some(e) = error.downcast_ref::<pmca_usb::Error>() {
        return Some((e.code(), e.detail()));
    }
    if let Some(e) = error.downcast_ref::<pmca_market::Error>() {
        return Some((e.code(), e.detail()));
    }
    None
}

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

/// Whether `cmd` talks to a camera, and so needs the start-up driver sweep.
fn uses_camera(cmd: &Command) -> bool {
    match cmd {
        Command::Info
        | Command::MassStorage
        | Command::UsageLog { .. }
        | Command::Install { .. }
        | Command::Updatershell { .. }
        | Command::Serviceshell
        | Command::Tweaks { .. }
        | Command::Analyze { .. }
        | Command::Backup { .. }
        | Command::Gps { .. }
        | Command::Wifi { .. }
        | Command::Stream { .. }
        | Command::Firmware { .. } => true,
        Command::Apps { action } => matches!(action, Some(AppsAction::Backup { .. })),
        Command::License { .. }
        | Command::Apk2spk { .. }
        | Command::Spk2apk { .. }
        | Command::Wbi { .. }
        | Command::Privacy
        | Command::PrintBackup { .. }
        | Command::DumpBackup { .. }
        | Command::CompareBackups { .. }
        | Command::PrintUsageLog { .. }
        | Command::PrintCamset { .. }
        | Command::GuessFirmware { .. }
        | Command::XpdChecksum { .. }
        | Command::Photo { .. }
        | Command::Sources { .. }
        | Command::Projects { .. }
        | Command::Driver { .. }
        | Command::Update
        | Command::Files { .. }
        | Command::Keys { .. } => false,
        // Spelled out, so a new plugin action has to decide as well.
        Command::Plugins { action } => match action {
            PluginsAction::List
            | PluginsAction::Inspect { .. }
            | PluginsAction::Install { .. }
            | PluginsAction::Remove { .. }
            | PluginsAction::Run { .. }
            | PluginsAction::Pack { .. }
            | PluginsAction::Keygen { .. }
            | PluginsAction::Available
            | PluginsAction::Names { .. }
            | PluginsAction::Get { .. } => false,
        },
    }
}

/// What `cmd` would change, so the risk gate can ask before it runs; `None`
/// for a command that only reads or stays on this computer.
fn command_gate(cmd: &Command, yes: bool) -> Option<Gate> {
    use pmca_app::risk::Action;
    let gate = |action, warning, confirmed| Gate { action, warning, confirmed, asks_itself: false };
    match cmd {
        Command::Install { allow_non_bitmap_icon: true, .. } => {
            Some(gate(Action::AppInstallUnsafeIcon, Some("apk-icon-non-bitmap-confirm"), yes))
        }
        Command::Install { apk, app, .. } if apk.is_some() || app.is_some() => {
            Some(gate(Action::AppInstall, Some("risk-install-confirm"), yes))
        }
        Command::Updatershell { flash: true, .. } => {
            Some(gate(Action::UpdaterShell, Some("updater-confirm"), yes))
        }
        Command::Serviceshell => Some(gate(Action::ServiceShell, Some("service-warning"), yes)),
        Command::Tweaks { undo: true, confirm, .. } => {
            Some(gate(Action::TweaksUndo, Some("tweaks-undo-confirm"), yes || *confirm))
        }
        Command::Tweaks { enable, disable, set, confirm, whole_image, .. }
            if !(enable.is_empty() && disable.is_empty() && set.is_empty()) =>
        {
            let (action, warning) = if *whole_image {
                (Action::TweaksWholeImage, "tweaks-whole-image-confirm")
            } else {
                (Action::TweaksApply, "tweaks-warning")
            };
            Some(gate(action, Some(warning), yes || *confirm))
        }
        // The analysis asks for its confirmation word itself, at the moment of writing.
        Command::Analyze { write_test, restore, .. } if *write_test || *restore => Some(Gate {
            action: Action::AnalysisWrite,
            warning: None,
            confirmed: false,
            asks_itself: true,
        }),
        Command::Backup { restore: Some(_), .. } => {
            Some(gate(Action::BackupRestore, Some("backup-restore-warning"), yes))
        }
        Command::Gps { .. } => Some(gate(Action::GpsUpload, Some("risk-gps-confirm"), yes)),
        Command::Wifi { write: Some(_), .. } => {
            Some(gate(Action::WifiSave, Some("wifi-confirm"), yes))
        }
        Command::Stream { write: Some(_), .. } => {
            Some(gate(Action::StreamSave, Some("stream-confirm"), yes))
        }
        Command::Firmware { restore_version, set_version, .. }
            if *restore_version || set_version.is_some() =>
        {
            Some(gate(Action::FirmwareSetVersion, Some("firmware-set-version-hint"), yes))
        }
        Command::Firmware { flash: true, .. } => {
            Some(gate(Action::FirmwareFlash, Some("firmware-warning"), yes))
        }
        Command::Apps { action: Some(AppsAction::Backup { .. }) } => {
            Some(gate(Action::AppBackup, Some("app-backup-confirm"), yes))
        }
        Command::Files { action: FilesAction::Delete { .. } }
        | Command::Files { action: FilesAction::Cleanup { delete: true, .. } } => {
            Some(gate(Action::LibraryDelete, Some("library-delete-warning"), yes))
        }
        Command::Files { action: FilesAction::Accept { .. } } => {
            Some(gate(Action::LibraryAccept, Some("library-accept-warning"), yes))
        }
        Command::Files { action: FilesAction::ToCard { .. } } => {
            Some(gate(Action::CardWrite, Some("card-warning"), yes))
        }
        _ => None,
    }
}

fn run(cmd: &Command, yes: bool, l: &Localizer) -> Result<(), Box<dyn std::error::Error>> {
    // `library:<id|name>` stands for a file of the library wherever a file is read.
    let input = |path: &PathBuf| input_path(l, path);
    let input_opt = |path: &Option<PathBuf>| path.as_ref().map(input).transpose();
    match cmd {
        Command::License { third_party } => {
            license_command(l, *third_party);
        }
        Command::Apk2spk { input, output } => {
            tool_command(
                l,
                ToolRequest::ApkToSpk { input: input.clone(), output: output.clone() },
            )?;
        }
        Command::Spk2apk { input, output } => {
            tool_command(
                l,
                ToolRequest::SpkToApk { input: input.clone(), output: output.clone() },
            )?;
        }
        Command::Wbi { action } => {
            wbi_command(l, action)?;
        }
        Command::PrintBackup { file } => {
            tool_command(l, ToolRequest::PrintBackup { input: input(file)? })?;
        }
        Command::DumpBackup { file, out, include_sensitive } => {
            dump_backup_command(
                l,
                &input(file)?,
                out,
                pmca_app::compare::Privacy::including(*include_sensitive),
            )?;
        }
        Command::CompareBackups {
            files,
            out,
            include,
            only_writable,
            only_named,
            only_fw_named,
            only_switches,
            similar_distance,
            no_auto_noise,
            by_name,
            include_sensitive,
        } => {
            compare_backups_command(
                l,
                &files.iter().map(input).collect::<Result<Vec<_>, _>>()?,
                out.as_deref(),
                include.as_deref(),
                *only_writable,
                *only_named,
                *only_fw_named,
                *only_switches,
                *similar_distance,
                !*no_auto_noise,
                *by_name,
                pmca_app::compare::Privacy::including(*include_sensitive),
            )?;
        }
        Command::Privacy => privacy_command(l),
        Command::PrintUsageLog { file } => {
            tool_command(l, ToolRequest::PrintUsageLog { input: input(file)? })?;
        }
        Command::PrintCamset { file, against, backup } => {
            tool_command(
                l,
                ToolRequest::PrintCamset {
                    input: input(file)?,
                    against: input_opt(against)?,
                    backup: input_opt(backup)?,
                },
            )?;
        }
        Command::GuessFirmware { file } => {
            tool_command(l, ToolRequest::GuessFirmware { input: input(file)? })?;
        }
        Command::XpdChecksum { file } => {
            tool_command(l, ToolRequest::XpdChecksum { input: file.clone() })?;
        }
        Command::Photo { file } => {
            photo_command(l, file)?;
        }
        Command::Info => {
            info_command(l)?;
        }
        Command::MassStorage => {
            let mut sink = |event: pmca_app::ProgressEvent| println!("{}", event.message);
            pmca_app::switch_to_mass_storage(l, &mut sink)?;
        }
        Command::UsageLog { out } => {
            let name = format!("Usagelog_{}.bin", pmca_app::library::stamp());
            let out_spec = out.as_ref();
            let out = out
                .as_ref()
                .map(|p| output_path(l, p, pmca_app::library::Tab::Logs, &name))
                .transpose()?;
            usage_log_command(l, out.as_deref())?;
            if let (Some(spec), Some(path)) = (out_spec, &out)
                && pmca_app::library::is_save_target(spec)
                && path.exists()
            {
                pmca_app::library::saved(path, true)?;
            }
        }
        Command::Updatershell { model, fdat_file, fdat_dir, flash } => {
            let fdat_file = input_opt(fdat_file)?;
            updatershell_command(l, model.as_deref(), fdat_file.as_deref(), fdat_dir, *flash)?;
        }
        Command::Install { apk, app, source, out, cert, allow_non_bitmap_icon } => {
            let apk = input_opt(apk)?;
            install_command(
                l,
                apk.as_deref(),
                app.as_deref(),
                source.as_deref(),
                out.as_deref(),
                cert.as_deref(),
                *allow_non_bitmap_icon,
            )?;
        }
        Command::Apps { action: None | Some(AppsAction::List) } => {
            apps_command(l)?;
        }
        Command::Apps { action: Some(AppsAction::Backup { out, fdat_dir, .. }) } => {
            apps_backup_command(l, out.as_deref(), fdat_dir, true)?;
        }
        Command::Sources { action } => {
            sources_command(l, action)?;
        }
        Command::Projects { action } => {
            projects_command(l, action)?;
        }
        Command::Serviceshell => {
            serviceshell_command(l)?;
        }
        Command::Driver { action } => {
            driver_command(l, action)?;
        }
        Command::Keys { action } => {
            keys_command(l, action)?;
        }
        Command::Plugins { action } => {
            plugins_command(l, action)?;
        }
        Command::Files { action } => {
            files_command(l, action)?;
        }
        Command::Update => {
            update_command(l, yes)?;
        }
        Command::Tweaks { enable, disable, set, accept_caution, undo, whole_image, .. } => {
            let write = match (undo, whole_image) {
                (true, _) => TweakWrite::Undo,
                (_, true) => TweakWrite::WholeImage,
                _ => TweakWrite::Default,
            };
            tweaks_command(l, enable, disable, set, *accept_caution, write)?;
        }
        Command::Analyze { setting, values, write_test, out, restore } => {
            if *restore {
                analyze_restore_command(l)?;
            } else {
                let setting = setting.as_deref().unwrap_or_default();
                analyze_command(l, setting, values, *write_test, out.as_deref())?;
            }
        }
        Command::Backup { save, restore, other_camera, .. } => {
            let name = format!("Backup_{}.bin", pmca_app::library::stamp());
            let save_spec = save.as_ref();
            let save = save
                .as_ref()
                .map(|p| output_path(l, p, pmca_app::library::Tab::Backup, &name))
                .transpose()?;
            let restore = input_opt(restore)?;
            backup_command(l, save.as_deref(), restore.as_deref(), *other_camera)?;
            if let (Some(spec), Some(path)) = (save_spec, &save)
                && pmca_app::library::is_save_target(spec)
            {
                pmca_app::library::saved(path, true)?;
            }
        }
        Command::Gps { file } => {
            gps_command(l, file.as_deref())?;
        }
        Command::Wifi { write, out, multi } => {
            wifi_command(l, write.as_deref(), out.as_deref(), *multi)?;
        }
        Command::Stream { write, out } => {
            stream_command(l, write.as_deref(), out.as_deref())?;
        }
        Command::Firmware { file, flash, reflash, restore_version, set_version, .. } => {
            let file = input_opt(file)?;
            firmware_command(
                l,
                file.as_deref(),
                *flash,
                *reflash,
                *restore_version,
                set_version.as_deref(),
            )?;
        }
    }
    Ok(())
}

/// Run one of the file operations and print what it produced.
///
/// The work itself lives in [`pmca_app::tools`] so that the window can offer
/// the same five operations; all that is left here is deciding where the text
/// goes. The report — a backup dump, a payload offset — is printed after the
/// summary line, because a summary that scrolls off the top of a long dump is
/// no summary at all.
fn tool_command(l: &Localizer, request: ToolRequest) -> Result<(), Box<dyn std::error::Error>> {
    let outcome = pmca_app::tools::run(l, &request)?;
    println!("{}", outcome.message);
    if let Some(report) = outcome.report {
        print!("{report}");
    }
    Ok(())
}

/// Print the acknowledgements, the origin of this port and the license.
///
/// The paragraphs come from the shared catalogue, so this prints what the GUI
/// shows. Lines are left unwrapped: the terminal knows its own width, and
/// breaking the text here would break it in the wrong places for the languages
/// that do not put spaces between words.
///
/// The dependency notices are behind `--third-party` rather than appended,
/// because there are several hundred of them: printed unasked they would push
/// everything above them out of the scrollback, which would hide the licence
/// in the act of showing it.
fn license_command(l: &Localizer, third_party: bool) {
    let about = pmca_app::about::info();

    if third_party {
        print!("{}", about.third_party_text);
        return;
    }

    for section in about.sections {
        println!("{}", l.tr(section.heading));
        for key in section.body {
            println!("  {}", l.tr(key));
        }
        if !section.people.is_empty() {
            println!("  {}", section.people.join(", "));
        }
        println!();
    }

    println!("{}", l.tr("about-license-full"));
    for line in about.license_text.lines() {
        println!("  {line}");
    }
    println!();

    println!("{}", l.tr("about-links-heading"));
    for link in about.links {
        println!("  {}", l.tr(link.label));
        println!("    {}", link.url);
    }
    println!();

    println!("{}", l.tr("about-third-party-heading"));
    println!("  {}", l.tr("about-third-party-body"));
    println!();

    println!("{}: {} ({})", l.tr("about-version"), about.version, about.license);
}

/// Write `value` as pretty JSON to `path`, or to stdout when no path is given.
fn emit_json<T: serde::Serialize>(
    value: &T,
    path: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let json = serde_json::to_string_pretty(value)?;
    match path {
        Some(path) => std::fs::write(path, json)?,
        None => println!("{json}"),
    }
    Ok(())
}

/// Print `label: value` when a value is present, otherwise skip the line.
fn print_field(l: &Localizer, key: &str, value: Option<&str>) {
    if let Some(v) = value
        && !v.is_empty()
    {
        println!("{}: {}", l.tr(key), v);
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
