# Spec 16: Two installations of the game

Status: **built** (2026-12-28). Open: AC-14 and Epic tests 6 and 7.
Builds on [spec 13](spec-13-snowrunner-mod-manager.md), on spec 15 (mod versions, PR #14) and on the fix that finds
Epic's games with its new launcher (PR #20).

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
| Epic uses the same folder. Starting either game keeps the other's 18 mods | Epic test |
| Game files, `user_profile` (which mods are on) and saves are separate | Epic test |
| The login `.modio/authentication.json` is in the shared folder. Each game writes it anew when it starts, so the last one started owns it | File dates in the Epic test. Its contents were not read |
| **All 84 paks have the same contents** on Steam and Epic; only the dates differ | Epic test |
| **Both games can run at once** | Epic test |
| **Epic's new launcher leaves nothing in `ProgramData`**, so SnowMan did not find its games at all before PR #20. It registers them among Windows' installed programs, with folder and start address | Epic test, launcher 0.139 |
| At first start SnowMan takes the first installation found and does not mention the others | `find_game_on_first_start` |
| Switching by hand works today: Settings, Store. It is easy to miss, and it does the damage described in section 4 | `setStore`, `renew_plan` |
| `game::is_running` looks for any `SnowRunner.exe`. For restoring, that is the safe side: SnowMan waits too long, never too short. For **starting** it is wrong: the other game is taken for the one that SnowMan waits for | `follow_game` |
| If Steam runs as administrator, so does its game. The usual ways to ask for its path then give nothing, without an error. `QueryFullProcessImageNameW` gives it | Epic test: this PC is such a case. `sysinfo` 0.33.1 source |
| The saved store can be wrong: choosing Epic saves that choice even if no Epic game is found, over a Steam folder | `setStore` |
| **Unknown:** does a game remove the other's mods once its mod browser is opened? | [Epic test](#the-epic-test) |
| Epic loads SnowMan's mods, those in `initial.pak` and those with their own `.pak` | Epic test, with PR #20 |
| **Epic asks about a "Cloud sync conflict" at a modded start**, because SnowMan has just changed the synced `user_profile.dat` | Epic test, seen twice |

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
- Names: "the Steam game", "the Epic game". If two have the same store, their folder is added. A copy without a store is
  "the game in" its folder.
- A Steam folder without Steam's `appmanifest` next to it is a copy that Steam will not start. It is
  offered as "Other", and started directly.
- A copy that SnowMan did not find itself can be given another folder, for when it was moved. It keeps its settings.
- Epic games are found in two places: the old launcher's manifests in `ProgramData`, and the new launcher's entries
  among the installed programs (`Uninstall\EpicGames-*`, `InstallLocation` and `EpicAppId`, for the user and for the PC).
  The start address is made from the id, as today.
  Both are built (PR #20).
- Two entries for the same folder become one. The old launcher may list add-ons as well as the game; the start
  address must be the game's own.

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

A game version is recognised by its content instead: names, sizes and checksums from the paks' own file lists.
The result is remembered per installation and only worked out again when a pak changes (under 3 seconds
for the 84 paks here). Steam and Epic have the same content, so they share every plan.

One case remains: one store updates days before the other. A mod that does not fit the new version is then
switched off in the profile, with the message there is today. A plan for each installation would avoid that, but
needs separate consent for risky mods, and is not worth it for a few days.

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

**Epic's cloud question.** Epic keeps `user_profile.dat` in its cloud. SnowMan switches the mods on in that file just
before the start, so Epic finds a file that differs from the cloud's and asks which to keep. "Use local saves" is right,
unless the player has played on another PC since: then it would replace newer saves. SnowMan cannot answer for the
player, but says so while it waits: "If Epic reports a cloud sync conflict, choose 'Use local saves', unless you
have played on another PC since." Only if the session really changes that file.

Epic uploads about 3 seconds after the game closes, before SnowMan has restored the file. The cloud then probably keeps
the session's list of mods (not checked). Avoiding the question altogether is left for later.

### 6. Updates

- Steam: as today, for the active installation, and for the session's own during a session.
- Epic: the update of a game that is not in a session is harmless. During one, a replaced pak is recognised
  and left alone, as on Steam.
- The new launcher's `installations.jsonl` has the fields `complete` and `pendingVersion`; they were seen during the
  installation. If a real update shows them too (test 6), SnowMan can warn as it does for Steam. The file is
  undocumented, so it is only ever a hint, and never used to find the game.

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
   2. **Switch without side effects**: sections 3, 4 and 7.

## Acceptance criteria and tests

Rust tests with pretend installations unless noted, written first.

- **AC-01 Migration.** A `state.json` of spec 15 gives one installation with the same paths, profiles and
  mods. Loading it again changes nothing. A Steam folder saved as Epic becomes Steam.
- **AC-02 Finding.** With both installed, both are listed once, with Epic's old launcher, its new one, or both, and
  also with add-ons in the manifests. A new one is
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
- **AC-07c Cloud question.** A modded start through Epic says what to choose. Steam, an unmodded start, and a session that
  leaves the profile file alone do not.
- **AC-08 Unknown path.** A running game whose path is empty, cut off or unknown counts as the session's own.
- **AC-09 Recovery.** With a journal of one installation and the other one active, or with a damaged
  `state.json`, the right files are restored, also from a journal of an older SnowMan.
- **AC-10 Plans.** Same content with different dates: no new analysis after switching, and no profile changes.
- **AC-11 Backups.** Fifteen sessions with one game leave the other's backups alone, also with two Steam accounts.
- **AC-12 Wrong copy.** For a copy that Steam does not manage, the game is started directly.
- **AC-13 End to end** in two sandboxes with a stand-in game: every row of the table in section 5.
- **AC-14 Real games.** Andrew plays one modded session on Steam and one on Epic, with a switch between.

## The Epic test

Run on 2026-12-28 with Epic's new launcher 0.139 and game version 44.1, by script, up to the main menu. No save was loaded.
Scripts in the planning repo, `feature/16-two-installations`; reports in `D:\Temp\snowman-two-stores`.

| | Question | Answer |
|---|---|---|
| 1 | Is it found? Is the layout known, and the content the same? | **Not found** before PR #20. Layout known (`en_us`). 84 of 84 paks the same |
| 2, 3 | Same Mods folder? Does starting one game remove mods? | Same folder. All 18 mods kept after starting either. The login is rewritten each time |
| 4 | Can both run? Can their paths be told? | Yes. Yes, but only with `QueryFullProcessImageNameW` |
| 5 | Does Epic load SnowMan's mods, and are its files put back? | **Yes**, with the build of PR #20, started through Epic's launcher: a mod in `initial.pak` and one with its own `.pak` both work, and all files were put back. Epic asks about a cloud sync conflict, see section 5 |
| 6 | Is an update announced? | **Open** until Epic has one. The fields for it exist |
| 7 | Does opening the mod browser in one game remove the other's mods? | **Open.** Mods installed by SnowMan have their own files, so they are safe either way |
| 8 | AC-14, and starting the other game during a session | With pretend games: every case in section 5 passes (AC-13, `e2e/run.sh` in the planning repo). With the real games: **open** |

## Not in this iteration

- Two modded sessions at once (B). Separate mod libraries. Copying saves between stores.
- The Xbox app's version. More than one Windows user playing on one PC.
- Warning about updates of Epic's game, unless test 6 shows that the launcher announces them.
- Preventing Epic's cloud question instead of explaining it.
- A plan per installation for games with different contents (section 4).
