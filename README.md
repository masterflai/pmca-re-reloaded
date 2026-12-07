<p align="center">
  <img src="crates/pmca-gui/src-tauri/icons/icon.png" width="112" alt="PMCA-RE RELOADED logo">
</p>

<h1 align="center">PMCA-RE RELOADED</h1>

<p align="center">
  <b>A desktop toolkit for Sony cameras — over plain USB, on Windows, macOS and Linux.</b><br>
  Camera information, apps, firmware, backups and a library for all your camera files, in one application.
</p>

<p align="center">
  <a href="https://github.com/masterflai/pmca-re-reloaded/releases/latest"><img src="https://img.shields.io/github/v/release/masterflai/pmca-re-reloaded?label=release&color=0078d4" alt="Latest release"></a>
  <a href="https://github.com/masterflai/pmca-re-reloaded/actions/workflows/ci.yml"><img src="https://github.com/masterflai/pmca-re-reloaded/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-555" alt="Windows, macOS, Linux">
  <img src="https://img.shields.io/badge/languages-27-555" alt="27 languages">
  <a href="LICENSE.txt"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT license"></a>
</p>

<p align="center">
  <a href="https://github.com/masterflai/pmca-re-reloaded/releases/latest"><b>Download</b></a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#library">Library</a> ·
  <a href="#supported-devices">Supported devices</a> ·
  <a href="#publish-your-own-apps-and-plugins"><b>Publish apps &amp; plugins</b></a> ·
  <a href="#safety">Safety</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/library-dark.png">
    <img src="docs/images/library-light.png" width="49%" alt="Library: firmware, backups, a camera settings file, an app, a usage log and a changelog in one list; the official Windows updater for the connected ILCE-6000 is open beside it, marked as official, newest and for my camera">
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/library-firmware-dark.png">
    <img src="docs/images/library-firmware-light.png" width="49%" alt="Library, firmware only, grouped by model: a Windows updater for the ILCE-6000, a macOS updater for the ILCE-7M3, and two memory-card updates for the ILCE-7M4, of which the intermediate version 1.05 is open and says to install it before 6.02">
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/app-install-dark.png">
    <img src="docs/images/app-install-light.png" width="49%" alt="Applications area: apps from several sources in one list, three selected apps being installed one after another, the second at 64 percent">
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/camera-info-dark.png">
    <img src="docs/images/camera-info-light.png" width="49%" alt="Overview area: the camera card at the top of the menu and the camera info of a connected ILCE-6000 with example data">
  </picture>
</p>

PMCA-RE RELOADED talks to Sony cameras and other Sony imaging devices through
their USB interfaces — from early NEX and Alpha bodies to current models, and
from compact cameras to action cameras. What a device offers depends on its
generation; the *Camera info* page shows what applies to the one connected.
It reads what the device knows about itself, installs apps although Sony's app
store has closed, runs firmware updates, and gives careful, reversible access
to the settings memory.
It is a desktop application with a command line beside it, written from scratch
in Rust, and it needs neither Python nor extra driver tools.

> **Independent project.** Not made by, endorsed by, or connected to Sony.
> "Sony", "PlayMemories", "α"/"Alpha" and the camera model names are trademarks
> of Sony Group Corporation, used only to say which cameras this tool speaks to.
> **Use it with cameras you own.** Some functions change settings inside the
> camera and may affect your warranty — read [Safety](#safety) first. The
> software comes without warranty; see [LICENSE.txt](LICENSE.txt).

## Why PMCA-RE RELOADED

| | |
|---|---|
| **One app, three systems** | A desktop app for Windows, macOS and Linux, plus `pmca-console` for scripts and experts. Both share the same core. |
| **No driver hunting** | Most tasks use the drivers your system already has. Where raw USB is unavoidable, the program assigns the driver itself — no Zadig — and removes it again afterwards. |
| **Safety net built in** | Every write to the settings memory is preceded by a saved copy, read back and compared, and can be rolled back. Every action is marked as safe, changing or dangerous before you start it. |
| **One place for camera files** | The library keeps firmware, backups, apps, logs and documents together, recognises Sony's official firmware files and notices when a file changes. [More](#library) |
| **Your keys, not ours** | No Sony key material and no Sony firmware files ship with the program. Functions that need keys use material you import yourself. |
| **Private by design** | No telemetry, no account. The network is used only by the features that obviously need it, and only when you use them. |
| **Keeps itself current** | The desktop app updates itself through a signed, in-app updater; the command line does the same with `pmca-console update`. Each verifies the download against a key built into the program before installing it. |
| **Extensible** | Plugins add languages, compatibility notes, settings and sandboxed WebAssembly tools. |
| **Open to every developer** | Anyone can publish camera apps and plugins from a GitHub repository of their own — no store, no approval, no central hosting. Users add the sources they choose. [How to publish](#publish-your-own-apps-and-plugins) |
| **27 languages** | Every text is translated, and each translation can be edited from within the app. |

## What it does

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/demo-dark.gif">
    <img src="docs/images/demo-light.gif" width="720" alt="Short demo: reading the camera info, loading the app list from several sources, installing three apps, opening the library, and narrowing it to firmware grouped by model">
  </picture>
</p>

The menu on the left is sorted by what you want to do. A card at its top shows
the connected camera; each area opens with tabs for its pages, and every action
carries a mark — **safe** (only reads), **changes** (asks once) or **danger**
(a checklist to tick before it runs).

| Area | Pages |
|---|---|
| **Overview** | Welcome, camera info, camera compatibility |
| **Applications** | Community apps, app from a file, APK ↔ SPK, back up apps, projects |
| **Camera settings** | Tweaks, GPS, access points, live streaming |
| **Back up and check** | Backup, analysis, file tools |
| **Library** | Your camera files — see [Library](#library) |
| **Workshop** | Firmware update, service shell, updater shell, diagnosis |

**Camera information** — model, firmware version, serial number and USB mode at
a glance, and what the compatibility list says about the model; plus the
shutter count, read from any ARW, JPEG or HEIF photo the camera took. No keys
and no driver change needed.

**Apps** — Sony's PlayMemories store has been shut down; installing apps still
works. Install an `.apk` file you have, or pick one from the
[sources](#app-and-plugin-sources) you have added. Recommended start:
[OpenMemories: Tweak](https://github.com/ma1co/OpenMemories-Tweak).
The apps installed on your camera can be backed up into the library and
installed again later, even once their source is gone. "Read the camera's apps"
lists every app on the camera, with what the sources and the library know about
it, and backs up some or all of them in one go. Both the list and the backup
come through service mode — no restart, nothing reset — on the bodies whose
service mode hands the app folder over (verified on the ILCE-6000 and the
DSC-RX1RM2; needs the service-mode keys). Where it does not, the apps can still
be copied in the camera's update mode, which only reads its app storage;
because that restart can reset the camera's settings, they are saved first and
written back with one click once the camera has been switched off and on. The
same option guards the updater shell.

**APK ↔ SPK** — wrap an `.apk` in the `.spk` package the camera's installer
takes, or unwrap one, straight into the library (needs the SPK key material).

**Settings memory** — read and change settings the camera has but does not show
in its menu, such as the video recording limit, all menu languages or the
PAL/NTSC video system. Each change is backed up, verified and reversible.

**Backup** — save the camera's whole settings memory as one file, and write it
back later. The file lands in the library, marked as read straight from the
camera.

**Library** — one folder for every file that belongs to your cameras, with
official Sony firmware recognised by its checksum. See [Library](#library).

**Network settings** — GPS assist data, and the access points and settings of
the live-streaming feature.

**Firmware** — check an official Sony firmware file against the connected camera
and install it, or start the updater shell: the camera boots its update mode
and runs this project's own code instead of an update, so the installed firmware
stays untouched. The update image for that is generated on your computer.
*Flashing official firmware has been tried on a real camera; it is the
most destructive action here and is unconfirmed on other models, so treat it
with care. Re-flashing the same or an older version works in two steps — the
image is accepted at a raised version, then the camera's real version is written
back over service mode.*

**Diagnosis** — read-only help when something does not work: which Windows
services keep the camera busy, and the camera's internal usage log, read and
shown as numbers, and saved as a file if you like.

**File tools** — inspect backup images, usage logs and firmware files offline.

**Analysis** *(for the curious)* — tools for people who want to look inside the
settings memory: browse it by group, find out where a menu setting is stored,
or lay the memory of two cameras side by side. They work on saved files too,
and only read unless you ask for a write test.

**Expert shells** — the service shell and the updater shell give direct access
to the camera's Linux system. Hidden behind an *Advanced mode* switch in the
app, so reaching them stays a deliberate step.

**Updates itself** — the desktop app and `pmca-console` can fetch a newer
release, check its signature against a key built into the program, and install
it on your word — never on their own. See [Updating](#updating).

## Library

The library keeps every file that belongs to your cameras in one folder —
firmware, backups, apps, logs and documents — and tells you what each file
is, which camera it is for and whether it is still the file it was. In the app
it is the *Library* area; the console calls it `files`.

### What goes in

Import single files or whole folders, or drop them onto the page. Each file
is recognised by its content, not by its name, and sorted into a group:

| Group | Holds |
|---|---|
| **Firmware** | Sony's updaters for Windows (`.exe`) and macOS (`.dmg`), and update files the camera installs from a memory card |
| **CAMSET** | settings files saved through the camera's own menu |
| **Backups** | complete settings backups, and the safety copies taken before a change |
| **Apps** | camera apps (`.apk`) |
| **Memory**, **Logs** | memory images, usage logs and other logs |
| **LUTs** | `.cube` LUTs, with title, table size, input profile and whether a Sony camera imports them |
| **Keys** | imported key files — shown with name, size and checksum only, never exported |
| **Documents** | manuals, changelogs and notes, with a label you can choose |

What the program reads from a camera lands here by itself: backups, usage logs
and the safety copy taken before every write. Such files are marked
*Original from camera* for as long as they stay unchanged. A backup shows a
short code for the camera body instead of its serial number; the code comes
from a key that never leaves this computer, and the serial number cannot be
read back from it.

### Firmware, recognised

PMCA ships no firmware. Files you downloaded from Sony are recognised by their
checksum and shown with model, version, release date and where they run —
Windows updater, macOS updater, or memory card. Marks in the list tell you at a
glance which file is *Official*, the *Newest* for its model, an *Intermediate*
version, or for *My camera* — the one that is connected.

The pictures at the top show the three cases:

* an older body such as the α6000 is updated with Sony's Windows `.exe`;
* the same kind of updater exists as a `.dmg` for macOS — on another system
  the library says that it does not run there;
* a newer body such as the α7 IV takes its update from a memory card, and some
  versions need an intermediate version first. The library marks it and says
  which version to install before which.

For each official file the library sums up what the update changes, in this
project's own words, and offers Sony's download page to copy. *Use for
firmware update* opens the firmware page with the file already chosen; *Copy
to memory card* writes a card update as `BODYDATA.DAT` to the card and reads it
back to make sure it arrived intact.

### LUTs on memory cards

Sony's video-capable bodies import user LUTs from the memory card (MENU ›
Manage User LUTs › Import) and ask which card to take. The file has to lie in
`PRIVATE/SONY/PRO/LUT` on an SD card and in `SONY/PRO/LUT` on a CFexpress
Type A card; it has to be a 3D `.cube` with a 17 or 33 grid (an ILCE-7CR
refuses a 65 grid but takes a 33 grid of 1.2 MB) and a name of at most 63
characters of plain ASCII (an ILCE-7CR does not list a name with an umlaut;
spaces are fine). The camera reads only the first 64 `.cube` files of the
folder, in the order they lie on the card, and leaves the rest out of its
menu without a word. The *LUTs* section of the *Memory card* page lists the LUTs on a card — connected
through the camera as mass storage or in a reader — or in any folder, saves
the chosen ones to the library or a folder, deletes them from the card, and
writes LUTs from the library or from files into the import folder, reading
each one back. LUTs past the 64th are marked. A name the camera would not
list gets one it does on the card (`My Look Ä.cube` becomes
`My Look Ae.cube`), a 65- or 64-point grid is interpolated to 33 points
(and kept in the library as well), and a file without a complete 3D table is
not written; the source stays as it is. A
camera cannot hand its user LUTs back; the LUTs it embeds
next to recordings (`PRIVATE/M4ROOT/GENERAL/LUT`) are listed too.

In the library, a LUT's detail shows a preview — a test picture made up here
(hue sweep, grey wedge, colour chart), encoded as the LUT expects and run
through it — and offers *Prepare for the camera*: a copy with a 65- or
64-point grid interpolated to 33 points and a name the camera lists. Photos
can be attached to a LUT, and the user slot it sits in can be noted (the
camera does not report that). On the card, LUTs with the same content are
marked, a filter narrows the list to one profile, and *Move ticked to the
front* rebuilds the import folder so the chosen LUTs are among the 64.

```
pmca-console luts list   [--slot 1|2 | --dir <folder>]
pmca-console luts backup [--slot 1|2 | --dir <folder>] [<name>...] [--out <folder>]
pmca-console luts write  [--slot 1|2 | --dir <folder>] <file|library:<id|name>>... [--sd|--cfexpress] [--overwrite] [--keep-copy]
pmca-console luts delete [--slot 1|2 | --dir <folder>] <name>...
pmca-console luts prepare <file|library:<id|name>>... [--out <folder>]
pmca-console luts order  [--slot 1|2 | --dir <folder>] <name>...
```

Without `--slot` or `--dir` the commands take the card of the connected
camera.

### Camera settings on memory cards

Save/Load Settings in the camera's Setup menu writes up to ten settings
files per card, `CAMSET01.DAT` to `CAMSET10.DAT`, into one folder per model
(`PRIVATE/SONY/SETTING/7CR/CAMSET` on an ILCE-7CR). Sony's Help Guides say a
camera loads only files of its own model, and that a file from another
system software version may fail to load. The *Camera settings* section of
the *Memory card* page lists them with model, firmware, video system and save
time, saves them to the library (named after model and date, so the many
`CAMSET01.DAT` stay apart), deletes them, and writes them back: several at
once, each to the next free number, with a table to choose other numbers; a
file without a free number is not written unless a taken number is chosen for
it, which replaces that file. It writes only into a model folder the card already has: save
once on the camera so it creates it. The files can hold a title name, lens
serial numbers and network settings.

```
pmca-console camsets list   [--slot 1|2 | --dir <folder>]
pmca-console camsets backup [--slot 1|2 | --dir <folder>] [<name>...] [--out <folder>]
pmca-console camsets write  [--slot 1|2 | --dir <folder>] <file|library:<id|name>>... [--number 1..10] [--overwrite]
pmca-console camsets delete [--slot 1|2 | --dir <folder>] <name>...
pmca-console camsets show   <file|library:<id|name>> [--against <file>] [--differences]
pmca-console camsets read-camera
```

Newer cameras also hand the settings file out directly over USB, without a
card, while their USB connection mode is set to *PC Remote*: *Read from the
camera* in the library's *CAMSET* tab (or `camsets read-camera`) asks the
camera to prepare it and keeps it in the library, marked as read from the
camera; a file the library already holds is not kept twice. With *Read
automatically whenever the camera connects* ticked (off by default), the
window does that each time a camera in *PC Remote* connects. Measured on an
ILCE-7CR: the file is the same as the one saved to a card. In MTP or mass
storage mode the camera does not offer it. Only reading is supported; settings
go back to the camera through a card.

A settings file's detail in the library shows what it holds, record by record,
and compares it with another one. Record *N* of the current settings is the
backup property `0x02cf000N` (measured on an ILCE-7CR), so a name table for
the model and firmware — installed as a plugin — names the records.

### Files you can trust

* **Changes are noticed.** An index in the folder remembers every file's
  checksum. A file whose content changed is flagged; you accept the new state
  or go back to a copy you trust. *Check all files* reads everything again.
* **Important files are write-protected.** Firmware, updaters and backups are
  protected from the start, so they are not renamed or deleted by mistake.
* **Nothing is lost by a click.** Deleting moves files to the recycle bin,
  after asking. A selection larger than the recycle bin holds (Windows will
  not take it there) is deleted only for good, after a question that says so.
  *Find duplicates* shows files with the same content, and for
  backups a clean-up keeps the newest ones and offers the rest for removal.
* **The folder is yours.** Files added, changed or removed outside the program
  show up within a few seconds. A `.sha256` file next to an imported file is
  checked on the way in, and one can be written next to every export. When you
  move the library to another folder, you choose whether its files move, are
  copied or stay where they are.

### Finding and using files

Search by name, note or tag; narrow the list to *Only for my camera*, to changed
or damaged files, or to one platform; group it by model; and sort by any
column. Every file can carry a note and tags. Wherever the program asks for a
file — firmware, backup, app, usage log — *From the library…* offers the
matching files, those for the connected camera first.

### From the console

```
pmca-console files list [--tab firmware|camset|backup|apps|luts|memory|logs|keys|other] [--json]
pmca-console files info <id|name>
pmca-console files import <file|folder> [--force]
pmca-console files export <id|name> <folder> [--sha256]
pmca-console files verify [<id|name>...]
pmca-console files note <id|name> [<text>|--clear]
pmca-console files tag <id|name> add|remove <tag>
pmca-console files category <id|name> [general|manual|service-manual|changelog|<own>|--clear]
pmca-console files cards
pmca-console files to-card <id|name> [--target <folder>]   # writes BODYDATA.DAT for the camera
pmca-console files protect <id|name>... [--off]
pmca-console files cleanup [--keep 3] [--delete]
pmca-console files rename <id|name> <new name>
pmca-console files duplicates
pmca-console files delete <id|name>... [--unprotect] [--permanently]   # moves to the recycle bin
pmca-console backup --restore library:<id|name> --confirm [--other-camera]
pmca-console backup --save            # into the library
```

Most commands that take a file also take `library:<id|name>`. A backup of
another model is never written to a camera. One read from another camera or
another region of the same model is written only after a warning
(`--other-camera` in the console); another camera's serial number is replaced
by the connected camera's own.

## Getting started

1. **Download** the [latest release](https://github.com/masterflai/pmca-re-reloaded/releases/latest)
   for your system (see [Downloads](#downloads)) and start it.
2. **Connect the camera** by USB. In the camera's menu, set *USB Connection* to
   *Auto* (on macOS: *MTP*). The *Welcome* page explains what to expect.
3. **Optional: import key material.** App installation, the settings memory and
   function analysis need keys that do not ship with the program. While any are
   missing, the *Welcome* page shows an import panel — see [Key material](#key-material).

Everything is also available on the command line; `pmca-console --help` lists
the commands, for example `pmca-console info`, `pmca-console install --apk <file>`
or `pmca-console tweaks`.

## Supported devices

What works depends on the camera's generation, not on this program:

| | Camera info, shutter count, usage log | Apps | Firmware, updater shell | Settings memory, service shell |
|---|:-:|:-:|:-:|:-:|
| **Cameras with PlayMemories Camera Apps** (NEX, α, RX and other Cyber-shot models of roughly 2012–2017) | ✔ | ✔ | ✔ | ✔ |
| **Newer Sony cameras** (roughly 2018 onwards) | ✔ | ✖ | ✖ | many models |
| **Other Sony imaging devices** (camcorders, action cameras, compacts without app support) | ✔ | ✖ | model-dependent | model-dependent |

The exact list is in the app: the page *Camera compatibility* shows every
known model with its processor generation and which functions apply, and
*More devices* adds further models together with what the community has
reported. Where more is known about a model, such as a community finding,
its row opens notes with the details and links to the source. Before a
function changes anything, the program checks the
connected model against this list and warns when it is untested.

The shutter count does not even need the camera: it is read from any photo
the camera took. If you have used the program with a model, a
[camera report](https://github.com/masterflai/pmca-re-reloaded/issues/new?template=camera_report.yml)
helps everyone else.

## Downloads

| System | Desktop app | Command line |
|---|---|---|
| **Windows** (x64) | `…_x64-setup.exe` (installer) · `…_x64_en-US.msi` · `pmca-gui-portable-x86_64-windows.zip` (no installation) | `pmca-console-x86_64-windows.zip` |
| **macOS** (Apple silicon and Intel) | `…_universal.dmg` | `pmca-console-aarch64-macos.tar.gz` · `pmca-console-x86_64-macos.tar.gz` |
| **Linux** (x64) | `….AppImage` (portable) · `…_amd64.deb` | `pmca-console-x86_64-linux.tar.gz` |

**Windows** — The portable `.zip` runs from any folder, a USB stick included;
keep the `bodyfs` folder next to `pmca-gui.exe`. The window needs the WebView2
runtime, which Windows 11 has and Windows 10 may not. Settings and edited
translations are kept in your user profile.

**macOS** — The `.app` in the `.dmg` runs from any folder. Close applications
that might access the camera (Photos, cloud sync tools) before connecting it.
Tweaks, the service shell, the function analysis, the camera comparison,
firmware updates and the updater shell go through the camera's mass-storage
connection, which macOS hands to a program only when it runs with
administrator rights. The app asks for your password once per run and does
the rest itself; on the command line use `sudo`, for example
`sudo ./pmca-console serviceshell`. For these, set the camera's USB connection
to Mass Storage, or to Auto and choose "Mass Storage (MSC)" when the camera
asks: from MTP the camera cannot be switched to service mode on a Mac. Reading
the camera information also works over MTP, without the password. The
camera's card leaves Finder while this runs and comes back afterwards, so
eject it there first if files on it are open.

Version 1.14.0 has been tried on macOS 26.7.2: the tweaks work with the USB
connection set to Mass Storage, and with Auto when "Mass Storage (MSC)" is
chosen. Version 1.19.0-rc.1 has been tried on macOS 26.3.1 with an
ILCE-7RM5: the tweaks work with Auto and "Mass Storage (MSC)" chosen; with the
connection set permanently to Mass Storage that camera refused the switch to
service mode. Auto is the setting to use.

When something fails on a Mac, please add the line from
`~/Library/Application Support/PMCA-RE-RELOADED/macos-usb.txt` to your
report. Each attempt to reach service mode replaces it with one line naming
the way the program reached the camera and whether the camera answered. In
Finder, choose *Go → Go to Folder…* (Shift-Command-G) and paste the path, or
run `cat ~/Library/Application\ Support/PMCA-RE-RELOADED/macos-usb.txt` in
Terminal.

**Caution:** firmware updates and the updater shell have not yet been tried
on a Mac with a camera. An update that breaks off can leave the camera unable
to start. Until a successful update on a Mac has been reported, update the
firmware from Windows or with Sony's own updater.

**Linux** — Make the `.AppImage` executable and run it, or install the `.deb`.
[`scripts/linux-prepare.sh`](scripts/linux-prepare.sh) sets up the udev rule
for Sony's vendor id and stops the desktop from claiming the camera.

The Linux build of version 1.2.0 has been tried on a Sony α6000 (ILCE-6000,
firmware 3.21) with *USB Connection* set to *Auto*: reading the camera
information, reading and changing the settings memory and installing apps all
worked. On macOS, version 1.14.0 has been tried on macOS 26.7.2 (see above);
firmware updates there are still untested. Reports are welcome — see
[Feedback](#feedback).

### Updating

The installed Windows and macOS builds and the Linux AppImage can update
themselves. When the update notification is on, or when you click the version
number below the navigation, the program asks GitHub for the newest release; if
it is newer, a *Download and install* button appears. It downloads that
release, checks its signature against a key built into the program and — only
when you say so — installs it, either at once (restarting into the new version)
or when you next close the window. An update waits until any camera operation,
open session or running installation has finished.

The portable Windows archive and the Debian package do not update themselves;
they are replaced the way they were installed. A build older than this feature
has to be updated by hand once, and offers the button from then on.

The command-line program updates itself too, but only when asked: run
`pmca-console update`. It checks GitHub for a newer version and, once you
confirm, downloads the archive for your platform, verifies its signature
against a key built into the program, and replaces the running executable. Add
`--yes` to skip the prompt in a script. A copy installed by a package manager
(for example `cargo install`, Homebrew or the Debian package) is left to that
manager; only the downloadable archive builds replace themselves.

The update is described by a `latest.json` file on the latest release, and each
installer carries a detached [minisign](https://jedisct1.github.io/minisign/)
signature (`.sig`). The program runs an installer only when its signature
matches the public key built into it, so a tampered or intercepted download is
rejected before it runs.

### Signatures

The Windows downloads are to be signed through SignPath (see the
[code signing policy](#code-signing-policy)); the release notes say whether a
given release is. Until then, and on the other systems:

* **Windows** shows a SmartScreen warning for an unsigned release: *More info* → *Run anyway*.
* **macOS** refuses to open the app on first start, or reports it as
  *damaged*. It is not — the file carries a quarantine flag. Open
  *System Settings → Privacy & Security*, scroll to *Security* and click
  *Open Anyway* (macOS 15 and later no longer offer this through right-click →
  *Open*). Alternatively run
  `xattr -dr com.apple.quarantine "/Applications/PMCA-RE RELOADED.app"`.
* **Linux** starts the packages without complaint.

Every download has a `.sha256` file beside it, which confirms that the file
arrived intact. The updater's installers and the command-line archives
additionally carry a `.sig`, a minisign signature over the file that the in-app
updater and `pmca-console update` check against a key built into the program;
see [Updating](#updating).

Some virus scanners judge unsigned programs by heuristics and now and then
report a release as malware; CleanMyMac, for example, once named the macOS
download "Morcut" ([#5](https://github.com/masterflai/pmca-re-reloaded/issues/5)).
Every download is built from the public source by the
[release workflow](.github/workflows/release.yml) and published by
`github-actions[bot]`. If the release page shows that and the file's SHA-256
(`shasum -a 256 <file>` on macOS and Linux, `Get-FileHash <file>` on Windows)
matches its `.sha256` file, the report is a false positive. Please report it
to the scanner's vendor, and feel free to open an issue here.

## Key material

Most of the program works without any setup: camera info, shutter count,
usage log, firmware checks, file tools and network settings.

A few functions use camera protocols secured with keys that belong to Sony.
These keys do **not** ship with this program:

| Function | Needs |
| --- | --- |
| **Installing apps** | checksum key for app installation, key material to pack an app |
| **Settings memory, function analysis, service shell** | service-mode authentication keys |
| **Updater shell** | keys for firmware update images |

### Importing keys

1. Open the *Welcome* page. While keys are missing, it shows an import panel
   (or run `pmca-console keys import <URL>`).
2. Enter the URL of a source that contains the material.
3. The program reads it and stores every key it recognises. Functions unlock
   as soon as their keys are present.

### How the import works

The program contains only the SHA-256 digests of the keys. It reads the source
at the URL you enter, keeps only byte sequences whose digest matches, and
stores them in your user profile. Nothing from the source is executed, and
nothing is sent anywhere. A wrong or modified key can therefore never be
imported.

### Where to get them

This project does not name or link any source. Please don't ask for or post
sources in issues or discussions. **Observe the laws that apply where you
are, and work only with cameras and data that are your own.**

## Drivers on Windows

Most functions use the drivers Windows has already installed: mass storage
mode works through SCSI pass-through, MTP mode through the Windows Portable
Devices API. If a camera is refused in one of these modes, do not replace its
driver.

Only service mode — used by the settings memory, function analysis and the
service shell — needs raw USB access through **WinUSB**. The program handles
that itself:

* It builds a minimal driver package for the camera it found and signs it with
  a short-lived certificate created on the spot (valid one day, code signing
  only, private key never written to disk). The certificate sits in the
  machine's trust stores only for the few seconds Windows needs to accept the
  package, and is removed right after.
* Neither the app nor the console has to run as administrator. The first time a
  driver must change, a small helper asks for administrator rights once per
  session; it only assigns and removes drivers for Sony devices and ends with
  the program.
* When the session ends, the driver packages are removed and the camera returns
  to the drivers Windows chose. A clean-up at program start removes anything a
  crash may have left behind; `pmca-console driver unbind` does the same by hand.
* Drivers that Zadig installed for a Sony camera — the original Sony-PMCA-RE
  asked for that — stay in Windows and take the camera before this program's
  driver can, which makes service mode fail. The app finds them at start and
  offers to remove them; on the command line, `pmca-console driver zadig`
  lists them and `--remove` removes them.

Power-cycling the camera always returns it to normal mode.

## App and plugin sources

Apps and plugins from other developers come from **sources**: public GitHub
repositories in which their authors publish them. The program ships no source,
hosts nothing and checks nothing; the author of a source alone is responsible
for it. You add the sources you choose — in the app under *Settings → App and
plugin sources*, or with `pmca-console sources add owner/repository`.

* Two lists are offered there as suggestions you can switch on:
  [pmca-community-sources](https://github.com/masterflai/pmca-community-sources),
  kept by the author of this program, which points to the own releases of apps
  whose authors have archived their projects, and of apps whose authors asked
  to be listed, such as [JPEGCAM](https://jpeg.cam); and the app list of the
  original project, kept by ma1co. With no source added yet, the app list asks
  for both, in this order. The community list is always listed first.
* An app whose GitHub repository its developer has archived is marked as
  such; its details say that it is no longer actively worked on.
* *Search GitHub* (`pmca-console sources search`) lists repositories with the
  topic `pmca-source`, with their GitHub stars. The search only runs when you
  ask, and its results are no recommendation: look at a repository before you
  add it.
* The first time an app or plugin is downloaded from a source, the program
  remembers who signed it, and refuses a later version signed by someone else.

To publish your own apps or plugins, see
[Publish your own apps and plugins](#publish-your-own-apps-and-plugins).

## Publish your own apps and plugins

You do not need anyone's permission to offer camera apps or plugins to users
of PMCA-RE RELOADED, and nobody reviews or hosts them for you. Your work stays
in your own GitHub repository, under your name and your license:

1. **Build** your app (a signed `.apk` for the camera) or your plugin
   (`pmca-console plugins pack <folder> <file> --key <keyfile>`, with a key
   from `pmca-console plugins keygen`).
2. **Release** it on GitHub: attach the `.apk` or `.pmcaplugin` to a release
   of the repository it is developed in.
3. **Describe** it in a `pmca-source.yaml` at the root of a public repository
   — the same repository or one that lists several of your projects.
4. **Tag** that repository with the topic `pmca-source`, so the search in the
   app finds it, and tell your users its name (`owner/repository`).

Every new release reaches your users without any change to the source file.
Sign every version with the same key: the program remembers it at the first
download and refuses an update signed by someone else.

**The complete guide — file format, release types, signing and limits:
[Publishing apps and plugins](docs/app-sources.md).**

## Independent projects

The *Projects* page under *Applications* (`pmca-console projects`) lists
projects by others that are not installed through this program — tools,
scripts, guides — so you can follow them in one place. Search GitHub for
repositories with the topic `pmca-project`, pin the ones you are interested in,
and *Refresh* shows their details and newest release, marking a release that is
new since the last time. GitHub is only asked when you click.

The projects are independent: this program does not select, check, moderate
or curate them, and their authors alone are responsible for them. Nothing of
them is downloaded; the page shows their addresses to open in a browser. To
list your own project, add a `pmca-project.yaml` to its repository and give it
the topic: [Listing independent projects](docs/projects.md).

## Plugins

A plugin is a `.pmcaplugin` file — from your own disk, or from one of your
[sources](#app-and-plugin-sources). Install it in the app under
*Settings → Plugins*, or with `pmca-console plugins install <file>` or
`pmca-console plugins get <id>`. Nothing is downloaded automatically. A plugin can
bring a complete translation, compatibility notes, switches for camera settings
(limited to two exact values and, optionally, to named models), and tools or
diagnostics as WebAssembly modules that run in a sandbox without access to
files, the network or key material. Before installing, the program shows what
a plugin may do. A plugin cannot reword the program's own messages and cannot
change a camera's identity.

To write one, see [`crates/pmca-plugin-sdk`](crates/pmca-plugin-sdk/src/lib.rs)
and its [examples](crates/pmca-plugin-sdk/examples);
`pmca-console plugins pack <folder> <file>` builds and checks a plugin file;
with `--key` (a key made by `pmca-console plugins keygen`) it also signs it.
An installed signed plugin is only replaced by a file signed with the same key.

## Safety

What this program does was worked out by reverse engineering, and it goes
beyond what Sony intends for these cameras. It is built to be careful:

* **Reading comes first.** Camera information, shutter count, usage log and the
  file tools never write to the camera.
* **Every write is guarded.** Before the settings memory is changed, the
  original is saved to the library; after writing, the program reads the
  memory back and compares it. An interrupted change can be rolled back.
* **Writing is a decision.** Every action shows its risk: ● safe, ▲ changes
  something that can be taken back (asks once), ■ dangerous (a checklist to
  tick before it runs). The expert shells are hidden behind
  *Advanced mode*, and function analysis only writes when you ask for its
  write test.
* **Tested.** The protocol logic is covered by an extensive automated test
  suite, and the core functions have been verified on real cameras, including
  firmware flashing. Not every model and not every function
  has been tried on hardware, and firmware flashing in particular stays
  destructive: a failed write can leave a camera that does not start.

Some functions can leave a camera in a state that needs recovering, and
flashing firmware can in principle leave one that does not start. Using this
program may affect your warranty. Whether studying a device's interface to make
an independent program work with it is permitted depends on where you are; use
the program at your own risk.

## Sensitive data

A camera's settings memory holds more than settings: the serial number, the
owner's name, and whatever network and account data the camera keeps, such as
WiFi names and passwords, FTP access or IPTC contact details.

* **Dumps, comparisons and CSV exports replace these values** by zeros of the
  same length and mark them, unless you tick *Include values that may be
  sensitive* for that export (`--include-sensitive` on the command line).
* **On screen they are hidden behind stars** until you switch on *Show values
  that may be sensitive*; that choice lasts until the program is closed.
* **The recognition cannot be exact.** Without the firmware's name for every
  field there is no knowing for certain whether and where such a value is
  stored. The program therefore replaces, as a precaution, the serial number
  and owner fields by their known positions, everything an installed name
  table calls network, account or owner data, and every value that reads as
  text, which means some harmless texts are replaced too.
* **Some files always hold everything:** the backup file (`Backup.bin`) and the
  image kept beside a dump, the reset copies the program keeps and the safety
  copies in the library, saved WiFi
  and streaming settings, the usage log (it records memory card serial
  numbers) and raw dumps from the service shell. Do not pass these on.

`pmca-console privacy` prints the full list.

## Feedback

Found a bug, or used the program with a camera model? Please open an
[issue](https://github.com/masterflai/pmca-re-reloaded/issues/new/choose) —
there is a form for camera reports. Questions and ideas about the program belong
in [Discussions](https://github.com/masterflai/pmca-re-reloaded/discussions),
where they stay searchable and easy to find an answer to.
Do not post serial numbers or key material.
Security problems: please report them
[privately](https://github.com/masterflai/pmca-re-reloaded/security/advisories/new).

To get in touch with other users and swap experiences, there is a community
thread on Reddit: [r/SonyAlpha](https://www.reddit.com/r/SonyAlpha/comments/1xlyq99/).

Translations and code are welcome — [CONTRIBUTING.md](CONTRIBUTING.md) explains
how, including how to improve a language from within the app.

## Building from source

With the [Rust toolchain](https://rustup.rs/) installed:

```bash
cargo build --release -p pmca-cli          # the command line
./target/release/pmca-console --help
```

The desktop app additionally needs Node 22:

```bash
cd crates/pmca-gui
npm ci
npm run tauri build
```

On Linux, install `libudev-dev` for the command line and, for the app,
`libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf` (Debian and
Ubuntu names; WebKitGTK **4.1** is required, so Ubuntu 22.04 / Debian 12 or
newer). The authoritative lists are in [.github/workflows/ci.yml](.github/workflows/ci.yml).
[ARCHITECTURE.md](ARCHITECTURE.md) explains how the crates fit together.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/),
certificate by [SignPath Foundation](https://signpath.org/).

Only files built by this repository's
[release workflow](.github/workflows/release.yml) from its own source code are
signed, and every signing request is approved by hand.

* Committers and reviewers: [masterflai](https://github.com/masterflai)
* Approvers: [masterflai](https://github.com/masterflai)

Privacy: this program will not transfer any information to other networked
systems unless specifically requested by the user or the person installing or
operating it. The features that reach the network do so only when used: the
GPS assist data (from Sony), the sources you have added (read from GitHub, with
their stars and, when you ask, a search there; apps and plugins come from the
addresses those sources name) and the key
import (from the address you enter). If you switch on the update notification
in the settings, the app also asks GitHub for the newest release at every
start; it is off by default. When you then choose to download and install an
update, its installer is fetched from GitHub as well. There is no telemetry.

## Acknowledgements and license

PMCA-RE RELOADED builds on the research of
[Sony-PMCA-RE](https://github.com/ma1co/Sony-PMCA-RE) by ma1co, which first
worked out camera detection, the external command protocol, the updater
procedure and service mode, and of [fwtool.py](https://github.com/ma1co/fwtool.py),
whose work on Sony's firmware format underlies the generation of update images.
Sony-PMCA-RE targets Python 2 and depends in parts
on services Sony has since shut down. This project continues the idea as a new
implementation — with a desktop app, its own driver handling, key import
instead of shipped keys, locally generated update images, a guarded write path,
function analysis, plugins and 27 languages — so that these cameras stay usable.

Thanks to ma1co and the contributors to
[OpenMemories: Tweak](https://github.com/ma1co/OpenMemories-Tweak),
[OpenMemories: Platform](https://github.com/ma1co/OpenMemories-Platform), the
[app list](https://github.com/ma1co/OpenMemories-AppList) and the
[device documentation](https://openmemories.readthedocs.io/devices.html); to the
people at [nex-hack](https://web.archive.org/web/20201027234246/http://www.personal-view.com/faqs/sony-hack/hack-development)
(archived).

Thanks to [christianbur](https://github.com/christianbur) and
[chris-ko99](https://github.com/chris-ko99) for testing the macOS build on real
cameras, through many rounds of diagnostic runs, until it worked on
macOS 26.7.2.

The code was written with the help of AI (GitHub Copilot) and reviewed and
tested by the author. If you recognise code here that you hold rights to,
please open an issue and it will be attributed or replaced.

Published under the MIT license; the original copyright notice is kept, as that
license requires — see [LICENSE.txt](LICENSE.txt), also shown by
`pmca-console license` and on the app's *License* page. The notices of the Rust
libraries compiled into the binaries are collected in
[THIRD-PARTY.md](THIRD-PARTY.md).
