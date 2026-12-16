# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Console: `pmca-console reference <file>` checks known findings — a shared
  analysis report or a list of property ids and values — against the connected
  camera, as the window's *Check a known finding* does; `--write N --value V`
  runs its write test, with the confirmation word, the menu question and the
  original value written back, and `--restore` finishes an interrupted one.
- Console: `pmca-console sources yaml [owner/repository]` builds a
  `pmca-source.yaml` entry, filling what is not given from the repository on
  GitHub, as the window's publish form does.

- Console: `pmca-console fonts` checks, read-only, whether the camera has the
  two Chinese menu fonts many Japanese-region cameras lack (they restart when
  the language list scrolls to Chinese); `fonts --restore <folder> --confirm`
  writes missing ones from the camera's official firmware update, only Sony's
  files for the camera's model by size and checksum, never over a file that is
  there, each read back. It knows the files of the 46 models (55 firmware
  versions) whose updates keep these fonts in the writable part of the camera.
  It goes through the camera's "Jiritsu" file commands, which still answer on
  the ILCE-7CM2 and ILCE-7CR where the usual service-mode file access does not.

- Tweaks: *File format RAW+JPEG* saves a compressed ARW next to every JPEG on
  the DSC-HX400V, whose menu offers JPEG only (found by Major, issue #37). The
  DSC-HX60, WX220, WX350, HX20, QX10 and QX100 hold the same setting; there it
  is offered behind a precaution the user has to accept, as it has not been
  tried on them. RAW alone is not offered: it makes the camera report a full
  card. Choosing a quality in the camera menu turns RAW off again.

- Tweaks: the window checks and restores the Chinese menu fonts next to the
  language switch of a Japanese camera; once both are confirmed, the
  precaution disappears.

### Changed

- Settings: the program keeps its own catalogue of settings and where each is
  stored (`crates/pmca-platform/data`). A setting can have different places
  on different models and firmware versions, and every place cites what it
  rests on: a hardware test, the function analysis, a settings file or a
  public report. Labels for every setting in all 27 languages. CONTRIBUTING
  explains how to report one.
- Tweaks and every read of a named setting now take its place from the
  catalogue, for the connected model and, where the program can read it, its
  firmware version. A tweak whose place was seen only on a related model or on
  other firmware versions asks before writing, as the RAW+JPEG tweak already
  did; the precaution text no longer names a particular camera.
- Memory view and comparison show settings under their translated names; the
  detail of a property says which setting the catalogue places there, whether
  that is settled for this camera, and what it rests on.
- Sensitive values: serial number, photographer and copyright holder are
  recognised from the catalogue rather than from a fixed list.
- Settings catalogue: 674 menu settings of 16 newer models (BIONZ XR and
  related, 23 firmware versions) with their place per model and firmware
  version, determined by analysis and labelled with the camera's English menu
  wording. The memory view, the comparison and dumps name them per camera; a
  setting that moved between firmware versions follows the version.
- Name tables: which array holds a setting's memory sets, and which property
  the camera changes whenever it is read over USB, are now stated in the table
  itself (rows `=pair` and `=flag`) rather than inferred from the shape of
  the names. A table without these rows works as before, only without the two
  hints. The evidence of a name now reads "Name table, certain" or "Name
  table, less certain".

### Fixed

- Tweaks: on such cameras, the language switch now confirms the Chinese fonts
  are present and then offers Chinese without the precaution; the check never
  got an answer there before.
- Tweaks: Japanese cameras that keep the Chinese fonts in their read-only
  system image (ILCE-6000, ILCE-7M2, DSC-RX100M3 and 40 more) get Chinese
  without the precaution; there the fonts cannot go missing. Where the camera
  answers only the older file access, the check now also requires Sony's
  files, not just any file of that name.
- Service mode: a camera still waiting on its display for the USB mode to be
  chosen is now waited for, with a request to choose "Mass Storage (MSC)",
  instead of ending the run at once. A change that reads the camera before it
  writes, such as tweaks, opens two sessions, and the camera asks again in
  between.
- Tweaks: the recording limit switch is offered on the DSC-RX1RM2 as well, and
  the menu-language tweak sets the DSC-RX1R and DSC-RX1RM2 (region CE3) back
  to their factory languages. Both were read from the cameras.
- Console: when the camera is not found while the program runs with
  administrator rights, the error now says so and explains what to check,
  instead of blaming missing administrator rights. This happens most often
  while the camera still waits on its display for the USB mode to be chosen.
- Backups: writing a backup back now also restores the values the camera marks
  read-only, such as the PAL/NTSC selector or region settings. The camera
  ignored them before, and the restore ended with "The camera did not store
  the new settings as sent". They are now written in two steps, as a tweak
  does.
- Updater shell: the label "Payload file (optional)" no longer touches the
  buttons below it.
- Tweaks: the recording limit switch is offered only on bodies whose factory
  limit is 29m50s. Newer bodies have no limit from the factory, and switching
  the tweak off there would have introduced one. The 4K limit switch is offered
  only on the DSC-RX100M4, and both switches now require the factory or the
  unlocked value before they write.
- Tweaks: the recording limit, 4K limit, USB app installer and application
  menu switches are offered only on models known to hold the setting at that
  place. Menu languages and the PAL/NTSC switches stay available on every
  model where the camera reports a matching value.
- Tweaks: switching the menu languages back restores the factory table of the
  camera's own model and region. The same region key stands for different
  tables on different bodies, so the single table per region used so far could
  restore the wrong set. Where the table of a model is not known, the languages
  can still be unlocked, and Undo restores the table from before the change.
- Tweaks: the note on the application menu switch says it was checked on the
  NEX-6, NEX-5R and NEX-5T only; other models hold the setting, but its effect
  there has not been checked.

### Security

- Backup restore now stops before writing to the camera if its current image
  could not be saved as a safety copy.
- Library attachments stay within the selected library, never replace an
  existing picture, and enforce the size limit while reading.
- The local app-install server limits HTTP request sizes and concurrent
  connections, times out idle socket I/O, and closes active connections
  when it stops.

## [1.19.0] - 2026-12-07

Everything from the pre-releases 1.19.0-rc.1 to rc.4 in one place. The
library gains LUTs and camera settings (CAMSET) on memory cards, reads
settings straight from the camera and opens files just saved, ready for a
note; app backups run in service mode; the compatibility list can carry
notes per model. App installation works again on cameras whose clock is
set (#30), and the macOS administrator helper hands files back safely.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Compatibility: a model can carry notes beyond the list's columns, such as
  a community finding. The row shows "▸ Notes: 1"; a click opens the notes
  beneath it, with what they describe, its risk, who reported it with which
  tool and firmware, and links to copy. The search finds words in the notes,
  "Only models with notes" narrows the list to them, and "Find my camera"
  opens the notes of the connected model. The first note is on the HDR-TG5V:
  switching a Japanese unit to English menus (#29).
- The HDR-TG5V camcorder in *More devices*: its service shell was reached
  with the original tool (#29, reported by @jzjeanes).

- "Open in the library" after a file went there: a backup, app backups,
  settings files read from the camera, LUTs and settings files copied off a
  card, the usage log and a camera memory image. It opens the library on the
  file with its details and the cursor in the note field, to say at once why
  it was made; several files are ticked together. Inside the library, a
  settings file read from the camera and a camera-ready LUT are selected the
  same way, and the camera status' note of an automatic settings read leads
  to the file. For app backups the button appears beside "Back up selected"
  and "Back up all" once they have saved; the "Show in library" button next
  to "Read the camera's apps", which showed before anything was saved, is
  gone.
- Library: "Save note" is active only while the note has unsaved changes,
  says "✓ Note saved" beside itself, and Ctrl+Enter saves too.

- Camera settings (CAMSET) straight from the camera, without a card: with
  the camera's USB connection mode on "PC Remote", "Read from the camera" in
  the library's CAMSET tab (console: `camsets read-camera`) has the camera
  prepare the file Save/Load Settings writes to a card and keeps it in the
  library, marked as read from the camera; a file the library already holds
  is not kept twice. "Read automatically whenever the camera connects" (off
  by default) does it on every connection and names the new file in the
  camera status. Measured on an ILCE-7CR: the same file as on a card, read in
  half a second. In MTP mode the camera does not offer it; the message says
  which mode to choose. Sony's remote-control PTP codes as public dissectors
  list them; thanks to christianbur for the pointer.

- Community apps and Back up apps: "Read the camera's apps" lists every app on
  the camera in a
  table — name, version, source, whether the library holds a copy — with the
  description, author, package and library copy behind "Details". Back up the
  selected apps or all of them from there, or install a library copy again.
  The camera's system apps are hidden unless asked for.
- App backup reads the apps in service mode: no restart into updater mode,
  nothing reset (hardware tests on the ILCE-6000 and the DSC-RX1RM2: the copy
  is byte-identical to the published APK). "Read the camera's apps" takes the
  list from Android's own package list in service mode too, and reads each
  app's version name from its package file, so the versions compare with the
  sources and the library and a backup can follow straight away, without
  app-install mode. Should service mode not work, the page offers asking the
  camera in app-install mode instead. Apps the camera's service mode does not
  hand over are offered to updater mode, which stays available, folded away,
  on the "Back up apps" page for copying every app without a list. "Show in
  the library" opens the library on the backed-up apps. Console:
  `apps installed` lists the camera's apps, `apps backup` copies every
  installed app (or `--package <name>`) in service mode, `--updater` forces
  updater mode.
- Before updater mode (app backup, updater shell) the camera's settings can be
  saved into the library and written back with one click once the camera has
  been switched off and on; the box is ticked by default. The console has
  `apps backup --keep-settings`, and `--package` to back up single apps.
- Applications has a page "APK ↔ SPK" for the two converters; File tools keeps
  them too. The result goes into the library unless you choose a file.
- App from file lists the APKs in the library to pick from.
- LUTs: the library has a group "LUTs" for `.cube` files, recognised by their
  content and shown with title, table (3D 33³ and so on), input profile and
  whether a Sony camera imports them (grid 17 or 33, file name). The LUTs
  section of the new "Memory card" page lists the LUTs on a memory card or
  in a folder — the import folder (`PRIVATE/SONY/PRO/LUT` on SD,
  `SONY/PRO/LUT` on CFexpress Type A) and the LUTs a camera embeds next to
  recordings — and saves the chosen ones to the library or a folder, deletes
  them from the card, or writes LUTs from the library or from files into the
  import folder, read back to check. Names with non-ASCII characters, which
  an ILCE-7CR does not list, are changed on the card (`My Look Ä.cube` →
  `My Look Ae.cube`); a 65- or 64-point grid, which the camera refuses, is
  interpolated to 33 points on the way (the list says so beforehand, and the
  33-point form is kept in the library unless unticked), and a file without
  a complete 3D table is not written. The camera reads only the first 64 `.cube` files of
  the import folder in the card's own order; the page marks those past the
  64th and says how many there are. If the card's folders do not tell its
  type, the page asks. Console: `luts list|backup|write|delete`.
- LUT tools: "Prepare for the camera" makes a copy a Sony body imports — a
  65- or 64-point grid interpolated to 33 points, non-ASCII names spelt out —
  next to the original in the library (also for several ticked LUTs). The
  detail shows a preview: a test picture made up here (hue sweep, grey wedge,
  colour chart), encoded as S-Log3, S-Log2, HLG or sRGB, before and after the
  LUT. Photos can be attached to a LUT and are shown in its detail; the user
  slot (User 1–16) a LUT sits in the camera can be noted. On the memory card
  page a filter narrows the lists to one profile and a search finds library
  LUTs by name, title or tag, LUTs with the same content
  are marked, and "Move ticked to the front" rebuilds the import folder so the
  chosen LUTs are among the 64 the camera lists. Console: `luts prepare`,
  `luts order`.
- Settings files: the library's detail shows what a file holds, record by
  record, for the current settings and each memory set, with the firmware's
  name where an installed name table (a plugin) knows the model and firmware,
  and compares it with another settings file ("Only differences"). Console:
  `camsets show <file> [--against <file>] [--differences]`.
- Library area: the tabs are now "Library" (the files kept on this computer)
  and "Memory card" (what goes to and from the camera through its card). The
  card or folder is chosen once at the top; a switch picks LUTs, camera
  settings or a firmware file. The firmware section writes an update from the
  library as `BODYDATA.DAT`, also into a folder chosen there. A card that comes or goes while the
  page is open shows up within a few seconds; the card's list can be used as
  soon as it is read, while the library's files for writing are still being
  read (with a note saying so). In the library's detail, LUTs and settings
  files have "Copy to memory card", which opens this page with the file chosen;
  the bar for ticked files has it too, for LUTs or settings files.
- Camera settings (CAMSET): the "Memory card" page lists the files a camera
  saves with Save/Load Settings (`PRIVATE/SONY/SETTING/<model>/CAMSET`,
  measured on an ILCE-7CR) with model, firmware, video system and save time;
  saves them to the library under a name with model and date, deletes them,
  and writes files from the library or from disk as `CAMSET01.DAT` to
  `CAMSET10.DAT` (hardware test on an ILCE-7CR: written, listed and loaded by
  the camera). Several files can be written at once: each gets the next free
  number, a table shows the plan and lets you choose other numbers; files
  without a free number are not written unless a taken number is chosen for
  them, which replaces that file after asking. A file whose very content the
  card already holds under another number is not written again (it would
  take one of the ten places twice); choosing a number writes the copy
  anyway. Files go only into a model
  folder the card already has, as the folder names of other models are not
  known; it warns when the file is from another model than the connected
  camera, which Sony says does not load it. Console:
  `camsets list|backup|write|delete`; `write` takes several files and stops
  before writing anything when the free numbers do not suffice.

- Camera compatibility: "Find my camera" reads the connected camera (or uses
  the one read earlier in this session) and shows only its entry, marked,
  with a link to Camera info; a model without an entry says so and asks for
  a report. A camera read earlier is marked as soon as the page opens, and
  "Show all" brings the full list back.

### Changed

- Dependencies updated within their compatible versions: `wasmi` 2.0.5,
  `wat` 1.264 and `vite` 8.4.1.

- macOS: a camera in mass-storage mode is now reached only the way libusb
  does it (IOUSBLib capture), in every one of the three attempts. The
  IOUSBHost capture and `nusb` on the freed interface are gone: in the app
  they never reached a camera, while IOUSBLib did at the first try (ILCE-7RM5,
  macOS 26.3.1, with 1.14.1, 1.18.2 and 1.19.0-rc.1). `macos-usb.txt` still
  names the attempt that worked.
- App backups go into the library's app folder, marked as read from the
  camera; backups made earlier in `app-backups` move there once. A folder you
  chose yourself stays as it is.
- A dangerous step no longer asks you to type the model name, in the window or
  in the console: the window asks you to tick its boxes, the console asks
  `[y/N]` (still not skipped by `--yes`).
- Folding sections (search hits, sources that failed, the camera's apps) have a
  clearer bar with a count and "Collapse/Expand"; search hits start with their
  details closed.
- Community apps: the page's actions (load, read the camera's apps, show in
  the library, search, install, stop, retry) sit in one bar above the list
  that stays in view while the page scrolls. Search hits fold away, and close
  by themselves once a source has been added. Sources that could not be read
  are gathered in a folded warning section, each with a button to remove it.
- Community apps: the camera's apps can be read without loading the list
  first; "Check camera" is gone, its install task is offered only when
  service mode does not work. Apps the library holds a copy of are marked in
  the list.
- Windows: the `windows` crate (WinUSB driver binding, the administrator
  helper's named pipe, drive access) moved from 0.62 to 0.101.

- The "Values that may be sensitive" box reads more easily: space under its
  heading, the heading in the box's warning colour, the files that always hold
  everything named in bold like the kinds of value above them, and the
  introduction in a clearer order (what is replaced, how it is shown and
  exported, then why it cannot be exact).

### Security

- macOS: the administrator helper no longer gives a user files that were not
  made for them. Handing files back after a run under `sudo` now changes the
  owner only of what root itself created, only beneath your home folder or in
  a folder you own, never a file with a second hard link, and never through a
  link someone else could have placed. Before, another program running under
  your account could have used this, while you entered your password, to take
  over a system file such as `/etc/sudoers`.
- macOS: the service and updater shells hand back only files a command
  actually created, no longer every path named on its command line.
- macOS: the administrator helper only talks to the window that started it.
  It checks which process listens on the window's socket, and the window only
  accepts root at the other end, so another program cannot take the
  connection over while the password dialog is open.
- The window can no longer choose where the converters, the camera image
  export and the comparison export write: only a place picked in a dialog of
  the same session is accepted.
- Plugin signatures refuse file names with control characters, so one set of
  signed files cannot be presented as another.
- `serde_json` 1.0.157, which closes RUSTSEC-2026-0649 (a raw value taken
  from a map skipped JSON validation) and RUSTSEC-2026-0650 (deeply nested
  input could overflow the stack).

### Fixed

- Installing apps failed with `201: Error completed (SSL error)` once the
  camera's clock had been set, for example after using Wi-Fi (#30, reported
  and analysed by @akaBilih on an RX100M5). The camera checks the server's
  certificate and stops at the first problem it finds; the certificate named
  a root that is valid by date, so with a correct clock the camera went on to
  the signature and refused it. It now names an expired root the camera
  carries, so the first problem is always a date, which the camera lets pass.
  Measured on an ILCE-6000 with the clock unset and after Wi-Fi. Should a
  camera still refuse, the install is tried once more with the former
  certificate.

- Library: deleting more than the recycle bin holds (32 GB of firmware
  against a 26 GB bin, measured) brought up Windows' "An unknown error
  occurred" for every file. The window now checks the selection against the
  bin's size first and, if it does not fit, asks whether to delete for good;
  the console stops with that explanation unless `--permanently` is given.
- Library: an action on files showed nothing until it was done, which in a
  large library (330 files, 36 GB) took seconds. The page now dims and says
  what runs at once ("Deleting files…"), a deletion counts "x of y", deleted
  rows leave the list at once, and an action no longer reads the whole
  library again when nothing in it has changed since the last listing.
- Library: listing no longer opens every file. What a file says about itself
  is kept in the program's data folder (not in the library's index, which
  travels with the folder) for its size and time, so only new or changed
  files are read. Measured with 237 files: 200 ms instead of 1 s, and
  instead of 14 s for the first listing after a start.
- Labels such as "saved" in the app list: the "g" touched the frame; they
  have more room below now.
- macOS and Linux: when the camera does not come back in service mode, the
  message no longer points to WinUSB and Windows' Device Manager.
- macOS: when the administrator helper cannot connect to the window, it now
  says why, and the window shows that reason instead of an empty
  "Administrator rights could not be obtained ()". CI starts the real helper as
  root on macOS and checks the whole exchange, tweaks request included.
- Console: the service shell answered no command once it had asked
  "Continue? [y/N]" — the question's reader kept the next typed line. The
  shell and its `term` console now read through the same reader.
- Memory cards: the small PlayMemories Home drive ("PMHOME") some cameras
  show next to their card is no longer offered as card slot 2.
- Library: while a large library is read for the first time, the list says
  "Reading the library…" with a progress bar instead of looking empty; "Refresh
  list" shows the same in the status line.

- macOS: a backup, a camera image and the safety copies taken before a write
  belong to you as soon as the step is done, not only when the program
  closes. Until then they belonged to the administrator account, so the
  library could not protect a new backup and you could not delete or replace
  such files.

## [1.18.2] - 2026-12-03

### Fixed

- "From the library…" marks the file already chosen instead of offering it
  again, says when the library holds no other file of that kind, and offers
  "Browse…" for a file elsewhere right in the dialog.

## [1.18.1] - 2026-12-03

### Changed

- Library: the details can sit beside the file list or below it. Three icons
  next to the search field choose automatic (below for up to 20 files,
  beside for more), beside or below; a choice other than automatic is
  remembered. Beside the list, the details can be made wider or narrower by
  dragging the line between them (double-click resets it), always leaving
  the list room for its controls.

### Fixed

- Library: the search field's placeholder follows a language change at once,
  and the note under a backup's camera code wraps instead of pushing the
  details apart.

## [1.18.0] - 2026-12-02

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- A library: one folder for firmware and updaters, settings files (CAMSET),
  backups, apps, memory images, logs and key files. Every file is recognised
  by its own bytes (only the first 64 KiB of a large file are read), and a
  listing never contains a serial number; of a key file only its name, size
  and checksum are shown, and it cannot be exported.
  Console: `pmca-console files list|info|path|kinds|import|export|delete|rename|duplicates|verify|accept|note|tag|category|cards|to-card|protect|auto-protect|cleanup|location`
  with `--json` (schema 2) and exit codes 1 (not found) and 2 (ambiguous).
  Commands that read a file take `library:<id|name>` instead of a path, and
  `backup --save library:` and `usage-log --out library:` save into it.
  Window: the Library area is always there; it lists,
  filters, imports (also by dropping a file), exports and deletes, and file
  pickers offer "From the library…". A whole folder can be imported with its
  sub-folders (`files import <folder>`, "Import folder…" or by dropping it);
  files the library already holds are skipped. Deleting moves files to the
  recycle bin. Several files can be selected to export or delete them at once,
  a file can be renamed, "Find duplicates" selects every copy but the oldest,
  and a backup, firmware or app opens straight in the page that uses it.
  An index in the library folder (`.pmca-index.json`) remembers each file's
  SHA-256, so a file changed since it came in is marked, and "Check all
  files" reads every byte again. Backups, settings files, firmware headers
  and apps are also checked against their format's own checksums. 111
  official Sony firmware and updater files are recognised by their hash,
  with model and version. Files can carry a note and tags, firmware and
  backups are write-protected as they come in (switchable), a `.sha256` file
  can be exported with a file and one next to an imported file is checked.
  The list sorts by any column, groups by model, filters by tag or by
  changed files, follows changes made outside the program by itself, shows
  a file in its folder, compares two selected backups directly, suggests
  older backups to clean up, and says why a file was not recognised.
  Documents (Markdown, text, PDF and office files) are their own kind with a
  type: general, operating manual, service manual, changelog or a word of your
  own, suggested from the name and set with one click (`files category`). A
  changelog belongs to the model in its first heading, and the firmware of
  that model shows it. The newest official firmware per model and
  intermediate versions are marked, identical content under two names is
  flagged at once, files for the connected camera are highlighted and can be
  filtered, firmware and backups that came in unprotected can be protected in
  one step, list and detail sit side by side, times are shown in local time,
  each tab shows its total size, and the list works with the keyboard.
- Official Sony firmware is now known for Windows, macOS and memory card
  (203 files), with its release date, a short list of what the update
  changes (written for this project, in every language the window speaks)
  and a link to Sony's download page. The firmware tab filters by platform,
  and an updater for another operating system says so.
- "Copy to memory card" writes a camera update as `BODYDATA.DAT` to the card
  in the connected camera (slot 1), switching the camera to mass storage
  first if needed, or to a folder of your choice; the copy is read back and
  checked. Console: `files cards` and `files to-card <id> [--target <folder>]`.
- Camera actions are greyed out while no camera is connected, and say why.
- Choosing another library folder asks what becomes of the files in the
  current one: move or copy them, with their notes, tags and checksums, or
  leave them where they are. Console: `files location --set <folder>
  --files move|copy|leave`. "From the library…" is also offered in the file
  tools, the service and updater shells, plugin tools and when reopening a
  memory image.
- What PMCA reads from the camera goes into the library: the window's
  "Save backup" and "Save usage log", and the safety copy taken before a
  whole-image write or a restore (`Before-change_<model>_<time>.bin`).
  Safety copies earlier versions kept in the data folder, named with the
  serial number, move into the library once. Such files carry the badge
  "Original from camera" for as long as their bytes are unchanged.
  `backup --save` without a file saves into the library.
- Backups show their model and a short code for the camera body, the same
  for every backup of that body. It is an HMAC of model and serial number
  with a random key that stays on this computer; the serial number is
  neither shown nor stored, and cannot be recovered from the code.

### Changed

- Restoring a backup from another camera or another region of the same
  model is no longer refused outright: a warning says what comes with it
  (the other camera's settings and identity data; the other region and the
  values that depend on it, on some models wireless settings), and only
  after it is confirmed (console: `--other-camera`) is the image written.
  An image of another camera gets the connected camera's own serial number
  first. A backup of another model is still never written.
- The language lists (header and translation editor) are sorted by each

  language's own name, the same way whatever language is shown; English is
  listed as "English" and Indonesian as "Bahasa Indonesia".
- The window is organised by what you want to do with the camera: the rail
  lists the areas Overview, Applications, Camera settings, Back up and check,
  Workshop, Help and Settings, and each area shows its pages as tabs. Pages
  that collected several topics are split (access points and live streaming,
  app from file and app backup, service and updater shell, general settings
  and translation, the help texts of the welcome page); every page is still
  there. A camera card at the top of the rail shows the connection and opens
  the camera info; returning to an area opens the tab last used there.
- Every action now carries one of three risk levels, in the window and in
  the console alike: ● safe (only reads, or stays on this computer),
  ▲ changes (asks once; can be taken back) and ■ dangerous (can leave the
  camera unusable or overwrite data for good). The level comes from one
  shared table and replaces the old read/write badges. Dangerous steps
  (firmware flash, setting the reported version, restoring a backup,
  whole-image tweaks, the service and updater shells, the app backup and
  installing despite a non-bitmap icon) need a checklist and the model name
  typed before their button becomes active.
- Console: commands that change the camera ask `[y/N]` first; `--yes` (or a
  command's own `--confirm`) answers for scripts. Dangerous commands ask for
  the model name and cannot be skipped. `update --yes` is now the global
  `--yes`.

## [1.17.0] - 2026-12-01

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- A `palNtscSelectorXR` tweak unlocks the PAL/NTSC selector on BIONZ XR
  bodies, independent of the older selector already supported. Found by
  SHop4R (ma1co/Sony-PMCA-RE#756), carried in LAK132's fork.
- Installing an app now inspects the APK's launcher icon before opening the
  camera. A non-bitmap icon (which has crashed the launcher on some bodies)
  stops the install with a clear explanation and an explicit override; an
  icon that could not be resolved is only a notice, and installs continue.
- The batch install list retries a per-row icon warning without stopping
  the rest of the list, re-downloading the app and asking to continue only
  for that row.

### Fixed

- A camera whose firmware already carries both Chinese menu fonts (common
  outside Japan) no longer shows the "may reboot" caution before unlocking
  every language; a note explains why, instead of the warning silently
  disappearing.

## [1.16.0] - 2026-11-25

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- An Extensions page, split out of Settings, gathers sources, installed
  plugins, available plugins and publishing in one place; Settings keeps the
  translation editor, the update check, advanced mode and write tests.
- Pasting a GitHub link into the publish-a-source form fills in the
  repository's name, homepage and star count, and suggests a plugin id from
  the repository name once "plugin" is chosen.
- The translation editor can copy a GitHub issue link pre-filled with your
  own changes, and a new card builds a pmca-source.yaml entry to copy or
  save for publishing your own app or plugin source.
- Plugin rows fold their author, description, signer and permissions behind
  the same disclosure already used for sources and search results.

### Changed

- The Extensions page's sources card now explains that it only manages
  which repositories you trust, not the apps or plugins themselves, and
  points to where those live.

### Fixed

- Dark-mode dropdown lists, such as the language picker, now stay dark once
  opened; the earlier colour-scheme fix did not reach the option list itself.
- The in-app theme choice now also applies to native dialogs (the privacy
  confirmation, update prompts), which previously always followed the
  system theme regardless of what was chosen in the app.
- The translation editor's suggestion-link button stays hidden, instead of
  merely disabled, until there is a change to suggest.
- Searching GitHub for projects no longer lists ones already pinned, and
  says so when every match is already pinned.
- Linux: the AppImage is renamed back to match the new version after an
  in-app self-update, instead of keeping the previous version's filename.

## [1.15.1] - 2026-11-24

### Fixed

- A dropdown's open list, such as the Apps page's source filter, showed
  unreadable text in dark mode; the window now tells the browser which
  colour scheme is active so its native controls match.

## [1.15.0] - 2026-11-24

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- The shutter count shows when the photo was evaluated and the camera's
  serial number, taken from the photo or, for the same model, from the
  camera read above. The result can be saved as a one-page report in PDF,
  JPEG or PNG, on A4 or, in US English, on US Letter, naming the version of
  PMCA-RE RELOADED that made it. The serial number is left off the report
  unless it is asked for. When the photo carries no count (not a Sony photo,
  an unresearched model or a file without one), the report says so in place
  of a bare dash.

### Changed

- The GUI window reopens at the size and position it had when it was last
  closed.
- The camera compatibility page shows every model at once and can be
  searched by model or sales name (ILCE-6000, α6000, a6000, RX100 III); the
  list gives the sales name below the model where it differs. The pointer to
  the original project's device list is gone; the project is credited on the
  About page.

### Security

- `cookie` updated to 0.18.3 in the GUI (RUSTSEC-2026-0594).

## [1.14.1] - 2026-11-22

A maintenance release with updated dependencies and a few fixes. Mac users:
when something fails, please add the line from `macos-usb.txt` (see below)
to your report.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- macOS: each attempt to reach service mode writes one line to
  `~/Library/Application Support/PMCA-RE-RELOADED/macos-usb.txt`, naming the
  way the program reached the camera and whether the camera answered. It
  replaces the previous line and holds no camera identifiers; include it when
  reporting a macOS problem.

### Changed

- Dependencies updated within their compatible versions, among them Tauri
  2.12.7 (wry 0.57.3, tao 0.37.3), `nusb` 0.2.9, `zip` 9.8.1, `reqwest`
  0.13.5 and `rustls-webpki` 0.103.17; on the web side `@tauri-apps/api`,
  `@tauri-apps/cli` and `vite`.

### Fixed

- macOS: a camera connected over MTP is not switched to service mode there;
  instead of a failed attempt, the program now says to set the camera's USB
  connection to mass storage, or to choose "Mass Storage (MSC)" when the
  camera asks in "Auto". The USB advice no longer tells Mac users to choose
  MTP.
- Welcome page: the description of the Analysis entry starts in the same
  column as the others.
- Memory view and camera comparison: counts read correctly when there is only
  one, as in "Values: 1" instead of "1 values".

### Removed

- The macOS diagnostic programs `pmca-macos-probe` and `pmca-libusb-probe`
  and the workflows that built them; the macOS build works without them now.

### Security

- The desktop app uses `url` 2.5.9, which fixes a stack overflow on nested
  `blob:` URLs (RUSTSEC-2026-0592).

## [1.14.0] - 2026-11-21

The macOS build of this release was tested on real cameras under
macOS 26.7.2 by [christianbur](https://github.com/christianbur) and
[chris-ko99](https://github.com/chris-ko99). Thank you both for the many
diagnostic runs that led there.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Values that may be sensitive are recognised in one place and replaced by
  default wherever a camera's settings leave the program: serial number,
  photographer and copyright, passwords and keys, network and device names,
  addresses, accounts and licences, IPTC, Bluetooth pairing, location, and,
  as a safety net, every value that reads as text where the program does not
  know the field as harmless. Without the firmware's name for every field
  this cannot be exact, so some harmless texts are replaced too; the window
  and `pmca-console privacy` say so and list what is covered, and which files
  always hold everything (backup file, reset copies, network settings, usage
  log, raw dumps).
- Memory view and camera comparison hide these values behind stars, with the
  reason on hover, until *Show values that may be sensitive* is switched on
  for the session. Dumps, the comparison export and the CSV export carry them
  only with *Include values that may be sensitive*. A dump records why a value
  may be sensitive (`sensitive`), whether it was replaced or not.
- The backup page says that a backup file always holds everything.

- Backup, memory view and camera comparison show the settings image drawn to
  scale: the whole file with any further images, and the first image split
  into header, tables, reserve and data region, with the largest unclaimed
  runs marked. Every stretch names its address range and size on hover.
  A magnifier under each bar enlarges the spot under the pointer (click holds
  it, the mouse wheel zooms) and names the value lying there: id, name, size
  and its first bytes. On the backup and memory pages the drawing starts
  folded away.
- Memory view and camera comparison: a dump or backup image can be dropped
  onto the file box, as on the other pages.
- Camera comparison: a map of the first camera's data region in 1,024 columns,
  each coloured by the most notable finding that begins in it. Clicking a
  column, or dragging across several, limits the table to the values there.
  Comparison rows and exports carry the value's offset in the first image.
  The map shows the findings switched on above it, in their colours and with
  a legend; a single differing value is drawn wide enough to be seen.
- Memory view: a short explanation of how a record in the settings file on the
  memory card, a property in the settings memory and a name in the firmware
  share one number, and how memory sets are laid out.
- Memory view: a stored value can be given the name the camera shows for it
  (for example Manual or +2). These value names stay on the computer, appear
  in place of the number, and go into the plugin when own names are saved as
  one. Memory-set arrays are marked in the list; a setting's detail shows its
  memory sets from the array right behind it, and the array's detail names the
  setting in front. The working copy (element 0) is explained and compared
  with the stored sets.
- Memory view: an array that holds one element per memory set is split into
  its slots in the detail, element 0 being the working copy of the slot
  loaded last. The number of slots comes from the camera's own count
  (property `0x003e000c` plus one).
- Name tables can carry the firmware's names for stored values (menu
  options), as `=value` lines; the memory view shows them in place of the
  number where a table has one.
- Camera comparison: different models can be lined up by firmware name
  instead of by id where installed tables name the properties (window and
  `compare-backups --by-name`). Rows that are memory-set arrays, and the
  value the USB read itself changes, are marked.
- `print-camset --backup` takes the element count of the memory-set arrays
  from the backup, and where installed tables name the properties it finds
  memory-set arrays and array elements by name that their position misses.
- `pmca-console wbi inspect|unpack|diff` reads Sony WBI1 warm-boot images
  offline: the memory sections with their addresses, sizes and SHA-256, every
  section unpacked into a new folder, or which sections differ between two
  images (`--json` for scripts). Contributed by fkr-0.
- Service shell: `pull-verified <camera path> <file> <size> [sha256]` reads a
  file or partition twice and saves it only when both reads have the expected
  size and the same SHA-256; an existing file is never replaced. Not yet
  tried against a camera. Contributed by fkr-0.
- After an app installation, the camera details show how much of the
  camera's app storage is used and free, as the camera reports it (window
  and console).
- Newer bodies such as the ILCE-7CR store a second, complete settings image
  behind the first one in `Backup.bin`, which the tools used to skip as
  padding. `print-backup`, the service shell's `bk dump-txt`, backup dumps and
  the camera comparison now include it. Its properties are numbered separately
  and appear as `2:0x…`; they are shown only and never offered for writing.
- `print-camset --backup <Backup.bin>` locates every record of a settings
  file in a backup of the same camera: record `N` is backup property
  `0x02cf000N`, arrays lie consecutively or in steps of two, and each memory
  set is one element of an array property, usually right after the live
  value. Values are compared, not assumed, so a backup from another camera or
  another day shows up as such.
- Plugins can bring tables of the firmware's names for backup properties
  (`names` in `plugin.json`, files under `names/`). `print-backup`,
  `bk dump-txt` and `print-camset --backup` show the name that fits the camera
  beside each id, together with where it comes from; `plugins names` lists the
  tables and searches them. Names are for reading only and never used to
  write a value. `plugin.json` and the tables may now start with a
  byte-order mark.
- Firmware names also appear in backup dumps (`fwName`), in the camera
  comparison (beside the name column, in the text report and with a new
  export filter, `--only-fw-named` on the console), in the function analysis
  and in the reference check. Where the compared cameras disagree about a
  name, it is marked as a conflict; a name only some of them know is marked
  with the cameras it holds for. The plugin list shows how many names a
  plugin brings.
- Look at the memory: a new analysis that reads a camera or opens a
  `Backup.bin` or dump and lists every value with its toolkit and firmware
  name, searchable and filterable (named, changed from the factory value,
  writable, second image).
  - Values can be shown as hex, number, signed number, bits, text or BCD
    digits; *Automatic* picks text or a number where it fits and names the
    state of known switches (on/off, PAL/NTSC).
  - Empty values are hidden by default and the rest is grouped by subsystem,
    each group with its count, how many are named, and the word its firmware
    names share.
  - A click on a row opens its detail: a hex dump, every reading of the value
    side by side, the factory value, the attributes in words and where the
    name comes from.
  - *Read the camera again* (or open a newer file) marks every value that
    changed in between, with the old value in the detail.
  - Own names and notes per property and model; a finished function analysis
    adds its finding by itself. They can be saved as a name-table plugin,
    deleted one by one in the detail, or all at once for the model.
  - Per row: copy the address, or check it on another camera, which opens the
    reference check with the address and current value filled in.
  - The filtered list can be saved as CSV with whole values.
  - Serial number, photographer and copyright holder are marked as withheld
    in the list and the detail, and left out of the CSV as of every dump.

### Changed

- `dump-backup`: `--include-sensitive` replaces `--with-serial`,
  `--with-photographer` and `--with-copyright` (still accepted, now meaning
  everything); `compare-backups` takes `--include-sensitive` too. Values
  recognised as sensitive only by a name table were missed before on cameras
  without one, and in the images behind the first.
- App backups go into a folder named by model and a short digest instead of
  the serial number.
- Own value names cannot be given to values that may be sensitive, since they
  go into a plugin made to be shared.
- The read/write badge now stands only beside the button that acts, no longer
  also in the card heading, and has the same size everywhere.
- Memory view: the result is split into three cards: where the values come
  from, how the file is laid out, and the values with their search, filters
  and exports.
- macOS: the work that needs administrator rights (tweaks, service shell,
  function analysis, firmware, reading a camera in mass-storage mode) now runs
  in `pmca-broker`, a small helper program inside the app, started through
  `sudo`. The password is asked for in a dialog of its own. The isolated tests
  that reached the camera's mass-storage connection on macOS 26 ran this way;
  whether the app now gets there too is still being tested.
- macOS: when the camera's mass-storage connection cannot be taken, the error
  details now also name the drivers holding it right after the capture and at
  the moment it was refused.
- Dumps and the memory view also withhold network, account and licence data
  (Wi-Fi, FTP, SSH fingerprints, licences, IPTC, MAC addresses, device and
  user names) wherever an installed name table identifies them.
- The analysis is one menu entry with a choice of three: look at the memory,
  find a setting (search for it, or check a place already known), and
  compare cameras. The separate entries for the function analysis and the
  camera comparison are gone. Name tables can be fetched from the plugin
  sources right there.
- The analysis switch in the settings is now "Allow write tests in the
  analysis", off by default and asked for with the same ticked consent as a
  write test. It no longer hides the analysis: reading, looking and comparing
  always work, while write tests in the function analysis and the reference
  check stay locked until it is on, and the backend refuses them as well.
  Putting back a value a test wrote is never locked. The console is
  unchanged.
- Both ways of finding a setting now always say where the write test stands:
  locked in the settings (with the way there), not chosen for this run, or,
  per finding, why it cannot be offered (too large, protected by the camera,
  attributes unknown).

### Fixed

- Memory view: a property with several factory-value bits no longer reads
  "has a factory value, has a factory value"; the detail lists the bits. On
  arrays, which never carry a factory value, the bits keep their raw names
  and are marked as unexplained.
- Restoring a backup no longer fails when the camera's clock or counters
  move on while the image is written (seen on an ILCE-7CR in movie mode).
  The read-back may differ only in the values of a few properties that the
  camera changed itself or keeps read-only; those are named, everything else
  must match byte for byte, and a value that reads back as it was before the
  write still counts as a failed write.
- The search for sources and projects now also finds repositories that are
  forks, such as dired/PMCA-HDMICam; GitHub leaves forks out unless asked.
- Switching to updater mode waits up to two minutes instead of 30 seconds for
  the confirmation on the camera and its restart. The message says the screen
  may stay black meanwhile, and after a timeout, what to check before switching
  the camera off. Contributed by fkr-0.

## [1.13.0] - 2026-11-15

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- The desktop app can update itself. When a newer version is announced, a
  *Download and install* button fetches that release, checks its signature
  against a key built into the program and, on your word, installs it — either
  now, restarting into the new version, or when you next close the window. It is
  offered only on the installed Windows and macOS builds and the Linux AppImage;
  the portable archive and the Debian package are updated the way they were
  installed. An update waits until any camera operation, open session or running
  installation has finished. Installations from before this release do not have
  the updater yet and need updating by hand once.
- The command-line program can update itself with `pmca-console update`. It
  checks GitHub for a newer version and, once you confirm (or with `--yes` in a
  script), downloads the archive for your platform, verifies its signature
  against a key built into the program, and replaces the running executable. It
  never runs on its own, and a copy installed by a package manager is left to
  that manager. The release's command-line archives now carry a `.sig`
  signature for it to check.
- When a newer, BIONZ XR body (such as the ILCE-7M5) is asked for service mode,
  the camera is now recognised by its RSA-signed sign-in ("Senser v2") and the
  tool explains that this mode needs the manufacturer's private key and cannot
  be entered, instead of showing an opaque "invalid authentication response 9".
  Reading camera information and installing apps over MTP are unaffected.

### Changed

- The *Projects* page now shows a pinned project's details the moment it is
  added, and keeps them so the page is filled in again on the next start
  without asking GitHub. *Refresh* is only needed to check for newer releases.
- The note under *Show the Application menu* explains how to put a single app
  on the AEL button or soft key B: set the key to *Download Appli.* first, then
  choose the app under *Select Application*, which stays greyed out until then.
  ([#10](https://github.com/masterflai/pmca-re-reloaded/issues/10))

### Fixed

- macOS 26: reaching the service and tweaks modes on a camera in mass-storage
  mode could fail with "The USB transfer failed" (error 0xe00002be). The new
  mass-storage driver reclaims the freed interface before the program can open
  it, and the interface was also captured while its disk driver was still
  settling. The capture now waits for the mass-storage driver and for the
  registry to go quiet first, and the final attempt takes the other route
  (through IOUSBHost) on a settled camera instead of resetting once more.
  Reading the camera, installing apps and the usage log over MTP are unaffected.
- The light rim of the program icon was too faint on a dark taskbar: Windows
  shrank a larger image to the taskbar size and blurred the thin rim into the
  dark camera. The icon now carries every size the taskbar uses, its edges sit
  on whole pixels, and the rim is brighter and wider.

## [1.12.0] - 2026-11-10

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- A *Projects* page under *Applications*, and `pmca-console projects`, to
  follow independent projects by others on GitHub. Search for repositories with
  the topic `pmca-project`, pin the interesting ones, and *Refresh* shows what
  their `pmca-project.yaml` and GitHub say, with the newest release and a mark
  when it is new since the last refresh. Nothing is downloaded or installed,
  and the page says plainly that the projects are independent and neither
  checked nor curated by this program. GitHub is only asked when you click.
  How to list a project: [docs/projects.md](docs/projects.md).
- After clicking the version number, the box that reports the result offers
  to check for a new version at every start, and says that this can be
  switched off again in the settings.
- A *Diagnosis* page under *Maintenance*, between *Shell* and *File tools*.
  It gathers what only reads and helps when something does not work: the
  check for Windows services that keep the camera busy, moved there from
  *Camera info*, and the camera's usage log. The log is now read and shown in
  the window: its header figures, how often each event number occurs (a click
  filters the entries) and the entries themselves, newest first, 200 at a
  time; after a second read the page says how many entries are new. Saving is
  optional and always writes the complete log.
- *Camera info* opens with a heading and a short explanation of what reading
  the camera shows.
- `pmca-console print-camset` reads the settings file a camera saves to the
  card with Save/Load Settings (`CAMSET*.DAT`): model, save time, firmware,
  video system and every record with its value. With `--against` a second
  file, only the records that differ are listed, so one menu change shows up
  as the records it moved. Both checksums are checked; records are shown by
  number, not named. The container layout follows the
  [camset](https://github.com/camset-dev/camset) project's description.
  Files in the older, much smaller format of cameras with the menu from
  before 2021 (such as the A7R IV or A9 II) are recognised and named as such
  instead of being reported as damaged.

### Changed

- The welcome page no longer carries its own section on tweaks and languages;
  the Tweaks page already explains them. What it said about the camera's menu
  languages, and that the language picker only changes this program, now sits
  next to the language tweak itself.
- *Where to find what* on the welcome page now follows the navigation, group
  by group and in the same order, and includes GPS, Projects and, once switched
  on, the function analysis. Several descriptions were out of date.
- Under *Applications*, the pages are now Apps, Projects, GPS and Network.
- On the Apps page, the community apps come first, followed by installing an
  app from a file, now with a heading of its own, and the app backup.
- The program icon has a light rim, so it stays visible on a dark taskbar,
  in Explorer and in Alt+Tab. In the dark theme, the logo at the top left of
  the window shows a light camera.
- The welcome page is reworked: a new *Is my camera supported?* section, the
  first steps recommend the camera's “Auto” USB setting and no longer promise
  every feature after the connection test, the Windows driver note names the
  features that actually need the driver, and the privacy section lists every
  network connection briefly. The privacy notice on the License page now also
  names the key import and the Projects page.
- After reading the camera, *Camera info* shows what the compatibility list
  says about the model: apps, updater shell and GPS.
- When GitHub refuses a request because too many were made within the hour,
  the program now says so instead of reporting a failed network request.
- The texts of all pages were reviewed. Outdated statements are corrected: the
  settings name the single *Shell* page, the camera comparison is no longer
  said to need no camera, the key material and tweak lists are complete, and
  the macOS notes say that macOS 26 for now only allows the functions that run
  over MTP. The app backup now says that updater mode can reset the camera's
  settings. Repetitions were removed, the German texts address the reader
  formally throughout, and the warranty notice on the License page is worded
  more precisely.
- A camera that refuses to hand out its usage log, such as the ILCE-7CR, now
  gets a message saying so instead of "This camera model does not support this
  function".
- The navigation is more compact, so a maximised window on a Full HD screen
  shows it without a scrollbar; entries and font size are unchanged.
- The GPS page explains in a few sentences what the assist data is for, where
  it comes from and that it goes out of date after a few weeks.
- The serial console warns against editing files in place on the camera: the
  BusyBox on some cameras does not know `conv=notrunc` for `dd` and truncates
  the file, which has already cost someone a working camera. `push` now also
  reports how many bytes it wrote, and says that it always writes the whole
  file.
- The Spanish texts now address the reader politely throughout; they used to
  mix the two forms. The Polish texts keep their imperative style but no
  longer address the reader familiarly.

### Removed

- The link to zv-e10-re on the License page.

### Fixed

- macOS: IOUSBHost no longer resends a control request after the camera
  responds with a USB stall. A Sony camera can stall the request and still
  begin entering service mode.

## [1.11.0] - 2026-11-09

### Fixed

- macOS: opening a camera in mass-storage mode no longer fails with "The USB
  transfer failed" while the card is still mounted. The program takes the
  camera from the kernel's disk driver the way libusb does, and that step was
  run before the card had been unmounted and before the disk driver had
  finished starting — the interface then could not be opened, and the failed
  attempt reset the camera, which cost the fallback path its turn as well. The
  card is now unmounted first, as the measurement script always did, the
  interface is given a moment to reappear after the camera is taken, and a
  reset only ends the round that caused it instead of the whole attempt.
- Saving and restoring a backup no longer refuse cameras whose settings image
  is larger than about 1 MB. The check that stood in the way was a precaution
  from a time when nothing that size had been moved in one piece; since then an
  ILCE-7CR has had its 2,390,264-byte image read out and verified, written back
  unchanged, and written back with a change and reverted. A camera that cannot
  move its image in one piece fails outright whatever the image measures, so
  the size told nothing about it and the check only refused working cameras.
- Saving a backup now tries a second time on a fresh session if the first
  attempt fails. The cameras that refuse this transfer take the USB session
  down with them, so a retry within the same session could not have worked.
  Reading changes nothing on the camera, so the second attempt costs a wait and
  nothing else. Writing is deliberately not retried: nothing is persisted
  before the written image has been read back and compared, so a failed write
  leaves the stored settings as they were, and after one a person should decide
  what happens next rather than the program trying again by itself.
- A run that fails on the way into service mode no longer leaves the camera
  there. The last step of that way in is the authentication, and it runs on a
  camera that has already switched — so a failure at that point, a missing
  service-mode key above all, stranded it. The next run then met a camera whose
  senser subsystem was already started, which answers a fresh handshake with a
  stalled endpoint, and reported it as stuck in service mode from an earlier
  run; only switching the camera off and on again cleared it. The camera is now
  asked to leave service mode before the driver bindings are released, in that
  order, because the request that ends the mode is a USB transfer and needs a
  binding to travel on. Reported and confirmed on a NEX-6 in
  [#7](https://github.com/masterflai/pmca-re-reloaded/issues/7).
- macOS: the program now takes over the camera's mass storage the way libusb
  does — capturing the device through IOKit's IOUSBLib and claiming the
  interface directly — instead of going through IOUSBHost, which could not open
  the interface on macOS 26. A probe built with real libusb confirmed this path
  reaches the camera there as root. The IOUSBHost capture stays as a fallback,
  and the macOS diagnostic probe gained a step that exercises the new path on
  its own.
- macOS: when the camera cannot be taken over, the message names other
  programs that have the camera open, such as a web browser, and asks to close
  them. The diagnostic trace shows which program opened each connection.
- macOS: switching to service mode right after the camera came up in mass
  storage failed with a USB transfer error. The program now waits until macOS
  has finished setting up the camera before taking it over, and if the camera
  still refuses, it resets the camera and tries again up to two more times.
  Other interfaces that macOS holds are now taken over the same way.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- A camera's whole settings store can be written out as a JSON dump and two or
  more of those can be compared. The new "Camera comparison" page collects dumps
  three ways — read one from a connected camera, turn a backup image you
  already have into one, or open a dump somebody shared — and says how many are
  still needed before a comparison can run. The console offers the same through
  `dump-backup` and `compare-backups`.
- Every property is sorted into one of seven findings: the same everywhere,
  nearly the same, different, stored at a different length, apparently unused,
  missing on one camera, or known to change by itself. Each finding explains
  itself on hover and in full in a panel of its own, because two of them are
  easy to misread: "apparently unused" is a judgement the program forms, while
  "missing" is a fact about the camera.
- Properties whose shape suggests a setting are marked: a single byte the
  cameras disagree about, holding either 0 or 1 ("switch") or any small number
  ("short list"), and writable. This is the shape of the flag that turns a whole
  menu category on, and it can be filtered for on screen and in the export.
- Reading a camera from this page writes the dump and, unless asked otherwise,
  keeps the backup image beside it. Both are named after the camera and the day,
  so a folder of them reads correctly without anybody naming anything.
- The result can be exported with any selection of findings. The export follows
  what the table is showing rather than asking the same question twice.
- Where two of the compared files come from the same camera, whatever differs
  between them changed by itself and is reported as noise rather than as a
  difference between bodies. On a pair of readings from one camera this found
  exactly the one property already known from the hardware notes to drift.
- The dump also reports how the image is laid out: header, tables, the reserve
  in front of the data region, and which data bytes no property claims. The
  page says plainly what that free space is not — the settings store is read by
  the camera's own firmware, so a byte written where no property lives is a
  byte nobody reads.
- The serial number, the photographer and the copyright holder are left out of a
  dump unless they are asked for, because these files are made to be exchanged.
  The dump says in plain words which of them it is missing, so whoever receives
  one can see it. A short digest still lets two dumps of the same camera
  recognise each other without carrying the serial number itself.
- Adding a connected camera to a comparison says so when no camera is answering,
  instead of starting a read that takes minutes and then failing. The check only
  looks at what the operating system lists and opens no device.
- The navigation can be unpinned with the pin next to the version number or
  Ctrl+B. It then folds down to a strip of icons and opens over the page when
  the pointer rests on it, when the program icon at its top is clicked or when
  it receives keyboard focus. In a window narrower than 1000 pixels it unpins
  itself without changing the saved choice. Every entry now carries an icon,
  and the rail's head shows the program icon and name.
- The page header names the open page and its group instead of repeating the
  program's name.
- A new navigation group "Analysis" holds the camera comparison and the
  function analysis, which the menu now calls by that full name; the
  maintenance group had grown too long.
- A status line under the navigation shows whether a camera is plugged in, and
  names its model once it has been read. It only looks at what the operating
  system lists and opens no device, so it never disturbs a running operation.
- The language choice sits next to the theme switch as a globe with the
  language code.
- *Show the Application menu* on the Tweaks page (`tweaks --enable appMenu` on
  the command line). Some region presets of NEX-6, NEX-5R and NEX-5T hide the
  menu for installed apps, and with it the option to put an app on the AEL
  button or soft key B. The switch is offered only on these three models and
  only while the setting holds one of its two known values. Because the camera
  marks the setting read-only, it is written through the full backup image.
  Setup → Initialize on the camera turns it off again.
  ([#7](https://github.com/masterflai/pmca-re-reloaded/issues/7))

### Changed

- The release notes give the current way to open the unsigned macOS app
  (*System Settings → Privacy & Security → Open Anyway*; right-click → *Open*
  no longer works on macOS 15 and later), and the README explains how to tell
  a virus scanner's false positive from a real problem
  ([#5](https://github.com/masterflai/pmca-re-reloaded/issues/5)).
- The README and website pictures show the reorganised window, including the
  camera comparison and the function analysis.

## [1.10.0] - 2026-11-03

**The analysis module grew substantially and is now on by default.** Beyond
finding a property on your own camera, you can now check a known finding against
your camera and keep a full backup you can restore. The window was also
reorganised so related pages sit together.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- *Check a finding* on the Analysis page: enter the memory location and the
  value variants that were observed on another camera, and the program reports
  whether your own camera holds a matching value there — with an optional,
  reversible write test that confirms the location responds.
- A *Backup* page, and `backup --save` / `backup --restore` on the command line,
  to store a complete copy of the camera's writable area and put it back later.
  Restore only accepts a backup from the same camera, keeps a safety copy of the
  previous contents, and verifies what it wrote.

### Changed

- The analysis module is enabled by default. It can still be turned off in
  Settings.
- The Analysis page is split into *Discover* and *Check a finding* tabs, and the
  explanatory texts are collapsed until you open them.
- Service shell and firmware updater share one *Shell* page with tabs, the
  navigation is grouped into collapsible sections, and GPS has moved to its own
  page next to Wi-Fi. The Tools page accepts files by drag and drop, and the
  converters let you choose where the result is written.

## [1.9.0] - 2026-11-02

**Flash official firmware, and re-flash the same or an older version.** Firmware
flashing is now proven on real hardware. Re-flashing a version the camera would
otherwise refuse runs in two steps and restores the genuine version afterwards.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Flash an official Sony firmware image onto the camera, with a read-only check
  before anything is written and a confirmation that names the exact version
  transition.
- Re-flash the same or an older firmware version: the image is accepted at a
  raised version, then the genuine version is written back over service mode, so
  the camera reports its real version and stays re-flashable. The *Re-flash*
  option on the Firmware page, or `firmware --reflash`.
- Restore or set the reported firmware version by hand, to recover a camera left
  on a raised version by an interrupted re-flash — on the Firmware page, or with
  `firmware --restore-version` and `firmware --set-version`.

### Changed

- Firmware flashing is no longer labelled untested: it has been exercised on real
  hardware, while remaining the most destructive action in the program.

### Fixed

- macOS: a camera in mass-storage mode is reached through Apple's IOUSBHost
  framework first, and long commands are sent in packet-sized pieces. Only this
  way carried camera commands on macOS 26.
- macOS: the connection no longer begins with a Bulk-Only reset, after which
  the camera stopped answering on macOS 26; a plain INQUIRY readies it instead.

## [1.8.0] - 2026-10-31

**Find app sources from the Apps page.** *Search GitHub* now sits next to the
app list and shows only the sources not added yet, the list is called
*Community apps*, and the Linux AppImage can update itself through
AppImageUpdate.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- *Search GitHub* on the Apps page as well, next to *Load available apps*. It
  shows only sources not added yet, or says that every repository GitHub knows
  is already there; an added source's apps join the list at once.
- The Linux AppImage carries update information, and a `.zsync` file is
  published beside it, so AppImageUpdate and similar tools can update it in
  place. They only offer releases marked *Latest*.

### Changed

- The Apps page calls its list *Community apps* instead of *Community app
  store*, since it gathers apps from any number of sources. The note that Sony's
  own store is gone is plain text now rather than a highlighted notice.

## [1.7.1] - 2026-10-30

**Only stable app releases.** Apps from a GitHub source now come from the
release its developer marks as *Latest*, never from a pre-release, and
versions read the same everywhere.

### Fixed

- Apps from a GitHub source come from the release marked *Latest*. Before,
  the newest release with an APK was taken, a pre-release included.
- Versions in the app list no longer start with a `v` (`v1.11.0` is shown as
  `1.11.0`), so they read the same as the version on the camera.

### Security

- `zip` updated to 9.1.3 (GHSA-m665-v7pm-7grj): archives whose local and
  central headers disagree could be read differently than they were checked.
  The program reads apps and plugins with it.

## [1.7.0] - 2026-10-28

**Finding apps and cameras more easily.** Camera compatibility has its own
page in the navigation, an empty app list offers the community list first and
the original project's list second, and apps whose developers have archived
their projects are marked as such.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- An app whose GitHub repository its developer has archived is marked
  *archived* in the app list. Its details explain that the developer no longer
  works on it actively and that it may not work fully on every camera.

### Changed

- Camera compatibility is a page of its own in the navigation, right below
  Camera info, instead of a section at the end of that page. The device list
  is shown at once, without a button to unfold it.
- With no source added yet, the app list first offers this program's
  community list (`masterflai/pmca-community-sources`) and then the original
  project's list, each with its own question. The community list now comes
  first among the suggestions and is always listed first among the sources;
  an app offered identically by two sources is shown under it.

## [1.6.0] - 2026-10-28

**Apps are checked in full before they reach the camera.** An app from a
source is installed only when its signature holds for every file in it, which
makes a pinned certificate a real promise. With that in place, the suggested
community source `masterflai/pmca-community-sources` now also lists
[JPEGCAM](https://jpeg.cam) by James (jbuch1984), with his permission: it is
always downloaded from his own server and installed only if it is signed with
his certificate. On macOS 26 the mass-storage connection is still being
tested.

**Key material.** Installing an app, JPEGCAM included, needs key material the
program does not ship. Import it once, on the *Welcome* page or with
`pmca-console keys import <url or file>`, as described under
[Key material](https://github.com/masterflai/pmca-re-reloaded#key-material) in
the README. If it is missing, the program says so before the camera is
switched.

### Security

- An app from a source is installed only when its v1 signature holds for every
  file in it, as Android checks before installing. Until now only the
  certificate in the signature was compared, so a changed APK that kept the
  original signature files would have passed a `cert_sha256` pin and the
  check against the first download.
- Downloads follow redirects only over HTTPS.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- The key-material card on the Welcome page has a folded section that lists
  which features need which key material: camera info none, app installation
  the XPD checksum key (and SPK for an app), service mode the service-mode
  keys, updater mode the FDAT key material.
- Clicking the version number below the navigation checks for a new version
  right away, also when the check at start is switched off, and says how it
  ended. The focus then moves to the notice.

### Changed

- The notice about a new version can be folded away.
- The suggested community source is described as also listing apps whose
  authors asked to be listed.
- `docs/app-sources.md` describes what happens to a published app: where it
  is downloaded from, what is checked, that it is not changed, and that an
  update goes over the installed copy.
- macOS: after the mass-storage drivers have been taken off the camera, its
  interface is claimed through `nusb` first and through IOUSBHost only if that
  fails.

### Fixed

- Installing an app, or reading the camera's apps, now checks for the needed
  key material before the camera is switched, and offers the key import when
  it is missing. Before, the camera could be left in app-install mode with a
  general error.
- Switching a camera from MTP to mass storage no longer fails when the camera
  leaves the bus before it has answered the request, which happened on macOS.

## [1.5.0] - 2026-10-28

**More ways to publish and to trust apps.** Sources can point to a JSON
release document and name the certificate their apps are signed with, a second
list is offered for apps whose authors have archived their projects, and the
app list can be narrowed to one source.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Sources can name an app's release through a JSON document of the author's
  own: `release: type: json` with the document's `url` and a `download` address
  containing `{version}` and `{build}`. Authors who already publish such a
  document need not change anything (format in `docs/app-sources.md`).
- An app entry can name the SHA-256 of its signing certificate (`cert_sha256`).
  Every download is then checked against it, the first one included; an APK
  signed otherwise is refused before it reaches the camera.
- A second source is offered as a suggestion under *Settings → App and plugin
  sources*: `masterflai/pmca-community-sources`, for apps whose authors have
  archived their projects. It points only to the authors' own releases.
- Community app store: once the list comes from more than one source, it can
  be narrowed to a single source.

### Changed

- Console: `install --app` no longer asks for `--source` when several sources
  offer the same app in the same way (same release and certificate); the
  source added first is used. Only offers that lead to different files still
  need the choice.

## [1.4.1] - 2026-10-27

Two small fixes: apps with an obfuscated manifest are read correctly, and the
README describes how to open the app on current macOS versions.

### Fixed

- Apps whose manifest has blanked attribute names (left by some obfuscators)
  now show their version and minimum Android version; the names are taken from
  the attribute ids.
- README: on macOS 15 and later a blocked first start is allowed under
  *System Settings → Privacy & Security → Open Anyway*; right-click → *Open*
  no longer does it.

## [1.4.0] - 2026-10-26

**Back up your camera's apps.** The apps installed on a camera can now be
copied to your computer and installed again later, even once their source is
gone. The console catches up with the window: shutter count from a photo, the
switch to mass storage and the warnings about models the lists do not cover.

**macOS:** the app backup uses the camera's updater mode, which has still not
been tried on a Mac with a camera. Until it has been reported to work there,
make backups from Windows or Linux.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- App backup: the apps installed on a camera are copied to this computer
  (Apps page, `pmca-console apps backup --confirm`), one `.apk` per app with a
  checksum, in a folder per camera. The camera restarts into updater mode for
  it; its app storage is mounted read-only. A saved app is restored with the
  normal installation.
- The backup folder can be chosen on the Apps page; the choice is remembered
  and also used by `pmca-console apps backup` without `--out`.
- Tweaks page: a folded explanation of what tweaks are, how reading and
  writing them works, the way back, and what is needed.
- Console: `pmca-console photo <file>` reads the shutter count from a photo,
  and `pmca-console mass-storage` switches a camera in MTP mode to mass
  storage; a command that fails on an MTP camera points to it.
- Console: before installing apps, sending GPS data, the firmware update, the
  updater shell and the app backup, a warning appears when the device lists
  do not vouch for the camera, as the window has always shown. A running
  Windows service known to block the camera is named at start.

### Changed

- The device lists live in the shared core instead of the window, so the
  console and the window check models against the same lists.

### Fixed

- Windows: entering updater mode (firmware update, updater shell) sometimes
  failed with "SCSI pass-through ioctl failed" right after the camera
  restarted. The first command is now retried for a few seconds, and the
  error message includes the Windows error code.

## [1.3.0] - 2026-10-26

**Apps and plugins from anyone.** Developers publish camera apps and plugins
in a GitHub repository of their own; users add the sources they choose. The
program hosts nothing and checks nothing. How to publish:
[Publishing apps and plugins](https://github.com/masterflai/pmca-re-reloaded/blob/main/docs/app-sources.md).

**macOS:** firmware updates and the updater shell have still not been tried
on a Mac with a camera. Until a successful update on a Mac has been reported,
update the firmware from Windows or with Sony's own updater.

**macOS 26:** reading the camera information with the camera's USB connection
set to MTP is confirmed. The reworked mass-storage connection below, which the
tweaks, the service shell, the function analysis, firmware updates and the
updater shell need, has not yet been confirmed on macOS 26.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- App and plugin sources. Apps and plugins from other developers now come from
  sources you add yourself: public GitHub repositories with a
  `pmca-source.yaml` (format in `docs/app-sources.md`, compatible with the
  OpenMemories app list). The program ships no source and checks none. Under
  *Settings → App and plugin sources* you add or remove sources, switch on the
  original project's app list as a suggestion, and search GitHub for
  repositories with the topic `pmca-source`; stars are shown for every source.
  Plugins can be installed from your sources in the plugin card. Console:
  `sources list|add|remove|search`, `plugins available|get`,
  `install --app <package> [--source <owner/repo>]`.
- The first download of an app from a source remembers its signing
  certificate; a later version signed by someone else is refused.
- Plugin signatures (Ed25519). `pmca-console plugins keygen` creates a key,
  `plugins pack --key` signs a plugin. The program shows the key before
  installing, remembers it for plugins from a source like an app's
  certificate, and replaces an installed signed plugin only with a file signed
  by the same key.
- A plugin can translate its name and description: the messages
  `plg-<id>-name` and `plg-<id>-description` in its own language files are
  shown in place of the manifest's text once the plugin is installed.
- Six more languages: Traditional Chinese (Taiwan and Hong Kong), Korean,
  Vietnamese, Thai and Ukrainian. 27 languages in total.

### Changed

- The OpenMemories app list is no longer read without being asked: after the
  update the app list stays empty until you add a source or switch on the
  suggestion. Loading the apps without any source offers to switch it on.
- Apps, plugins and sources have a *Details* panel with the description and
  the addresses of their repository, project page and source, each with a
  copy button: the program still opens no browser itself.
- Every file field now has its "Browse…" button at the start of the line.
- The areas a file can be dropped onto are outlined and tinted in the accent
  colour, so they stand out before a file is dragged over them.
- "No camera found" now says what to check when the camera's display keeps
  saying that it is connecting: a charge-only cable carries no data, so the
  computer never sees the camera. The message suggests a data cable, a direct
  connection without hub or adapter, switching the camera off and on, and
  briefly removing the battery. It also gives a quick cable test: over a data
  cable even a switched-off camera is detected and reported as not ready, so
  "No camera found" with the camera off points to a charge-only cable.
- macOS: with the camera's USB connection set to Auto or Mass Storage, the
  app now reads the camera information as well. It asks for your
  administrator password for this, as it does for the tweaks; in MTP mode no
  password is needed.
- macOS: when taking the camera's mass-storage connection fails, the error
  message names the macOS version, the system drivers that hold the camera
  before and after the attempt, and every step with its timing.

### Fixed

- macOS: the camera's mass-storage connection, which the tweaks, the service
  shell and the other functions in service or updater mode go through, was
  reworked. The program unmounts the camera's card first, takes the camera
  from the system through Apple's IOUSBHost framework (macOS 26 no longer lets
  programs reach an interface held by one of its drivers through the older
  interface, even with administrator rights), keeps hold of it while working,
  and sets up its USB configuration afresh. If that is refused, it tries the
  earlier ways in turn; if nothing works, the camera is reset so its card comes
  back. Before, these functions failed with "The USB transfer failed" (error
  0xe00002be) once the camera had switched to mass-storage mode.

### Security

- `ctutils` updated to 0.4.5 (RUSTSEC-2026-0385, non-constant-time mask
  generation and `u128` comparisons).
- GUI: `tokio` updated to 1.54.1 (RUSTSEC-2026-0386, `AsyncFd::new` violates
  I/O safety).

## [1.2.0] - 2026-10-21

**macOS:** firmware updates and the updater shell have still not been tried
on a Mac with a camera. Until a successful update on a Mac has been reported,
update the firmware from Windows or with Sony's own updater.

**macOS 26:** for now only reading the camera information works, with the
camera's USB connection set to MTP. The service menu cannot be reached yet:
the tweaks, the service shell, the function analysis, firmware updates and the
updater shell all need the camera's mass-storage connection, and macOS 26 no
longer hands it to a program, even with administrator rights. This is being
investigated.

**Linux:** this release has been confirmed on a Sony α6000 (ILCE-6000,
firmware 3.21) with its USB connection set to *Auto*: reading the camera
information, reading and changing the settings memory and installing apps all
worked.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Settings: an update notification, off by default. When you switch it on, the
  app asks GitHub at every start whether a newer release exists and, if so,
  shows its version and download address at the top of the window.
  Pre-releases are not announced.

### Changed

- The "show all menu languages" switch now counts language slots rather than
  languages, and notes that a camera shows only the languages its firmware
  knows: an RX1RM2 shows 33 of the 35. Which language sits in which slot has
  been measured on that camera, which also confirms that the two languages a
  Japanese camera cannot show are simplified and traditional Chinese.

### Fixed

- Plugins: a plugin made for a newer or a different edition of the program was
  refused with a raw parser message listing every allowed field. It now says
  in your language which feature this version does not know.
- Command line: commands that never use a camera (plugins, keys, the file
  tools, `license`, `apps`) no longer look for drivers an earlier run left
  behind. A camera command that finds one now actually asks for the
  administrator rights its message announces.

## [1.1.4] - 2026-10-21

**Caution on macOS:** the new macOS functions of this release have not yet
been tried on a Mac with a camera. This matters most for firmware updates: an
update that breaks off can leave the camera unable to start. Until a
successful update on a Mac has been reported, update the firmware from Windows
or with Sony's own updater, and use the updater shell on a Mac only if you
know how to recover the camera.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- macOS: the tweaks, the service shell, the function analysis, firmware
  updates and the updater shell work in the app. macOS hands the camera's
  mass-storage connection only to a program with administrator rights, so the
  app asks for your password once per run through the system dialog and keeps
  an elevated copy of itself for this work. The tweaks keep their service-mode
  session between reading and applying. The camera's card leaves Finder while
  this runs and comes back afterwards. Files the service and updater shells
  write to this computer belong to you, and relative paths start in your home
  folder.
- macOS: the service shell and the function analysis are available from the
  command line run with `sudo`, for example `sudo ./pmca-console serviceshell`.
  Without those rights the error message says what to do.

### Changed

- The theme is chosen with a single button that cycles through system, light
  and dark. A sun or moon shows the active theme; in system mode a small "A"
  sits next to it.
- Files a run under `sudo` creates in your user folder (keys, records kept
  before a change) now belong to you, not to the administrator account.
- Linux: the command-line program is now built on Ubuntu 22.04, so it also
  starts on distributions with an older C library (glibc).

### Fixed

- Windows: after writing to the camera in service mode, the camera could come
  back with the service-mode driver still assigned to its mass-storage side
  and ask you to check the connected device. The clean-up now also releases
  the driver of a camera that was switching modes at that moment; one left
  behind by an earlier version is released at the next camera task, after
  Windows asks for administrator rights.
- macOS and Linux, MTP mode: reading the camera information failed with
  “The camera aborted the USB transfer”. The program sent Sony's commands
  without first opening a session with the camera, which the camera requires.
  It now opens one, as it always did on Windows. If the camera rejects the very
  first request because an earlier program left a transfer unfinished, the
  connection is reset and the request is sent again.
- macOS: without administrator rights, a firmware update or the updater shell
  stops before the camera restarts into update mode. Before, the camera
  restarted first and then stayed in update mode until its battery was taken
  out.
- Command line: after `exit`, the service and updater shells printed their
  closing message twice.

### Security

- Downloads over HTTPS no longer accept certificates issued through the
  distrusted emSign intermediates (RUSTSEC-2026-0381, RUSTSEC-2026-0382).

## [1.1.3] - 2026-10-17

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Service mode now offers the camera's interactive serial console (a root
  BusyBox shell over USB on modern Linux models). In `pmca-console` type `term`
  in the service shell; in the app a console panel sits on the service page.
  From there, remounting `/usr` read-write and editing files in the camera's
  Linux userland are ordinary shell commands. The console still needs the
  service-mode keys, exactly as the rest of service mode does.

### Fixed

- macOS: opening the camera failed with “could not open interface for
  exclusive access” and the app wrongly suggested another cable or avoiding
  USB hubs. In MTP mode the system's camera service `ptpcamerad` holds the
  camera; the program now ends it and retries. The system restarts the
  service when it is needed again.
- macOS: in mass-storage mode the system's disk driver holds the camera and
  cannot be displaced. The error now says so and asks to set the camera's USB
  connection to MTP.
- macOS: the setup notes claimed that mass-storage mode works through Sony's
  Camera Driver. It does not; they now ask for MTP mode instead.

### Changed

- Windows: the installers now look like the app. The setup file has its own
  icon instead of the generic NSIS one, and the NSIS and MSI pages show the
  app's colours, camera and wordmark.
- The demo animation in the README now follows the reader's light or dark
  colour scheme, like the screenshots.

## [1.1.2] - 2026-10-17

### Fixed

- Linux: in mass-storage mode the kernel's `usb-storage` driver held the
  camera, so opening it failed with “interface is busy” and the app wrongly
  suggested another cable. The program now detaches that driver itself when it
  claims the interface, so no manual step is needed.
- Linux: if another program still holds the camera (for example the desktop's
  media monitor), the error now says so and points to `scripts/linux-prepare.sh`
  instead of suggesting a cable change.

## [1.1.1] - 2026-10-17

### Fixed

- Linux: when the program was not allowed to open the camera over USB, it
  wrongly suggested trying another cable or port. It now explains that this is
  a permission question, solved once with a udev rule, and points to
  `scripts/linux-prepare.sh`.
- Linux: `scripts/linux-prepare.sh` installed its udev rule under a name that
  sorted too late for the access-granting `uaccess` tag to take effect, so
  opening the camera still failed. The rule is now installed where it works,
  and an earlier, wrongly named copy is removed.

## [1.1.0] - 2026-10-16

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- Windows: drivers that Zadig or a similar tool left for Sony cameras — as
  the original Sony-PMCA-RE had users install — are found at start, and the
  app offers to remove them. They took the camera before this program's own
  driver and made service mode fail. On the command line:
  `pmca-console driver zadig [--remove]`.

### Fixed

- License page: the fwtool.py link pointed to a repository that does not exist.
- License page: the Nex-Hack wiki is offline; the link now leads to its archived copy.
- Windows installer: *Delete the application data* during uninstallation now
  also removes imported keys, plugins, edited translations and rollback copies.

## [1.0.0] - 2026-10-16

The first public release: a new implementation of the ideas behind
Sony-PMCA-RE, as a desktop application and a command line for Windows, macOS
and Linux.

### Added

- Catalogue check: *Analysis → Check the settings catalogue* and
  `pmca-console catalog-check` read the camera's settings, or a backup, and
  check every place the catalogue gives for the model: present, of the
  expected size and factory value, and holding a value the setting can take.
  Read-only. The firmware version comes from the camera where it answers, and
  otherwise from the build string every backup carries, for 101 known
  firmware versions; backups, dumps and the memory view use it too.
- **Desktop app** for Windows, macOS and Linux, with light and dark theme and
  21 languages, each editable from within the app.
- **Command line** `pmca-console` with the same functions, for scripts and
  experts.
- **Camera information**: model, product code, serial number, firmware, lens
  and USB mode; the shutter count read from ARW, JPEG or HEIF photos; the
  camera's usage log, decoded.
- **Apps**: install your own `.apk` files, or several apps at once from the
  community app list, with a comparison against the apps already on the camera.
- **Firmware**: check an official firmware file against the connected camera
  and install it (experimental); the updater shell, with the update image
  generated on your computer.
- **Settings memory**: read and change settings the camera has but does not
  offer in its menu — video recording limit, menu languages, PAL/NTSC and
  more. Every change is backed up, read back, compared and reversible.
- **Function analysis** (experimental): find where a menu setting is stored in
  the settings memory and compare findings between cameras.
- **Network settings**: GPS assist data, access points and live-streaming
  settings.
- **File tools**: inspect backup images, usage logs and firmware files offline.
- **Service shell and updater shell** behind an *Advanced mode* switch.
- **Driver handling on Windows** without Zadig: WinUSB is assigned only for
  service mode, by a helper that asks for administrator rights once per
  session, and removed again afterwards.
- **Key import**: no Sony key material ships with the program; you import it
  from a source of your choice, and only byte sequences with a known digest
  are kept.
- **Plugins**: translations, compatibility notes, settings switches and
  sandboxed WebAssembly tools, installed from your own disk.
- **Device list** in the app with the functions each known model supports,
  plus community reports for further models.

[1.19.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.18.2...v1.19.0
[1.18.2]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.18.1...v1.18.2
[1.18.1]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.18.0...v1.18.1
[1.18.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.17.0...v1.18.0
[1.17.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.16.0...v1.17.0
[1.16.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.15.1...v1.16.0
[1.15.1]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.15.0...v1.15.1
[1.15.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.14.1...v1.15.0
[1.14.1]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.14.0...v1.14.1
[1.14.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.13.0...v1.14.0
[1.13.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.12.0...v1.13.0
[1.12.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.11.0...v1.12.0
[1.11.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.10.0...v1.11.0
[1.1.0]: https://github.com/masterflai/pmca-re-reloaded/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/masterflai/pmca-re-reloaded/releases/tag/v1.0.0
