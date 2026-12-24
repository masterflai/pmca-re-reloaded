//! The actions of the subcommands that group several operations.

use crate::*;

/// Operations on local Sony warm-boot RAM images (no camera connection).
#[derive(Subcommand)]
pub(crate) enum WbiAction {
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
pub(crate) enum FilesAction {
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
        /// Delete for good instead, for a selection larger than the recycle bin.
        #[arg(long)]
        permanently: bool,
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
pub(crate) enum FilesTransfer {
    Move,
    Copy,
    Leave,
}

/// What [`FilesAction::Tag`] does with the tag.
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum TagOp {
    Add,
    Remove,
}

/// A setting switched on or off.
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Switch {
    On,
    Off,
}

/// What [`Command::Plugins`] should do.
#[derive(Subcommand)]
pub(crate) enum PluginsAction {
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

/// Where [`Command::Luts`] and [`Command::Camsets`] work: a card slot of the connected camera, or a folder.
#[derive(clap::Args, Clone)]
pub(crate) struct LutPlace {
    /// The card in this slot of the connected camera (1 or 2).
    #[arg(long, conflicts_with = "dir")]
    pub slot: Option<u8>,
    /// A folder instead: a card in a reader, or any folder of LUTs.
    #[arg(long)]
    pub dir: Option<PathBuf>,
}

/// What [`Command::Luts`] should do.
#[derive(Subcommand)]
pub(crate) enum LutsAction {
    /// List the cards found, and the LUTs on the chosen one.
    List {
        #[command(flatten)]
        place: LutPlace,
    },
    /// Copy LUTs off the card into the library, or into `--out`.
    Backup {
        /// File names as `list` shows them; all LUTs when none is given.
        names: Vec<String>,
        #[command(flatten)]
        place: LutPlace,
        /// The folder to copy to instead of the library.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Write LUT files to the card's import folder. Asks first.
    Write {
        /// `.cube` files, or library files as `library:<id|name>`.
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        place: LutPlace,
        /// The card is an SD card (`PRIVATE/SONY/PRO/LUT`), when its folders do not tell.
        #[arg(long, conflicts_with = "cfexpress")]
        sd: bool,
        /// The card is a CFexpress Type A card (`SONY/PRO/LUT`).
        #[arg(long)]
        cfexpress: bool,
        /// Replace a LUT of the same name with other content.
        #[arg(long)]
        overwrite: bool,
        /// Keep the 33-point form of a LUT interpolated for the card in the library too.
        #[arg(long)]
        keep_copy: bool,
    },
    /// Delete LUTs from the card. Asks first.
    Delete {
        /// File names as `list` shows them.
        #[arg(required = true)]
        names: Vec<String>,
        #[command(flatten)]
        place: LutPlace,
    },
    /// Make camera-ready copies: a grid other than 17 or 33 interpolated to
    /// 33 points, a name the camera lists. Into the library, or `--out`.
    Prepare {
        /// `.cube` files, or library files as `library:<id|name>`.
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// The folder to put the copies in instead of the library.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Rebuild the card's import folder with these LUTs first, so they are
    /// among the 64 the camera lists. Asks first.
    Order {
        /// File names as `list` shows them, in the order wanted.
        #[arg(required = true)]
        first: Vec<String>,
        #[command(flatten)]
        place: LutPlace,
    },
}

/// What [`Command::Camsets`] should do.
#[derive(Subcommand)]
pub(crate) enum CamsetsAction {
    /// List the settings files on the chosen card or folder.
    List {
        #[command(flatten)]
        place: LutPlace,
    },
    /// Copy settings files off the card into the library, or into `--out`.
    Backup {
        /// File names as `list` shows them; all files when none is given.
        names: Vec<String>,
        #[command(flatten)]
        place: LutPlace,
        /// The folder to copy to instead of the library.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Write settings files to the card as `CAMSETnn.DAT`. Asks first.
    ///
    /// Without `--number` each file gets the next free number; when there are
    /// fewer free numbers than files, nothing is written.
    Write {
        /// Settings files, or library files as `library:<id|name>`.
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// The number to save a single file under, 1 to 10.
        #[arg(long)]
        number: Option<u8>,
        #[command(flatten)]
        place: LutPlace,
        /// Replace a file of that number with other content.
        #[arg(long)]
        overwrite: bool,
    },
    /// Delete settings files from the card. Asks first.
    Delete {
        /// File names as `list` shows them.
        #[arg(required = true)]
        names: Vec<String>,
        #[command(flatten)]
        place: LutPlace,
    },
    /// Show what a settings file holds, record by record, named where an
    /// installed name table knows the record.
    Show {
        /// A settings file, or a library file as `library:<id|name>`.
        file: PathBuf,
        /// A second file to compare with.
        #[arg(long)]
        against: Option<PathBuf>,
        /// Only the records whose values differ from `--against`.
        #[arg(long, requires = "against")]
        differences: bool,
    },
    /// Show the memory sets of a library settings file with your titles, or
    /// give one of them a title.
    ///
    /// Titles are kept in the library; neither the file nor the camera changes.
    Title {
        /// The library file, by id or name (`library:<id|name>` works too).
        file: String,
        /// The place: the memory set's number, or M1 to M4 for the memory
        /// card's. Without it, all places are listed.
        place: Option<String>,
        /// The new title, at most 40 characters.
        #[arg(requires = "place", conflicts_with = "clear")]
        text: Option<String>,
        /// Remove the title of this place.
        #[arg(long, requires = "place")]
        clear: bool,
    },
    /// Hardware probe: read the settings file from the connected camera over
    /// PTP, printing every step and saving the raw answers into `--out`.
    #[command(hide = true)]
    ProbeCamera {
        /// The folder for the raw answers and the file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Read the settings file straight from the connected camera into the
    /// library, no card needed. The camera's USB connection has to be set to
    /// "PC Remote". A file the library already holds is not kept twice.
    ReadCamera,
}

/// What [`Command::Apps`] should do.
#[derive(Subcommand)]
pub(crate) enum AppsAction {
    /// List the apps your sources offer (the default).
    List,
    /// List the apps installed on the camera, read from its package list in
    /// service mode. Nothing is installed or changed.
    Installed {
        /// Also list the camera's own system apps.
        #[arg(long)]
        system: bool,
    },
    /// Copy the apps installed on the camera to this computer.
    ///
    /// The apps are read in service mode: nothing restarts and nothing is
    /// reset. Without `--package` every app a user installed is copied, as the
    /// camera's package list names them. With `--updater` the camera restarts
    /// into updater mode instead, for bodies whose service mode refuses the
    /// apps: a payload that lasts until the camera is switched off is written
    /// to it, its app storage is only read, but the restart can reset its
    /// settings (see `--keep-settings`). Each app is saved as
    /// `<package>-<version>.apk` in a folder named after the camera's model and
    /// serial number, in the library's app folder. Install a saved file with
    /// `install --apk`. Back up your own camera only.
    Backup {
        /// The folder to create the camera's folder in (default: the folder
        /// chosen in the window, else the library's app folder). Outside the
        /// library each app gets a `.sha256` file.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Directory holding the bundled updater firmware images.
        #[arg(long, default_value = "updatershell/bodyfs")]
        fdat_dir: PathBuf,
        /// Accepted for older scripts; the prompt asks regardless.
        #[arg(long)]
        confirm: bool,
        /// Back up only this package (repeatable); `apps installed` lists them.
        #[arg(long = "package", value_name = "PACKAGE")]
        packages: Vec<String>,
        /// Use updater mode instead of service mode.
        #[arg(long)]
        updater: bool,
        /// In updater mode: save the camera's settings into the library first
        /// (over service mode), and print how to write them back after the
        /// power cycle.
        #[arg(long)]
        keep_settings: bool,
    },
}

/// What [`Command::Sources`] should do.
#[derive(Subcommand)]
pub(crate) enum SourcesAction {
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
    /// Build a `pmca-source.yaml` entry for your own repository.
    ///
    /// With `owner/repo`, every field you do not give is filled from the
    /// repository on GitHub, as the window's publish form does. Printed, or
    /// written with `--out`. Nothing is uploaded; add the file to your
    /// repository and give it the topic `pmca-source` yourself.
    Yaml {
        /// Your repository, `owner/repo` or its address on GitHub.
        repo: Option<String>,
        /// The entry is a plugin, not an app.
        #[arg(long)]
        plugin: bool,
        /// The app's package name (from its APK) or the plugin's id.
        #[arg(long)]
        package: Option<String>,
        /// Display name.
        #[arg(long)]
        name: Option<String>,
        /// Author.
        #[arg(long)]
        author: Option<String>,
        /// One-line description.
        #[arg(long)]
        desc: Option<String>,
        /// Website.
        #[arg(long)]
        homepage: Option<String>,
        /// The app's signing certificate, SHA-256.
        #[arg(long)]
        cert_sha256: Option<String>,
        /// Write the entry to this file instead of printing it.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
}

/// What [`Command::Projects`] should do.
#[derive(Subcommand)]
pub(crate) enum ProjectsAction {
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
pub(crate) enum KeysAction {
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
pub(crate) enum DriverAction {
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
