# Spec 23: SnowMan starts with the game from Epic

Status: **built**. AC-08 is open. AC-09 passed on 2026-12-28 up to the title screen: no career was loaded, so the game made no save. Builds on [spec 14](spec-14-save-manager.md), section 8.

## Goal

A player who starts the game from Epic gets copies of the saves too, without a program that always runs. One switch
puts a small file into the game's folder, which starts SnowMan without a window whenever the game starts.

## What we know

Tested with the real Epic game on 2026-12-28 (`starter-dll` in the planning repo, `feature/14-save-manager`).

| Fact | Source |
|---|---|
| Epic has no launch options that can start another program, as Steam does | Epic's launcher |
| `SnowRunner.exe` loads `version.dll` at its start, and has none in its folder | Its import table |
| With a `version.dll` of ours the game reaches its title screen. SnowMan started with it, and quit 15 s after the game | Test |
| ReShade 6.9.1 as `dxgi.dll` works beside it | Test |
| Windows Defender finds nothing in it. It is not signed, so other programs may be stricter | Test |
| Epic's game does not run without the launcher: started directly it ends after 15 to 20 s, also without the DLL | Test |

## Design

- **The DLL** (`starter/starter.rs`) passes all 17 functions of `version.dll` on to the one in Windows' own system folder.
  In `SnowRunner.exe` it starts the program named in `snowman-starter.txt` beside it, with `--background`, and does nothing
  else. It does so in a thread, because Windows forbids starting programs while it loads a DLL. If the text or the
  program is missing, the game starts as usual.
- It holds no lock while it loads the original: another library may ask for a version while Windows loads it, and the game
  would then hang.
- **Building:** `build.rs` compiles it with the same compiler into one file without dependencies, and SnowMan contains
  it. There is nothing extra to install, sign or ship.
- **Recognising it:** the DLL exports `SnowManStarter`. Any other `version.dll` is somebody else's, and is never replaced
  or deleted by the switch. SnowMan says so instead.
- **The switch** is off by default, one for each installation from Epic, under **Copy saves whenever you play**. What is on
  is read from the disk, not stored. While a mod has the place of `version.dll`, the text file says whether it is on.
- While that game runs or has a mod session, the switch is refused. If it runs, the message is "Close the game first."
- **Leaving the list:** if an installation is removed, or gets another store or folder, SnowMan first removes the starter from the
  old folder, because no switch would show it any more. If that is not possible, for example because the game runs, the
  change is refused.
- **Renewing:** at its start SnowMan replaces an older starter of its own, and corrects the path if the program it names no longer
  exists. Not while the game runs or a session is open.
- **Mods:** a mod may bring a `version.dll`, or a loader that is moved to that name (spec 22). The starter then counts as absent: the
  mod's file replaces it for the session, and restoring puts it back. SnowMan runs during such a session anyway.
- **Uninstalling** SnowMan removes its starters, but not one that starts another SnowMan that still exists. An update keeps them.
- SnowMan starts the game itself: the starter then starts a second SnowMan, which finds the first and ends. No window opens.
- For Steam nothing changes: it has the launch option, and `version.dll` was never tried there.

## Acceptance criteria and tests

- **AC-01** The built DLL has all functions of Windows' `version.dll`, and `SnowManStarter`. A program that uses `version.dll` gets
  the right answers through it (test with a real process). It does not hang if another library asks at the same time.
- **AC-02** A program called `SnowRunner.exe` starts the named program once, with `--background`. One with another name does not. A
  missing text or program does no harm.
- **AC-03** The switch puts two files in and takes exactly these out. A foreign `version.dll` is never touched. They
  also go when the installation is removed, or gets another store or folder.
- **AC-04** Refused while the game runs or during its session. A game folder that cannot be written gives a clear message.
- **AC-05** Renewing: an older starter and a dead path are corrected, a living path of another SnowMan is left alone.
- **AC-06** A modded session with a mod that brings `version.dll`, and one whose loader is moved: the mod works, and the starter is there again
  after restoring, also after a crash.
- **AC-07** The page shows the switch only for games from Epic, with the reason if it cannot be used.
- **AC-08** Uninstalling removes the starters, an update does not (checked by hand).
- **AC-09** In the real Epic game: switched on in SnowMan, started from Epic's launcher, saves are copied, SnowMan quits after the game.

## Not in this iteration

- A starter for Steam. Starting mods from Epic's own Play button.

## The test in the real game

Done on 2026-12-28 with the release build, a data folder of its own, and the game started through Epic's launcher. The
starter was put in and taken out with the switch in Settings. In between, its text was pointed at a small program that
sets the data folder and starts the same SnowMan, because Epic does not pass that on.

| Step | Result |
|---|---|
| Switched on | `version.dll` and `snowman-starter.txt` are in the folder, nothing else |
| Game started from Epic | Title screen, running for 80 s. SnowMan runs without a visible window |
| Game closed | SnowMan quit after 16 s. The `CompleteSave` files are unchanged |
| Switched off | The folder has the same files as before |
