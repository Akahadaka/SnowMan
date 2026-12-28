# Spec 15: Mod versions per profile

Builds on [spec 13](spec-13-snowrunner-mod-manager.md).

## Goal

Every profile decides which version of a mod it uses. By default everything stays up to date. A player
who needs one particular version pins it, and no update moves it, whichever profile the update comes from.

Compare npm: a profile's entry holds the intent (pinned or not, as in `package.json`) and the exact file
in use (as in the lockfile). Unlike npm, an update of an unpinned mod reaches every profile.

## Rules

| What happens | This profile | Other profiles |
|---|---|---|
| **Install** or **Update** (newest version) | Gets it. If pinned here: refused | Unpinned entries on an older version move along. Pinned ones stay |
| **Update all** | Every unpinned mod with an update | As above |
| Choosing an **older** version | Gets it and is pinned, or the next update would undo it | Nothing changes |
| Choosing the **newest** version | The same as Update. If it was pinned here, that ends | As Update |
| Choosing the version **in use** again | Reinstalled. A pin stays | Nothing changes, except that the files are fresh |
| **Pin** / **unpin** | Stays at its version. After unpinning, updates are offered again | Nothing changes |
| **Import** a shared profile | A new profile with exactly the shared versions | Nothing changes |
| **Duplicate** a profile | Same versions, same pins | Nothing changes |
| **Add** a mod that only other profiles have | The newest installed version, not pinned | Nothing changes |

- **The newest version** is mod.io's current file as SnowMan last saw it in the catalogue, or else the
  highest file id on this PC. An update is offered when that is higher than the version in use. A
  release that the author withdrew, so that the current file has a lower id, is not offered; the picker
  shows it.
- **Sharing** always carries the version. The importer's entry is pinned only if the sharer's was. Codes
  without this information import as unpinned. Older versions of SnowMan ignore it.
- **A shared version that is gone from mod.io:** the newest one is used, as before, with a note. If that
  cannot be had either, the newest version on this PC. It is not pinned, because it is not the version
  that the sharer pinned.
- **Uninstalling:** if other profiles have the mod too, SnowMan asks: remove it from this profile, or
  uninstall it everywhere. A pinned version may no longer exist on mod.io, so it must not disappear as a
  side effect of tidying up another profile. SnowMan warns before the last use of a pinned version goes:
  in the picker, when uninstalling, and when deleting a profile.
- **Dependencies:** mod.io lists them per mod, not per version. A missing one is added in its newest
  version, not pinned. One that the profile already has stays as it is, pinned or not. When an update
  moves other profiles too, they also get what it needs. An import adds to its own profile only. A pin
  does not spread to the mods that it needs; pin those too if that matters.
- **The game's own subscriptions.** The game loads its own copy of a mod that the player subscribed to in
  the game, and SnowMan leaves that alone. If the mod is pinned here and the game's copy is another
  version, **Start modded** stops and says so: unsubscribe in the game, or unpin.
- **Local mods** (imported from a file) have no versions, so they cannot be pinned.
- **Options** are carried over whenever an entry changes version, forwards or backwards, by the rules that
  updates already have.
- **An old version may not suit the current game.** SnowMan says so and promises nothing.

## Version picker

In a mod's details: **Other versions…**. Each version shows its number, date, size and changelog, and
whether it is in use, the newest, or already on this PC.

Listing versions needs a mod.io key or sign-in. Without one the picker says so and still offers what
works: versions on this PC, and the newest one if the catalogue knows it (downloads need no key).
Pinning always works.

## Storage

```
state.json
  mods[]             one entry per installed version: key, fileId, folder, version, plan, …
  profiles[].mods[]  key, fileId, pinned, enabled, selected
  discarded[]        folders that are no longer needed but not deleted yet
mods/
  modio-123@456/     version 456 of mod 123 (with -2, -3 … if that folder exists already)
  modio-123/         installed by an earlier SnowMan; stays where it is
  local-…/           as before
```

- **Identity.** `key` names a mod and `fileId` its version. `version` is text by the author: it can be
  empty or repeat, so it is only for display. The save manager (spec 14) should record `key` and `fileId`.
- **Migration moves no files.** Each installed version records its folder. Entries from an earlier
  SnowMan have none, which means the folder named after the key. A profile entry that points to no
  installed version, as all earlier ones do, is pointed to the installed one on loading. Nothing can be
  interrupted halfway, and loading twice gives the same result.
- **Folders are never replaced.** Every download gets a folder of its own, so a failed one costs nothing.
  A version that is on the PC but damaged (files or plan missing) is downloaded again.
- **Unused versions.** A version that no profile uses is deleted. If no profile uses any version of a
  mod, the newest one stays, as mods without a profile do today; so a local mod is never lost this way.
- **Deleting is safe to interrupt.** `state.json` first drops the version and lists its folder in
  `discarded`; then the folder goes. A locked folder or a crash is made good after the next change or
  start. Nothing is deleted while a session is open: the game's folder links to these files.
- **Folders are only deleted by name from that list.** Unknown folders are left alone, so a
  `state.damaged.json` never costs anybody their mods.
- Prepared pak copies (`stash`) are kept per folder instead of per mod.
- Progress and "already being installed" stay per mod: one version of a mod installs at a time.

## Acceptance criteria and tests

- **AC-01 Migration.** A `state.json` and mod folders of the current build load with the same mods,
  options, order and switches; nothing is pinned; a session with them deploys and restores. Loading again
  changes nothing.
- **AC-02 Update.** With the mod in three profiles, one of them pinned, an update from an unpinned one
  moves the other unpinned one and not the pinned one. The pinned one still deploys its old files.
- **AC-03 Pinned here.** Update all skips the mod, it does not count as an update, and installing the
  newest version is refused with a sentence that says why.
- **AC-04 Pin while updating.** Pinning during a download of the newest version keeps the pinned one.
- **AC-05 Choosing a version** changes this profile only and pins an older one. A version that is already
  on the PC is not downloaded again.
- **AC-06 Sharing** round-trips version and pin. Old codes import unpinned. Importing leaves other
  profiles alone, and no text says otherwise.
- **AC-07 Clean-up.** Unused versions go, used ones stay, the last one of a mod stays. A folder that is
  locked is deleted later. Nothing is deleted during a session.
- **AC-08 Uninstalling** from one profile leaves the others alone; everywhere removes every version.
- **AC-09 Options** survive moving between versions where they still exist. A version with program code
  that the previous one did not have is switched off.
- **AC-10 Without a key** the picker explains what is missing and offers what is on the PC.
- **AC-11 UI.** A pinned row says so and offers no update. Pin and picker are reachable by keyboard.
- **AC-12 The game's own copy** of a pinned mod in another version stops the start, with the reason.
- **AC-13 End to end** on a copy of the sandbox library made by the current build.

## Results

The release build ran on a copy of the sandbox: a library of 21 real mods made by the previous build, a
copy of the game with most of its paks as sparse files, and a stand-in `SnowRunner.exe`.

- The old library loaded with the same mods, order and switches, and played and restored.
- With three profiles and one pin, updating moved the other two. Both versions played, with different
  files, and every session was restored byte for byte.
- Codes with and without pins, a version that is gone, the picker without a key, removing from one
  profile, clean-up and uninstalling everywhere did what the rules say.
- A second player without key or catalogue got a pinned version by downloading it from mod.io.

- With a mod.io key, the picker listed 205 versions of the largest mod tested. An older release was
  downloaded, pinned, played, shared, and left alone by **Update all**.

mod.io's file list returns only the current file unless it is asked for `live_and_approved`. The first
build missed that, because it had only been tested without a key.

**Not verified:** the required mods of an update, and a session with the real game.

## Out of scope

- Version ranges, several versions of a mod in one profile, earlier versions of a local mod.
- Choosing a version before a mod is installed: install it, then choose.
