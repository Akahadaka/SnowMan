# Spec 13 — A working SnowRunner mod manager (r2modman workflow)

Folds the remaining roadmap (iterations 13 "Deployment planner + conflict checks" and 14 "Release
hardening") into one deliverable: a mod manager that works against the real game.

## Goal

Pick a profile, browse, click Install, click **Start modded**. No WinRAR, no reading READMEs, no
manual backups. The game folder is untouched before and after a modded session.

## Why a rewrite of the deploy path was needed (review of iterations 00–12)

| Area | Before | Verified against the real game |
|---|---|---|
| Discovery | Accepts any path containing "snowrunner" | Must check for `initial.pak` on disk, and read Steam library folders |
| Pak location | `en_us/preload/paks/client` only | The current Steam build uses `preload/paks/client` |
| Pak entries | Written as `media/…` | Real names are `[media]\classes\…` (brackets, backslashes) |
| Mod support | One hand-written recipe | About 4,300 mods on mod.io: mostly `.pak` mods, plus about 390 manual ones |
| Restore | Whole-file copy to a relative backup path | Nothing recovers an interrupted session |
| Launch | Spawns the exe and waits for that process | Steam can relaunch the game, so "restore on exit" may fire while it runs |

## Install strategies

The analyser (`src-tauri/src/analyse.rs`) picks a strategy from the archive's contents alone. The
game's own pak index is the reference for where a loose file belongs.

| Strategy | Trigger | What happens on Start modded |
|---|---|---|
| `pakOverlay` | Files that resolve to entries of the game's paks | Merged into `initial.pak`, `shared.pak`, … |
| `modioPak` | `.pak` files that are not game paks | Placed in `.modio/mods/<id>` and enabled in `user_profile.cfg` |
| `wholePak` | A complete replacement `initial.pak` | Only the differing entries are overlaid. Off by default, with a warning |
| `gameDir` | ReShade files and presets | Copied beside `SnowRunner.exe`, removed afterwards |
| `unsupported` | Tools, saves, 3D sources, empty archives | Never deployed; the reason is shown |

Archives with several install roots become options: a base, optional extras (off by default) and
mutually exclusive variants (one chosen by default).

Mods with program code (`.dll`, `.asi`) start switched off, as do complete replacement paks. During
testing Windows Defender reported malware in one published mod's `.asi` file.

## Acceptance criteria

- **AC-01 Discovery** finds Steam (all library folders) and Epic installs, and validates on disk.
- **AC-02 Strategies** The analyser is scored against a hand-labelled corpus of real mods.
- **AC-03 Reversible deploys** Paks are patched by appending, so restoring is a truncate back to the
  original length. After a restore every touched file is byte-identical to before.
- **AC-04 Crash safety** A write-ahead journal is written before the first change. An interrupted
  session is restored on the next start, unless the game is still running or has been updated.
- **AC-05 Conflicts** Mods apply in load order. Where two mods edit the same text file,
  non-overlapping edits are merged against the vanilla file; otherwise the later mod wins. Both are shown.
- **AC-06 Launch** Starts through the store client, waits for the real game process to exit, then restores.
- **AC-07 Profiles** Create, rename, duplicate, delete, export and import.
- **AC-08 Mods** Install (with dependencies), import a local archive or folder, enable, disable,
  reorder, configure, update, update all, uninstall.
- **AC-09 Catalogue** Search, filter, sort and page through mod.io. Works from the cache when offline.
  Credentials: email sign-in or the user's own API key.
- **AC-10 Secrets** The mod.io token is kept in Windows Credential Manager, not in web storage.

## Out of scope

- Linux and macOS, other games, mod authoring.
- Installing saves or third-party executables automatically.

## Measured result

- **Analyser:** scored against 439 hand-labelled manual mods, 403 of them readable. The strategy
  matches for all but 24, and most of those are correct refusals. Of 226 overlay mods, 194 resolve to
  exactly the labelled files and 23 nearly.
- **End to end:** 20 real mods of every strategy were installed, deployed and restored by the release
  build, on a sandbox copy of the game with a stand-in `SnowRunner.exe`. Every game file was
  byte-identical afterwards, also when the app was killed in mid-session or a file was locked at
  the end. Online install, import, profile sharing and closing the window were driven through the UI.
- **Automated:** 96 Rust tests and 72 UI tests.

## Not verified yet

- A session with the real game: that it accepts patched paks, and that it loads and keeps mod.io paks
  that the account is not subscribed to.
- The native file dialogs (importing itself is tested, with zip, rar and 7z).
- Catalogue download and email sign-in against the live mod.io API (both need an API key).
