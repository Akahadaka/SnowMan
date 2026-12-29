# Spec 14: Save manager

Status: **approved by Andrew on 2026-12-28**. Tested in the real game on 2026-12-27: a save can only be put back
while the game is closed (see [the test](#the-test-and-its-result)). It builds on
[spec 16](spec-16-two-installations.md), so "the game" below is always the one that owns the save folder.

## Goal

A bug throws your truck into the air. ALT+TAB to SnowMan, pick the save from before it happened, click
**Go back to this save**, and quit the game in any way you like, ALT+F4 included. SnowMan puts the save
back and starts the game again if you want. The same list helps when a mod has broken a save.

For that, the good save must have been copied *before* the disaster, because the game keeps only the
latest one. So SnowMan copies every save the game makes, as it is made.

## What we know, and what we do not

| Fact | Source |
|---|---|
| A slot is `CompleteSave[N]` plus every map file with the prefix `N_`. The first slot has no number. Four slots; normal, hard and New Game+ look the same on disk | This PC, public save tools |
| `CommonSslSave`, `user_profile`, `user_settings`, `achievements` and others belong to all slots | This PC, Steam guide |
| Trucks and cargo left on a map are in the map files, money and progress in `CompleteSave`. The two must come from the same moment | Public save tools |
| One save rewrites about 5 to 8 files: 0.3 MB for a new game, 0.5 to 2 MB for an advanced one | This PC |
| Map files hardly compress; `CompleteSave` shrinks to a tenth. `fog` and `sts` files start with their unpacked length | This PC |
| File times cannot be trusted: Steam's download gave saves from 2022 and 2024 the same date in 2026. The save's own `saveTime` is the PC's clock without daylight saving, not UTC | This PC |
| Steam uploads changed files when the game closes, including files that another program put there | This PC (`cloud_log.txt`, `remotecache.vdf`) |
| Autosaves come at irregular times, about 30 to 120 seconds apart | SnowRunner-Tool |
| Removing a mod can remove its trucks from the save | Players' reports |
| The game reads all saves once, about 45 seconds after it starts, and then works from memory. A file swapped at the main menu is ignored and later overwritten | Test |
| A save that is put back while the game is closed is loaded at the next start, and Steam uploads it without a question | Test |
| Steam downloads a map file again if it was removed while the game was closed. This happens just before the game starts | Test |
| Epic uses the same files with the ending `.dat`. An unused slot there has a `CompleteSave` without a player's profile in it | This PC |
| The game copes with a map file that Steam lists but that is not there | Test |
| Steam does not list a file that the game had deleted and that was put back. The game may then not see it | Test; effect unknown |

## Designs compared

| | A. Zip everything every 10 minutes | B. Copy each save, store each distinct file once | C. Keep differences between files |
|---|---|---|---|
| Space for 100 saves | 3 GB | 30 to 200 MB | Less than B |
| Is the last good save there? | Only by luck: up to 10 minutes are lost | Yes, every save the game made | Yes |
| Going back to one slot | Unpack and pick files | Put back the files that differ | Rebuild files from a chain; one bad link breaks all later ones |
| Effort | Small | Medium | Large |

**B.** C would save space, but the map files would have to be unpacked and compared, and a damaged link would
cost many saves. Space is not the problem that B leaves open.

## Design

### 1. Copying

- While SnowMan is open it looks every 2 seconds at the save folders of **all** installations in the list,
  asking each file for its size and time. It does this in modded and vanilla sessions, and when the game was started without SnowMan.
- When something has changed and then stayed the same for 3 seconds, the changed slot is copied. Then the
  files are compared again; if they moved meanwhile, the copy is thrown away and repeated.
- A copy made by itself must be whole. `CompleteSave[N]` must be readable JSON with its own name as the
  root key, and changed `fog` and `sts` files must unpack to the length they state.
- If names and hashes equal a stored copy, no new one is made. Only the mark "in the game's folder now" moves.
- One copy = one slot at one moment, with all its map files. Files shared by all slots are not copied here;
  the existing zip has them (section 6).
- A slot without a player's profile is not in use, and is not copied.
- Slots that are not stored yet are copied on start-up and before each start of the game. A failed copy
  never prevents playing: SnowMan names the slot that has no fresh copy.
- Closing the window does not stop SnowMan while the game runs, a mod session is open, or files are being
  copied or put back. It carries on without a window and quits when all of that is finished. Opening
  SnowMan again brings the window back.
- If another Steam account's save folder is newer than the one in the settings, SnowMan says that saves of
  that account are not being copied.
- A new setting, **Keep copies of my saves**, on by default. When it is off, the Saves page says so.

### 2. Storage

```
<data>/saves/
  files/ab/ab12…      each distinct file once, compressed, named by its SHA-256
  copies/<id>.json    one small list per copy
  playing.json        what was really started: with or without mods, the profile, the mods and versions
  now.json            which copy each slot was last seen to equal
  going-back.json     exists only while files are being swapped
  removed.json        map files that Steam may bring back (section 4)
```

A copy records its save folder, slot, the game's `saveId` (each new career gets another one), when it was
made, the names and hashes, why it was made, the name you gave it, what the player needs to recognise it
(map, rank, money, distance driven, difficulty), the copy that the slot had before it, and the mods from
`playing.json`. That file names the save folder, so a save of another game, or of one that was started without
SnowMan, gets "unknown" mods. The save folder is known by its account (`steam-<id>`), so that it is still the
same after the store was moved to another drive.

Files are written first and the list last, both atomically. Clean-up never runs during a copy or while
going back, and deletes no stored file if any list cannot be read.

### 3. Going back

In code this is `go_back`, because `restore` already means putting the game's own files back.

1. If the game runs, SnowMan remembers the choice and says: "Quit the game now, in any way you like. SnowMan
   then goes back to 16:44." Whatever the game still saves does no harm: it is kept as a copy too. The
   choice can be cancelled, and ends when SnowMan is closed. It continues when the game has closed, the
   mods are restored and another 30 seconds have passed, so that Steam has finished uploading. If the game
   starts again meanwhile, nothing is done and SnowMan says so. Another store's game may keep running.
2. Read all files of the chosen copy and check their hashes. If one is damaged, stop.
3. Copy the slot exactly as it is ("Before going back"), also if it is unreadable, incomplete or empty: that
   is when going back matters most. Read this copy back and check it. If that fails, stop.
4. Check that the game still does not run. Prepare the new files next to the save folder (same drive, outside the folder Steam watches). Check that
   every file to be replaced or removed can be. Compare the slot with step 3; if something wrote meanwhile,
   start again at step 3, at most three times.
5. Write `going-back.json`. Move the files into place one by one, skipping those that are already right.
   Remove map files that the chosen copy does not have.
6. Read everything back and compare. Delete `going-back.json`. Say "Done", with the buttons **Start modded**
   and **Start vanilla**.

Up to step 5, stopping means that nothing has changed.

| What goes wrong | What happens |
|---|---|
| A file becomes locked halfway | Try again for 2 seconds, then put everything back from step 3's copy. If that fails too, keep trying and say: do not start the game yet. The player can end it with **Leave it as it is…**; the slot is then stored as "Possibly mixed" |
| SnowMan or the PC stops halfway | On the next start, before anything else, step 3's copy is put back, unless all files were in place already. If the game is running, only after it has closed. Until then no game is started and the slot is not copied |
| Something writes during the swap | A file is then neither old nor new. Nothing is put back; the slot is stored as "Possibly mixed" and SnowMan says so |
| Steam asks about cloud files at the next start | It did not in the test. SnowMan says beforehand: choose the files on this PC |

`user_profile.cfg` is never written.

### 4. Map files that Steam brings back

If the chosen copy is from before you first visited a map, that map's files are removed. Steam downloads
them again at the next start, with trucks in them that the older save does not know.

- SnowMan remembers the names and hashes of the files it removed (`removed.json`). When the game's process
  appears, any of them that is back with exactly the removed contents is removed again. In the test there
  were 44 seconds between Steam's download and the game reading its saves.
- An entry is dropped once the game has written that file itself, or when you go back to a copy that has it.
  The same if the slot holds a save that SnowMan has neither put there nor seen the game make, for
  example after choosing the files of the cloud: the map can belong to that save.
- This works only while SnowMan runs when the game starts. Otherwise the page says that the map may show
  its newer state.
- Files that Steam no longer lists (a deleted slot, mud tracks) are put back like any other. Whether the
  game then sees them must be checked in the real game (AC-13). If not, the way out is to write them
  through Steam's own interface.

### 5. Mods

- The list shows a line wherever the mods changed: "Better Truck added, Old Crane removed". The save below
  the line is the last one from before that change.
- Before going back, the copy's mods are compared with those active now:
  - Off now: "This save used Old Crane, which is off. Its trucks can disappear."
  - Added or updated since: "Better Truck was added after this save and is still active. If it broke your
    save, switch it off before you start again."
- SnowMan does not switch mods by itself.

### 6. What is kept

Counted per slot and career, in days on which that slot was played:

| Copies | Kept |
|---|---|
| Named by you | Always |
| The newest 100 | All of them, 1 to 3 hours of play |
| Older | One per 10 minutes for 7 days of play, then the last of each day for 60 days |
| The last one before each of the 10 latest changes of mods | Whatever their age |
| The newest "Before going back" | Whatever its age |

Above 2 GB the 10-minute copies go first, then the daily ones, then the older part of the newest 100. The
newest 20, the last two rows and named copies are never deleted. Copying stops when the drive has less
than 500 MB free, and SnowMan says so.

The zip that SnowMan makes before Start modded stays as it is, with its own setting. It also holds the
shared files, and it can be used without SnowMan.

### 7. The page

A new page **Saves** in the sidebar, usable during a session.

- With several games, a choice of game. It does not change which one is active, so it works in a session too.
- One tab per slot that is in use or has copies. It opens on the slot played last.
- Newest first, by day: time and how long ago, map, rank, money, and the difference in money and distance
  with the save before it.
- The copy that matches the slot is marked **In the game's folder now**. Every other row has the button
  **Go back to this save**, and a menu with "Name and keep" and "Delete".
- After going back, the copies that the slot does not come from are marked **Undone** and greyed out. They can
  still be used.
- At the top: "Copying is on. Last copy: 16:47" and **Keep the last save**, which names and keeps it. While
  the game runs it adds: "To keep this exact moment, go to the main menu first, so that the game saves."
- Where SnowMan was closed or copying was off while you played, the list says that saves in between were
  not copied.
- The question before going back: "Slot 2 goes back to 16:44 (Black River, $2,750). The last 3 minutes are
  undone. They are kept as a copy, so you can change your mind."
- While the game runs it adds: "Quit the game now, in any way you like." The waiting is shown in the
  sidebar on every page, with a Cancel button.
- Afterwards: "Done. If the save is still broken, go back to the next older one."

Map names come from the game's own language file; unknown maps, such as those of mods, show their code.

### 8. Running whenever the game runs

SnowMan started by hand works as described above. For players who start the game elsewhere, it can start
without a window (`SnowMan.exe --background`), copy the saves, and quit after the game. It is the same
program, so there are never two that change files. Nothing runs while nobody plays, unless the player
chooses the last option. All are off by default; the Saves page and Settings offer the one that fits.

| Option | For | How | Known weakness |
|---|---|---|---|
| **Steam launch option** | Steam, offered first | The player pastes one line, which SnowMan shows with a Copy button, into the game's properties | The line runs through `cmd`, so that the game also starts when SnowMan was moved or removed |
| **Start with Windows** | Anyone, offered last | Waits without a window for the game | One more program that always runs |
| **Starter in the game folder** | Epic, later | A small DLL beside `SnowRunner.exe` that only starts SnowMan | See below |

- Such a session copies saves but has no mods: those must be in place before the game starts.
- SnowMan finds out by itself which game runs, so a background start is told nothing and does not switch the
  active installation. It never opens a window by itself. One without a game to follow gives up after 10
  minutes, unless it was started with Windows.
- The uninstaller removes the entry for starting with Windows. An update keeps the choice.
- **The DLL is not in this iteration.** It needs checks in the real game first: which file name the game accepts, that
  ReShade still works, and what Windows Defender says. Until then Epic players have Start with Windows.

## Where it goes in the code

| New file | Job |
|---|---|
| `save_folder.rs` | Which file belongs to which slot; checking and labelling |
| `save_store.rs` | Storing, listing, cleaning up |
| `save_manager.rs` | Watching, going back, recovering |
| `save_watch.rs` | The part of `App` that connects them with games and sessions |
| `unattended.rs` | When SnowMan without a window may quit; starting with the game |
| `saves-page.component`, `save-copy-row.component`, `saves.store.ts` | The page |

- One new lock, `saves`, is held for a whole copy, clean-up or going-back. It is taken after `files`, never
  before it. Going back checks after taking it that the game is closed; `begin_session` holds it until the
  phase is Starting, also for vanilla.
- Order at start-up: finish `going-back.json`, recover the mod session, then start watching.
- `begin_session` writes `playing.json`, because the active profile can change during a session.
- The list is not part of `AppState`, which is sent on every change. The page asks for it with `list_saves`, and
  again after each `saves-changed`. That event carries what every page shows: whether SnowMan is going back.
  Other commands: `saves_status`, `copy_last_save`, `go_back_to_save`, `cancel_going_back`, `give_up_going_back`, `name_save_copy`,
  `delete_save_copy`, `dismiss_save_notice`, `auto_start`, `start_with_windows`.

## Acceptance criteria and tests

Rust tests with a pretend save folder unless noted, written first.

- **AC-01 Slots.** Files go to the right slot, for `.cfg` and `.dat`. `CompleteSave3 - Copy.cfg` is no slot.
- **AC-02 Copying.** A save written in several steps gives one copy, never a mixed one. An unreadable
  `CompleteSave`, a cut-off map file, or new times with the same contents give none.
- **AC-03 Space.** A second copy with one changed file adds one stored file.
- **AC-04 Going back.** The slot is then byte-identical to the copy. Extra map files are gone. Other slots
  and shared files are untouched. It also works from a damaged and from a deleted slot.
- **AC-05 Undo.** Going back to "Before going back" gives the exact earlier state, damage included.
- **AC-06 Failures.** With a locked file, a damaged stored file, or a stop after every single step, the slot
  ends up completely old or completely new, as long as the game does not write meanwhile. A save by the
  game during the preparation is not lost. Nothing is recovered under a running game.
- **AC-07 Sessions.** Chosen during a session, going back waits until the game has closed and its files are
  restored, and `user_profile` is left alone. What the game saves while quitting is kept as a copy. Cancelling
  changes nothing.
- **AC-08 Keeping.** After 500 saves of 2 MB, last week's daily copies and those before a change of mods are
  still there. No file that a copy needs is ever removed.
- **AC-09 Mods.** Copies carry the mods that were deployed, also after SnowMan was restarted during the
  session. Both warnings of section 5 appear.
- **AC-10 Accounts.** Copies of one save folder are never offered for another. With Steam and Epic, both are
  copied, and going back for one works while the other runs.
- **AC-11 Page (UI tests).** Lists, marks, asks before going back, and works while a session is open.
- **AC-12 Background.** Without a window, SnowMan quits after the game has closed and its last work is done,
  not before. A second start opens the window of the first. The Steam line starts the game also when
  SnowMan is missing (checked by hand).
- **AC-13 Real game.** Andrew repeats the test with SnowMan: once with a map visited only after the chosen
  copy, and once with a slot deleted in the game. Once with Steam, once with Epic.
- **AC-14 Steam's downloads.** A removed map file that returns with the same contents is removed again at the
  start of the game; one with other contents is not.

## The test and its result

Done by Andrew on 2026-12-27 with Steam and slot 2, using `save-swap-test.ps1` (planning repo,
`feature/14-save-manager`). The slot was put back afterwards.

| Step | Result |
|---|---|
| Swapped at the main menu, then Load Game | The game loaded the broken state and wrote it over the swapped files |
| Swapped with the game closed, then started | The game loaded the good save. Steam uploaded the replaced files, without a question |
| Two map files that the good save did not have | Steam downloaded them again one second after its check at the start |
| Files read | After the swap at the menu the game did not try to read the 21 removed files (Steam logs failed reads). At its next start it did, 44 seconds in |

Because the game itself holds the saves in memory, writing through Steam's own interface would not make
a swap at the main menu work either.

## Not in this iteration

- Starting mods from Steam's own Play button. A tray icon.
- The starter DLL for Epic (section 8).
- Moving a save to another slot, sharing saves, going back for the shared files.
- Co-op: what going back does for a guest is unknown.
- Detecting the main menu. Hotkeys.
