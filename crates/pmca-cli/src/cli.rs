//! The command-line grammar: the top-level arguments and every subcommand.

use crate::*;

mod actions;

pub(crate) use actions::*;

/// PMCA-RE RELOADED — a toolkit for Sony cameras (command line).
#[derive(Parser)]
#[command(name = "pmca-console", version, about)]
#[command(after_help = concat!(
    "Ported from Sony-PMCA-RE by ma1co (https://github.com/ma1co/Sony-PMCA-RE),\n",
    "published under the same MIT license. Run `pmca-console license` for the\n",
    "acknowledgements, the reason for the port and the license in full.",
))]
pub(crate) struct Cli {
    /// UI language (BCP-47, e.g. `de-DE`). Defaults to the system locale.
    #[arg(long, global = true)]
    pub(crate) lang: Option<String>,

    /// Answer a change's question with yes (for scripts). A dangerous step
    /// still asks.
    #[arg(long, short = 'y', global = true)]
    pub(crate) yes: bool,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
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
    /// for you. Writing through the whole image always asks.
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
        /// saved first. Always asks.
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
        /// Write the places that followed the menu in the settings
        /// catalogue's formats to this file, to contribute them.
        #[arg(long, value_name = "FILE")]
        observations: Option<PathBuf>,
        /// Write back the value an interrupted write test left on the camera.
        #[arg(long, conflicts_with_all = ["setting", "values", "write_test", "out", "observations"])]
        restore: bool,
    },
    /// Find where several menu settings are stored, in one run.
    ///
    /// Each setting is switched between two values, as `--setting
    /// "Name=first,second"`; up to 20 settings take at most eight snapshots,
    /// where the function analysis takes three per setting. Before every
    /// snapshot the console says which settings to switch. Reads only.
    AnalyzeGroup {
        /// A setting and its two values, `Name=first,second`; the first is the
        /// one set now. Give it once per setting.
        #[arg(long = "setting", required = true)]
        settings: Vec<String>,
        /// Also save the report to this file.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Write the places found in the settings catalogue's formats to this
        /// file, to contribute them.
        #[arg(long, value_name = "FILE")]
        observations: Option<PathBuf>,
    },
    /// Save the camera's whole backup image to a file, or write one back.
    ///
    /// `Backup.bin` is the camera's raw settings memory, not a firmware `.dat`.
    /// Saving only reads; restoring overwrites the settings memory, needs
    /// `--confirm` and always asks. A backup of another model is never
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
    /// Check known findings against the connected camera.
    ///
    /// The findings come from a file: a shared analysis report
    /// (`pmca-analysis/1`, as `analyze --out` writes it) or a JSON list of
    /// `{ "id", "label", "variants": [{ "label", "hex" }] }`. Reading is the
    /// default and changes nothing. `--write N --value V` then writes value V of
    /// finding N as a test, asks what the menu shows, and writes the original
    /// back; it asks for the confirmation word first. Use your own camera only.
    #[command(group(clap::ArgGroup::new("reference_source").required(true).args(["file", "restore"])))]
    Reference {
        /// The findings to check.
        file: Option<PathBuf>,
        /// Write test for this finding (1-based, as listed).
        #[arg(long, value_name = "N", requires = "value", conflicts_with = "restore")]
        write: Option<usize>,
        /// The value to write: its label or its number (1-based).
        #[arg(long, value_name = "V", requires = "write")]
        value: Option<String>,
        /// Save the result as JSON.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// Write back the value an interrupted write test left on the camera.
        #[arg(long, conflicts_with_all = ["file", "out"])]
        restore: bool,
    },
    /// Check the settings catalogue against the connected camera, or a backup.
    ///
    /// Only reads. For every place the catalogue gives for this model, the
    /// backup must hold the property, with the expected size, factory value
    /// and a value the setting can take. Shows the places that do not fit;
    /// `--all` shows every one.
    ///
    /// `--remote` checks through the camera's remote interface instead (USB
    /// mode "PC Remote"): it changes picture settings one at a time, reads
    /// which record of the settings file changed, and sets each back. Needs
    /// `--confirm`.
    CatalogCheck {
        /// A `Backup.bin` to check instead of the connected camera.
        #[arg(long, value_name = "FILE", conflicts_with = "remote")]
        file: Option<PathBuf>,
        /// With --file, skip untried locations beyond a declared subsystem table.
        #[arg(long, requires = "file")]
        within_table: bool,
        /// Check through the remote interface, changing settings for a moment.
        #[arg(long, requires = "confirm")]
        remote: bool,
        /// With `--remote`: try every setting the camera offers, not only
        /// picture settings (never connection, storage or lens).
        #[arg(long, requires = "remote")]
        extended: bool,
        /// Confirm changing settings for a moment.
        #[arg(long)]
        confirm: bool,
        /// With `--remote`: write the confirmed places in the catalogue's
        /// formats, to contribute them.
        #[arg(long, value_name = "FILE", requires = "remote")]
        observations: Option<PathBuf>,
        /// The firmware version the backup is from, when checking a file.
        #[arg(long, value_name = "VERSION", requires = "file")]
        firmware: Option<String>,
        /// List every place, not only those that do not fit.
        #[arg(long)]
        all: bool,
        /// Also save the report as JSON.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Check the Chinese menu fonts of the camera, or put missing ones back.
    ///
    /// Newer bodies keep these fonts in `/tmp/images`; a clean-up for markets
    /// without Chinese removes them, and the language list then restarts the
    /// camera at its Chinese rows. Without `--restore` this only reads.
    /// `--restore` writes Sony's files from the camera's official firmware
    /// update, taken from a folder; only missing files, never over one that is
    /// there, each read back.
    Fonts {
        /// Folder holding the font files from the official firmware update.
        #[arg(long, value_name = "DIR", requires = "confirm")]
        restore: Option<PathBuf>,
        /// Confirm writing to the camera.
        #[arg(long)]
        confirm: bool,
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
    /// non-destructively first; writing it requires `--flash` and a yes at
    /// the prompt.
    Firmware {
        /// The firmware `.dat` file to flash (omit for --restore-version / --set-version).
        file: Option<PathBuf>,
        /// Perform the destructive switch-to-updater and firmware write.
        #[arg(long)]
        flash: bool,
        /// Accepted for older scripts; the prompt asks regardless.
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
    /// LUT files (`.cube`) on a camera's memory card or in a folder.
    ///
    /// The camera imports user LUTs itself, from MENU › Manage User LUTs ›
    /// Import, where it asks for the card. They have to lie in
    /// `PRIVATE/SONY/PRO/LUT` on an SD card and in `SONY/PRO/LUT` on a
    /// CFexpress Type A card; `write` puts them there. The camera cannot hand
    /// its user LUTs back, but it saves the LUT next to recordings made with
    /// Embed LUT File on (`PRIVATE/M4ROOT/GENERAL/LUT`); `list` and `backup`
    /// include those. Without `--slot` or `--dir` the card in the connected
    /// camera is used (slot 1 when it has two).
    Luts {
        #[command(subcommand)]
        action: LutsAction,
    },
    /// Settings files (`CAMSET*.DAT`) on a camera's memory card or in a folder.
    ///
    /// The camera writes and loads them with MENU › Setup › Save/Load Settings,
    /// up to ten per card, and loads only files of its own model. They lie in
    /// one folder per model, `PRIVATE/SONY/SETTING/<model>/CAMSET`; `write`
    /// only uses a model folder the card already has, so save once on the
    /// camera first. Without `--slot` or `--dir` the card in the connected
    /// camera is used.
    Camsets {
        #[command(subcommand)]
        action: CamsetsAction,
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
