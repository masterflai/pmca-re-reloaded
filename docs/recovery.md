---
title: Recovery – what to do if a camera misbehaves after a write
---

# Recovery: what to do if a camera misbehaves after a write

Most problems this program can cause are easy to undo, because almost
everything it changes is either held only in RAM or is a single, known
setting that was saved before it was written. This page explains why, and
what to do for each situation. Flashing firmware is the one real exception
(see [Firmware flashing](#firmware-flashing) below).

## First step, always: pull the battery

If a camera starts behaving oddly after a tweak, an analysis write test, or
any other setting change, the first thing to try is the simplest: remove the
battery for about ten seconds, then put it back in and switch the camera on.

This matters because many cameras keep a little residual power after they are
switched off (capacitors, sometimes a small backup cell for the clock), long
enough that a RAM-only change can survive a simple power-off. Removing the
battery for ten seconds clears that residual power and forces a genuine cold
start, which discards anything that was never written to persistent storage.

## If a cold start is not enough: a setting was changed on purpose

Tweaks, and some analysis write tests, change one named, known setting in the
camera's settings memory – never an unknown or unrelated one. Before any such
write, the program saves the previous value:

* For a tweak: use *undo* (the console's `tweaks undo`, or the corresponding
  button in the app) to write the saved value back, or re-open the tweak and
  switch it back to its previous state.
* For a full settings backup/restore: restore the backup taken before the
  change (the library keeps it).

After writing the previous value back, pull the battery once more (see
above) so any RAM state that depended on the changed setting is cleared too.

## Firmware flashing

Firmware flashing is the one action in this program that is genuinely
irreversible if interrupted, and only applies to the older chip families this
program can flash at all (see [Supported devices](../README.md#supported-devices)
for which ones). While an update or a reflash is running, **do not** disconnect
the USB cable or remove the battery; let it finish. If it fails partway
through because of that, re-running the official Sony updater for the model
(or the matching flash through this program) writes a complete firmware image
again and normally recovers the camera.

Newer chip families this program cannot flash at all have no such risk from
this program, for the simple reason that nothing in it ever writes to their
firmware partition: anything it changes there lives only in RAM, or is a
single setting with a saved previous value, covered by the two sections
above.

If a camera's firmware partition is damaged so badly that it no longer boots
and the normal update will not run, that is outside what this program can fix
over USB. For one of the older, flashable chip families, a community-documented
hardware recovery path exists for extreme cases – see
[ma1co/Sony-PMCA-RE issue #760](https://github.com/ma1co/Sony-PMCA-RE/issues/760)
for background; it requires opening the camera and is not something this
program does or guides you through.

## A quick reference

| What happened | Likely cause | What to do |
|---|---|---|
| A tweak or RAM-only test behaves oddly, but nothing seems "stuck" | RAM-only state | Pull the battery for ~10 seconds |
| A setting stays wrong after a restart | A persistent setting was changed | Undo the tweak, or restore the saved backup, then pull the battery |
| The camera got stuck mid-write and now refuses more writes | A temporary write-protection flag, not a defect | Try again after a normal restart; this program's writes already read back and compare every change |
| An update or flash was interrupted | Incomplete firmware write (older, flashable models only) | Re-run the official Sony updater, or the matching flash in this program, to write the firmware completely again |

None of this requires guessing: every write this program makes is logged with
the value it replaces, so the way back is always the same value, read back
from the same place it came from.
