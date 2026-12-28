# Spec 16: Two installations of the game

Status: **design, waiting for Andrew's go-ahead**. No code yet.
Builds on [spec 13](spec-13-snowrunner-mod-manager.md) and on spec 15 (mod versions, PR #14).

## Goal

SnowRunner is installed twice, from Steam and from Epic. SnowMan always says which one it is about to
change, and the player switches between them with one click. Whatever is started, and in whatever order,
both games end up exactly as they were.

With one installation, the player sees nothing new except the name of its store.

## Recommendation

**One SnowMan that knows every installation, works on one at a time, and has a switch** (option A below).
Mods and profiles are shared. Two instances (C) cannot be made safe, because both games share a folder that
each instance would believe to be its own.

## What we know, and what we do not

| Fact | Source |
|---|---|
| Steam keeps mod.io mods in `Documents/My Games/SnowRunner/base/Mods/.modio` | This PC |
| Epic uses the same folder | One Epic player's forum post. Never seen with both installed |
| Game files, `user_profile` (which mods are on) and saves are separate | This PC for Steam; code and players' reports for Epic |
| The login `.modio/authentication.json` is in the shared folder and is written anew when the game starts | File date on this PC. Its contents were not read |
| At first start SnowMan takes the first installation found and does not mention the others | `find_game_on_first_start` |
| Switching by hand works today: Settings, Store. It is easy to miss, and it does the damage described in section 4 | `setStore`, `renew_plan` |
| `game::is_running` looks for any `SnowRunner.exe`. For restoring, that is the safe side: SnowMan waits too long, never too short. For **starting** it is wrong: the other game is taken for the one that SnowMan waits for | `follow_game` |
| The library that lists running programs gives no path for some of them, or a cut one, without an error. Windows has a better function for it (`QueryFullProcessImageNameW`) | `sysinfo` 0.33.1 source |
| The saved store can be wrong: choosing Epic saves that choice even if no Epic game is found, over a Steam folder | `setStore` |
| **Unknown:** does either game remove mods from the shared folder that its own account is not subscribed to? | [Epic test](#the-epic-test) |
| **Unknown:** can both games run at once? | Epic test |
| **Unknown:** does Epic load SnowMan's mods at all? | Epic test |

## Options compared

- **A. One at a time, with a switch.** A list of installations, one of them active. One session at a time.
- **B. Full support for several.** As A, but with a session per installation, both at the same time.
- **C. Two instances.** Each with its own data folder, library and window.

| | A. Switch | B. Several sessions | C. Two instances |
|---|---|---|---|
| **Start** | One window. The store stands above the profile | The same, with two Start buttons and two states | Two windows that look alike, two shortcuts. A `.snowman` file opens in whichever comes first |
| **Shared Mods folder** | One session, one owner | Needs a count of who still uses each mod folder | The second finds the first one's mod folder, takes it for a subscription and does not journal it. The first then deletes it while the second game is running |
| **Crash and recovery** | One journal with full paths. Works whichever installation is active | One journal per installation, plus one for the shared folder, undone in the right order | Only the instance that crashed can repair it. If the player opens the other one, nobody says that a game is still modded |
| **Game update** | Checked for the active one. The other's paks are untouched outside a session | Checked for both | As A, in each |
| **Player starts the other game during a session** | Recognised by its path. Its files are restored when it closes, the shared Mods folder when both are closed | Fully handled | Each sees only a `SnowRunner.exe` and gets it wrong, unless fixed as in A |
| **Mods and downloads** | Once | Once | Twice: disk space, updates, mod.io login, profiles |
| **Save manager** | One list per save folder | As A | Two watchers, two lists |
| **Program changes** | Small to medium | Large | Remove the lock against a second copy (its name is fixed to the app's identifier), separate the file type, the installer and the folder |

B's only gain is playing two modded games at once on one PC. A can grow into B later: the list of
installations is the same. Mod Organizer 2 also has one program that switches between "instances".

Players who really want separate worlds make a profile for each game. SnowMan remembers which one belongs
to which (section 3).

## Design

### 1. Installations

- An installation has an id, store, game folder, profile config file, its way of starting (store or directly), and
  the profile used with it last. The mods folder, smart merge and save backups stay settings of SnowMan.
- `state.json` gets `installations[]` and `activeInstallation`. An existing single setting becomes the
  first entry. If its folder is one that SnowMan finds itself, the store comes from there, not from the old
  setting. In Rust, `settings()` keeps returning the active installation's values
  together with the global ones, so callers and other branches stay as they are.
- SnowMan looks for installations at every start and adds new ones to the list. That changes no game file.
- The profile config file only exists after the game has run once. While it is missing, SnowMan looks for it again at
  every start, switch and session. Until then: "Start the Epic game once without mods first."
- One that is no longer there stays in the list as "Not found" and can be removed from it. Folders chosen by hand can
  be removed too. The installation of an open session cannot.
- First start: one found, it is used, as today. **Several found: SnowMan asks**, on the existing welcome page.
- Names: "Steam", "Epic". If two have the same store, their folder is added.
- A Steam folder without Steam's `appmanifest` next to it is a copy that Steam will not start. It is
  offered as "Other", and started directly.
- Two entries for the same folder become one. Epic lists add-ons as well as the game; the address that starts
  the game must be the game's own.

### 2. What the player sees

- Above the profile in the sidebar: **Game: Steam**. With several installations it is a selector: Steam, Epic.
- The session panel and every question that concerns game files name the store: "Mods are active in the
  Steam game", "Restore the Epic game's files?"
- When a second installation appears, one message: "SnowRunner was also found on Epic. Switch above the
  profile." Not repeated.
- Settings has the same list, with the folders of the selected one below it.
- Switching is not possible while a session is open or not yet restored. The selector then says why.

### 3. Profiles

- Every profile can be used with every installation. The mods are downloaded once.
- Switching the game selects the profile used last with that game. The first time, the current one stays.
- The catalogue, mod.io login and shared profile codes do not depend on the installation.

### 4. Plans for two versions of the game

A plan says where a mod's files go, and is made for one state of the game, recognised by the size and **date** of
`initial.pak`. Two installations never have the same date, so today every switch analyses all mods again. If
the contents really differ, a mod that does not fit one game is switched off **in the profile**, and stays off
after switching back.

- **Now:** a game version is recognised by its content: names, sizes and checksums from the paks' own file lists.
  The result is remembered per installation and only worked out again when `initial.pak` changes (under 3 seconds for the 84 paks here). If Steam and
  Epic have the same content, they share every plan, and nothing else is needed.
- **Only if test 1 shows different contents:** a plan for each installation in the list. Then whether a mod fits, and
  whether the player has agreed to one with program code or a complete pak, is kept per installation and
  not in the profile. A mod that is risky on only one of them stays off there until the player agrees. The mod's
  row and options show the plan for the active installation.
- Without the second part, one case remains: one store updates days before the other. A mod that does not fit the new
  version is then switched off in the profile, with the message there is today.

### 5. Which game is running

`is_running` becomes `running_games`: the path of every `SnowRunner.exe`, compared after resolving links and
upper and lower case. A game counts as **another** one only if its path is certainly that of another installation in
the list. If the path is empty, unreadable or unknown, it counts as the session's own.

What may be put back when:

- **The session's own files** (its paks, its game folder, its `user_profile`) as soon as *its* game is closed.
- **The shared Mods folder** when *no* SnowRunner runs. Until then those steps stay in the journal, which already
  supports a partly finished restore.

| Situation | What SnowMan does |
|---|---|
| Any SnowRunner runs, player presses Start | Refuses and names it: "SnowRunner from Epic is running. Close it first." |
| Waiting for Steam's game, player starts Epic's | Keeps waiting. Says: "The Epic game was started, not the Steam game. The mods are in the Steam game." |
| Steam starts an update while the Epic game runs | Takes the mods out of the Steam game at once, as today; the shared folder later |
| Session's game runs, player starts the other | Nothing, plus a note that the Epic game is running too |
| Session's game closed, the other still runs | Restores the session's game. New phase **Waiting**: "The Steam game is back to normal. SnowMan tidies the Mods folder when the Epic game is closed." |
| SnowMan starts, finds a journal, only the other game runs | The same |
| SnowMan starts, finds a journal, nothing runs | Restores, whichever installation is active |

While Waiting, no new session can start, and closing the window leaves SnowMan running, as in a session.

The session holds its installation from beginning to end: store, path of the game and settings are read once.
Switching takes the same lock as starting, so the two cannot cross. The journal records store and path
too (not only the id, which means nothing if `state.json` was damaged). A journal without them is from an
older SnowMan and is restored as before.

### 6. Updates

- Steam: as today, for the active installation, and for the session's own during a session.
- Epic: the update of a game that is not in a session is harmless. During one, a replaced pak is recognised
  and left alone, as on Steam. Whether Epic announces an update in its manifest is part of the Epic test.

### 7. Save backups

The zips go into a folder per save folder, `backups/saves/epic-<account>/`, and the newest 10 are kept in each.
Today ten sessions with one game would push out all backups of the other. Zips made earlier stay
where they are and are not deleted any more.

### 8. What the save manager (spec 14) needs from this

- Copies already belong to a save folder, so its storage does not change. It watches the save folders of
  **all** installations in the list. The page has its own choice of game, because the active installation cannot
  be switched during a session.
- `playing.json` records the installation. Copies from another save folder get "unknown" mods, not those of the
  session. A game started elsewhere is recognised by its path.
- Going back only works while the game that owns the save folder is closed (Andrew's test: the game reads all
  saves once, after it starts). In the new phase Waiting it can go ahead for the game that has closed.
- "Is the game running" and "30 seconds after it closed" ask about the game that owns the save folder.
- All three ways of starting along pass the game's path (`--background --game-exe "<path>"`), never the store:
  Steam's launch line has it in `%command%`, the starter DLL lies beside it, and Start with Windows finds it
  among the running programs. A background start does not switch the active installation.

## Order of building

1. #13, then spec 15, then this, then spec 14. Spec 15 is built (PR #14) and rewrites the same lists. This
   one is small compared to spec 14, which needs its installations and `running_games`.
2. In this iteration:
   1. **Say which game**: sections 1, 2 and 5. Useful on its own, and could be released first.
   2. **Switch without side effects**: sections 3, 4 (its first part) and 7.

## Acceptance criteria and tests

Rust tests with pretend installations unless noted, written first.

- **AC-01 Migration.** A `state.json` of spec 15 gives one installation with the same paths, profiles and
  mods. Loading it again changes nothing. A Steam folder saved as Epic becomes Steam.
- **AC-02 Finding.** With both installed, both are listed once, also with add-ons in Epic's manifests. A new one is
  added later. An uninstalled one is "Not found". An Epic profile file that appears after the first
  game is found without the player doing anything.
- **AC-03 First start.** With several, none is chosen until the player does. With one, it is used.
- **AC-04 Always named (UI).** The sidebar, session panel, and questions about game files name the store,
  also with one installation. The selector works by keyboard.
- **AC-05 Switching** changes no file of either game or the shared folder, and selects the profile used last with
  that game. It is refused during a session and while a restore is due. Switching at the moment of Start never mixes the two.
- **AC-06 Other game while waiting.** Starting and closing the other game does not end the session. The
  session's game is then still found, followed and restored.
- **AC-07 Both running.** When the session's game closes first, its files are restored while the other runs, and the
  shared folder is not touched. After both have closed, in either order, everything is byte-identical to before.
  Also when SnowMan is killed in between.
- **AC-07b Update.** An update that starts while the other game runs takes the mods out before the files are replaced.
- **AC-08 Unknown path.** A running game whose path is empty, cut off or unknown counts as the session's own.
- **AC-09 Recovery.** With a journal of one installation and the other one active, or with a damaged
  `state.json`, the right files are restored, also from a journal of an older SnowMan.
- **AC-10 Plans.** Same content with different dates: no new analysis after switching. If the second part of
  section 4 is built: switching there and back leaves every profile as it was, with switches and options, and
  no risky mod is installed without the player's consent for that installation.
- **AC-11 Backups.** Fifteen sessions with one game leave the other's backups alone, also with two Steam accounts.
- **AC-12 Wrong copy.** For a copy that Steam does not manage, the game is started directly.
- **AC-13 End to end** in two sandboxes with a stand-in game: every row of the table in section 5.
- **AC-14 Real games.** Andrew plays one modded session on Steam and one on Epic, with a switch between.

## The Epic test

Tests 1 to 5 need no new SnowMan, so they can come **before** building. Only test 1 can change what is built
(section 4), and test 5 whether it is worth building. The Steam version takes
64 GB; expect about the same for Epic, on D: (144 GB free).

Before: finish the save test, close the game and SnowMan. Then run `two-stores-check.ps1` (planning repo,
`feature/16-two-installations`) with `-Backup`: it copies the shared Mods folder, without the login file.
After that, run it with a name at each point below. It only reads, and never opens the login file.
It needs PowerShell 7 (`pwsh`).

| | Do | Question | If the answer is bad |
|---|---|---|---|
| 1 | Install Epic's launcher and the game **on D:**. Run the check (`installed`) | Is it found? Same folder layout, `SnowRunner.exe`, one manifest or several? **Is the content of the paks the same?** | Adjust detection; build the second part of section 4 |
| 2 | Start the Epic game to the main menu, open its mod browser, quit. Check (`epic-played`) | Same Mods folder? Were the 18 mods of the Steam account kept? Which mods does Epic list? | If removed: warn before the first switch. Mods installed by SnowMan have their own files, so they are safe |
| 3 | Start the Steam game to the main menu, quit. Check (`steam-played`) | Are the mods and the login still there? | As 2 |
| 4 | Start both, check (`both`), quit both | Can both run? Does Windows tell both paths? | If they cannot both run, some rows of section 5 cannot occur. The code stays |
| 5 | Start today's SnowMan **with a data folder of its own** (`SNOWMAN_DATA_DIR`, on D:), so that the real profiles are not touched. Settings, Store, Epic. Check the folders it finds. Start modded with one `.pak` mod and one that changes game files. Load a new game, look for both mods, quit | Does Epic load SnowMan's mods? Are its files put back? | A finding for spec 13. Without this, supporting Epic makes no sense |
| 6 | When Epic next has an update: check before (`update-waiting`) and during it (`updating`) | Does the manifest announce it? | Stays as today: no warning on Epic |
| 7 | After building: AC-14, and starting the other game during a session | | |

Afterwards Epic can be uninstalled. The Epic game starts with an empty career; tests 2 to 5 do not touch
the Steam saves or SnowMan's real data.

## Not in this iteration

- Two modded sessions at once (B). Separate mod libraries. Copying saves between stores.
- The Xbox app's version. More than one Windows user playing on one PC.
- Warning about updates of Epic's game, unless test 6 shows that its manifest announces them.
