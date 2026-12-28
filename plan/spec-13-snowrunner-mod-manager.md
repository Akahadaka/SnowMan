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

## Follow-up: findings of the first real session (2026-12-27)

The first session with the real game worked: patched paks were accepted and restored. It also showed
what was missing.

Steam started a 3.1 GB game update when SnowMan asked it to start the game. The update replaced 88
files, every patched pak among them. `appmanifest_1465360.acf` announces a waiting update before the
start (`StateFlags` 6 instead of 4) and a running one (`1024`), so SnowMan can see both.

- **AC-11 Options are visible** A mod with options says so in its row, and more clearly until the
  player has chosen or confirmed them. The readme stands beside the options when the window is wide enough, and
  below them otherwise. The readme of an option's own folder is shown with that option. A part whose
  folder is named "must have" or "mandatory" is on by default.
- **AC-12 Identity** The program is `SnowMan.exe`. The window, taskbar, installer, favicon and sidebar
  all show the same icon, which is not a snowman.
- **AC-13 Game updates** When Steam has an update waiting, Start modded is refused and says why. When
  Steam starts updating during a start, the mods are taken out before their files are replaced. When
  the game has changed, SnowMan analyses the mods again without being asked, and restoring keeps
  program libraries that the update replaced. Epic offers no information on waiting updates.
- **AC-14 Sharing** A profile can be shared as a code or as a `.snowman` file, which opens in SnowMan.
  Before anything is downloaded, the player sees what the profile holds. The result has the same mods,
  file versions, options, load order and switches. Differences are reported: mods from the sharer's own
  computer, versions that are gone, and mods with program code, which stay off. No mod.io key is needed.
- **AC-15 Store first** The store is the first game setting. Choosing one looks for the game there and
  fills in the paths. A Mods folder that the game does not use is pointed out.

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
- **Sharing:** a profile of 21 real mods was opened as a `.snowman` file by a second player without key
  or catalogue. Files, versions, order, options and switches were equal, and a modded session with it
  was restored byte for byte. Replacing another version and a deleted version were run as well.
- **Automated:** 111 Rust tests and 82 UI tests.

## Not verified yet

- With the real game: that it loads and keeps mod.io paks that the account is not subscribed to.
- Taking the mods out while Steam is really updating. Tested with a pretend manifest only.
- Double-clicking a `.snowman` file with an installed build. Passing one to the program works.
- The button that opens Steam's downloads.
- The native file dialogs (importing itself is tested, with zip, rar and 7z).
- Catalogue download and email sign-in against the live mod.io API (both need an API key).
