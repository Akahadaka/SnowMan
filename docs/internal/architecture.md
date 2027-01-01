# Architecture

Tauri 2. All state and file work is in Rust (`app/src-tauri/src`); the Angular UI (`app/src/app`)
shows a snapshot (`AppState`) and sends commands. The contract is `backend.types.ts` and `model.rs`:
change both together. The website is separate, see [website.md](website.md).

| Module | Job |
|---|---|
| `lib.rs` | Tauri commands, one instance only, the window, and when the program ends |
| `app.rs` | Ties the rest together; testable without a window |
| `library.rs` | Settings, profiles, mods, profile codes (`state.json`) |
| `installations.rs` | The list of installations: merging what is found, switching, names |
| `game.rs`, `game_index.rs` | Finds the game, sees Steam's updates of it, and lists what its paks contain |
| `archive.rs` | Unpacks untrusted zip, RAR and 7z files |
| `analyse.rs` | Chooses the install strategy from the files alone |
| `proxy_loaders.rs`, `pe.rs` | Gives loaders of the same name different ones, from what the DLLs offer and the game needs |
| `reshade.rs` | Tells the ReShade that loads add-ons from the one that does not |
| `nexus_page.rs` | Checks the addresses of pages on Nexus Mods |
| `profile_sharing.rs` | The part of `App` that shares, imports, updates and restores profiles |
| `profile_updates.rs` | What a shared profile changes here, what the player changed, and merging the two |
| `profile_copies.rs` | Earlier copies of profiles; decides which stay |
| `shared_imports.rs` | Which imported mod here is the one of a shared profile |
| `option_notes.rs` | Gives each option the readme of its own folder |
| `merge.rs` | Three-way merge against the game's own file |
| `deploy.rs`, `pak.rs` | Prepares, applies and restores a session |
| `logs.rs` | Finds and reads the logs of SnowMan, of mods and of the game |
| `profile_config.rs` | Switches mod.io paks on in the game's own `user_profile.cfg` |
| `save_folder.rs` | Which file belongs to which save slot; checks and labels a save |
| `save_store.rs` | Stores copies of saves, each distinct file once; decides which copies stay |
| `save_manager.rs` | Going back to a copy, and finishing it after a crash |
| `save_list.rs` | What the Saves page shows of each copy |
| `save_watch.rs` | The part of `App` that connects saves with games and sessions |
| `unattended.rs` | When SnowMan without a window may quit; starting with the game or Windows |
| `game_starter.rs`, `starter/starter.rs` | Has the game from Epic start SnowMan: puts the DLL in place, and the DLL itself |
| `data_lock.rs` | Only one SnowMan uses the data folder |
| `telemetry.rs` | Usage data: the switch, the notice, the events, and the thread that sends them |
| `crash_reports.rs` | Crash reports: the panic hook, what a report holds, and the thread that sends it to Sentry |
| `sending_choice.rs` | The file behind each of these two switches |
| `modio.rs`, `catalog.rs`, `secrets.rs` | mod.io, the local catalogue, Windows Credential Manager |
| `published_catalog.rs` | mod.io's answers as SnowMan's own service publishes them, for players without a key |

## How a mod is installed

`analyse.rs` never reads the readme. It resolves each file against the index of the game's paks, then
groups files by the folder they were rooted at. Folders that write the same targets are variants,
folders below another root are optional extras. The strategies are listed in
[spec 13](../../plan/spec-13-snowrunner-mod-manager.md).

Mods with program code are rooted at the folder that holds a loader (`dinput8.dll` and the like). Some
authors put the loader in a folder of its own beside the mod, such as `Without_Spotter/dinput8.dll` next
to `mods/WalkMode.dll`. `find_separate_loader` recognises this by code outside the loader's folder, in
`mods`, `plugins` or `scripts`, or as an `.asi`. The loader is then an option that is on. Code that ends
up in no option is named in the plan's warnings, never dropped silently.

`proxy_loaders.rs` settles loaders of the same name while a session is prepared, by the rules in
[spec 22](../../plan/spec-22-loader-names.md). The plans keep the names that the authors chose.

ReShade add-ons (`.addon`, `.addon64`) are only found by ReShade directly beside the program. Without
shaders, the folder of the add-on is therefore the root. `App::reshade_problem` works out from the plans of
the enabled mods and the game's folder whether the ReShade that the game will load takes add-ons;
`watch_game` renews the answer. The marks in the DLL that tell the two builds apart are in
[spec 19](../../plan/spec-19-nexus-pages-and-reshade-addons.md). Check them against new versions of ReShade with
the ignored test `real_reshade`.

Raise `PLAN_FORMAT` in `app.rs` when plans change. Installed mods are then analysed again at start-up,
so nobody has to reinstall anything.

## Where the mod list comes from

A player needs no mod.io key. The scheduled function `publishCatalogue` (`functions/src/`) holds the owner's key, reads the
list from mod.io every hour and writes it to a public bucket as files: `v1/catalogue.json.gz` to browse, and
`v1/mods/{id}.json.gz` with a mod's record, versions and dependencies. The reasons are in
[spec 25](../../plan/spec-25-modio-catalogue-service.md).

- `Credentials::can_ask_modio` decides. With a sign-in or an own key, `modio.rs` asks mod.io. Without, it answers from
  `published_catalog.rs`, in the same form. Mod files always come from mod.io itself.
- **Never compile a key into SnowMan.** Anybody can read it there, and its 60 requests a minute would be shared by all players.
- Never add a function that passes a player's request on to mod.io, or that sees an email address, a code or a token.
- If the form of the files changes, raise `FORMAT` on both sides and publish it beside the old one, as `v2`: older
  versions of SnowMan go on reading `v1`.

### Setting the service up

Once, by the owner. It needs billing on the project, and nobody else should do it without asking. The bucket must exist
before a release names it, because bucket names are worldwide. Read [Before any deploy](../../functions/README.md#before-any-deploy)
first: a deploy asks for the settings of all functions. In PowerShell:

```powershell
$env:CLOUDSDK_ACTIVE_CONFIG_NAME = 'nashwalt'
$bucket = 'gs://snowrunner-mod-manager-catalogue'
# us-central1 has free traffic. Without soft delete, a removed mod is gone at once.
gcloud storage buckets create $bucket --project=snowrunner-mod-manager --location=us-central1 --uniform-bucket-level-access --soft-delete-duration=0
# Everybody may read a file by its name, but not list them.
gcloud storage buckets add-iam-policy-binding $bucket --member=allUsers --role=roles/storage.legacyObjectReader

npm --prefix functions ci
npx firebase-tools@16.0.1 login
npx firebase-tools@16.0.1 functions:secrets:set MODIO_API_KEY    # asks for the key
npx firebase-tools@16.0.1 deploy --only functions:publishCatalogue
```

The first fill takes six or seven runs, so as many hours. To go on at once, start the job by hand in Cloud Scheduler. Look at the
result with `npx firebase-tools@16.0.1 functions:log --only publishCatalogue`. If a run says that mod.io lists far fewer mods than before and
that is true, put an empty file called `accept-fewer-mods` into the bucket. The next run accepts the list and removes the file.

To replace the key, set the secret again and deploy again.

## How a session stays reversible

1. `prepare` merges all mods in memory. Nothing is changed yet.
2. The journal is written to the data folder: original length and tail hash of each pak, and every
   file that will be added or replaced.
3. Paks are changed by appending new entries and a new central directory. The original bytes stay.
4. Restoring cuts the pak to its original length and checks the tail hash. If the game was updated in
   the meantime, the file is left alone. The same goes for a `.dll`, `.asi` or `.exe` that is no longer
   the one SnowMan wrote. Other loose files are always put back, as the game may write to them.
5. What mods have made in folders that SnowMan added (settings, logs, compiled shaders) moves to `made-by-mods` in the
   data folder, with a folder for each installation, and is copied back at the next start that adds the same folder. The
   kept file is deleted only once the start is complete, so an interruption loses nothing. A file of a mod goes before one
   that was made. A folder with a `.dll`, `.asi` or `.exe` that is not SnowMan's is left as it is, as mods do not make
   those: an update or the player put it there. So is everything in a folder that was there before, and directly beside
   `SnowRunner.exe`, where nobody can tell whose it is. ReShade's own files are the exception: SnowMan knows their
   names, also the numbered ones (`ReShade.log1`, `ReShade2.ini`) that it makes when Epic's overlay loads it as well.
6. The journal is deleted last. If it exists at start-up, the session is restored first.

ReShade makes `ReShade.ini` and other files itself. They are taken out and kept for the next session if ReShade came with
a mod, but stay if the game loads a ReShade of the player's own.

## Two installations

The rules and their reasons are in [spec 16](../../plan/spec-16-two-installations.md). In short:

- `Library::installations` is the truth. `Library::settings` is the view of the active one together with the global
  settings. It is refreshed after each change, and written to `state.json` so that an older SnowMan can read the file.
- A session belongs to one installation from start to end. `App::begin_session` copies its settings into a
  `SessionGame`; nothing in a session asks which installation is active. The journal names the store and folder too.
- `game::running_games` gives the path of every `SnowRunner.exe`. It uses `QueryFullProcessImageNameW`, because the usual
  ways give nothing for a game that runs as administrator. A game counts as *another* one only if its path is certainly in
  another listed installation. `phrase_of` is the one place that makes names for messages ("the Steam game"). Everything else counts as the session's own, which only makes SnowMan wait longer.
- Both stores use the same Mods folder. `deploy::restore` is told what other running games use (`InUse`) and leaves those
  steps in the journal. The session is then in the phase `Waiting`, and `App::finish_waiting` ends it when no SnowRunner
  runs. Every way of ending a session has to lead there, or the phase never ends.
- `App` gets what it knows about the computer through `game::Computer`, so tests never see the real games.

Plans belong to a state of the game. `game_index::version_of` (sizes and dates) is cheap and tells the polling thread that
something changed. `game_index::content_of` (names, sizes and checksums from the directories of the paks) is what plans
are stamped with. Steam and Epic have the same content, so switching analyses nothing again. While a pak cannot be opened,
no existing plan is replaced, because an incomplete look could switch mods off. A mod installed then is stamped
`incomplete` and analysed again once every pak can be read.

Save backups go to `backups/saves/<store>-<account>`, 10 in each.

## Copies of saves

The design and its reasons are in [spec 14](../../plan/spec-14-save-manager.md). In short:

- `App::watch_saves` runs in a thread of its own and calls `look_after_saves` every 2 seconds. It compares sizes and times,
  waits until a slot has been quiet for 3 seconds, and copies it. Copies made by themselves must be whole; the one
  made before going back is taken as it is.
- "Go back" means a save, "restore" means the game's own files. Keep the words apart, in code and in the UI.
- **The game reads its saves once, about 45 seconds after it starts.** Swapping files under a running game does nothing, and
  the game overwrites them. So `save_manager::go_back` only runs when the game is closed, the session is over and 30
  seconds have passed for the store's upload.
- `going-back.json` is the journal of a swap. If it exists, the game of that save folder is not started and that slot is not
  copied until `recover` has finished. At start-up it comes before the mod session is recovered. One that cannot be parsed
  is renamed to `going-back.damaged.json`. A swap that can never be finished is ended by the player, with
  `give_up_going_back`.
- `removed.json` lists the map files that a swap removed. Steam downloads those again right before the game starts, so
  they are removed once more when the game appears, if they have any contents that going back has replaced since the game
  ran last. Each entry holds the hash of the `CompleteSave` that lacks the file. Beside any other one, the file came with its own save and stays.
- Locks are taken in the order `files`, `saves.work`, `board`. `board` is what the UI is shown, and is only held briefly.
- `user_profile` is never written by the save manager: the session owns it.

## The window, and when the program ends

Closing the window destroys it, but `App` goes on while a game runs, a session is open or saves are being copied or put
back. An interrupted swap keeps it open for a minute at most, because it is tried again at the next start.
`quit_when_done` asks `Unattended::may_quit` every few seconds. A second start opens the window of the first.

`SnowMan.exe --background` starts without a window and gives up after 10 minutes without a game. `--stay`, used for
starting with Windows, never gives up. The Steam launch option runs through `cmd`, so that the game also starts
when SnowMan was removed.

`data_lock.rs` holds `snowman.lock` in the data folder for the life of the process. The single-instance plugin does not see
a SnowMan that runs as administrator, and two of them would delete each other's stored files.

The file `start-with-windows` in the data folder holds the player's wish. The setup runs the old uninstaller during an
update, which removes the entry in Windows, so SnowMan writes it again at its next start.

## Starting with the game from Epic

The design and its reasons are in [spec 23](../../plan/spec-23-epic-starter.md). In short:

- `build.rs` compiles `starter/starter.rs` into a `version.dll`, and `game_starter.rs` contains the result. It is not part of the
  crate, so `cargo fmt` and Clippy do not look at it: run `rustfmt --edition 2021 starter/starter.rs`.
- Whether the switch is on is read from the disk. A starter is recognised by its export `SnowManStarter`, so that name must
  never change. Any other `version.dll` is left alone.
- **The DLL runs inside the game.** Loading a library or starting a program in `DllMain` can hang the game, and so can holding
  a lock while loading one.
- `App::require_closed` guards every change of these files. `App::edit_installation` takes the starter out when a folder is no longer
  listed as a game from Epic, because no switch would show it any more. Every change of an installation's store or folder,
  and its removal, has to go through it.
- During a modded session a mod can have the place of `version.dll`. The text file beside it then tells that the switch is on.
- The uninstaller runs `SnowMan.exe --remove-starters`, which needs neither a window nor the data lock.

## Finding the game

`game::detect` lists every installation it finds, and checks the files on disk before it does.

- **Steam**: all library folders in `libraryfolders.vdf`.
- **Epic's new launcher**: the installed programs of Windows (`Uninstall` in the registry). It
  writes an `EpicAppId` there, `namespace:item:app`, next to `InstallLocation`. So far it was only seen to do so
  for the user (HKCU); the entries for the whole PC (HKLM) are read as a precaution.
- **Epic's old launcher**: the `.item` files in `ProgramData/Epic/EpicGamesLauncher/Data/Manifests`. The new
  one no longer writes them.

A folder that both launchers know is listed once. The new launcher also keeps an `installations.jsonl`, which
is not used: it is undocumented and gets several lines per installation. The Epic id becomes part of the address
that starts the game, so an entry whose id has anything but letters and digits is skipped.

Epic's launcher syncs `user_profile.dat` with the saves. Switching mods on changes that file right before the
start, so the launcher asks which saves to use, seen at both of two modded starts. When the game closes, it uploads
the file about three seconds before SnowMan puts the mod list back, so the cloud keeps the list of the session.

## Updates of the game

`game::update_state` reads `StateFlags` in Steam's `appmanifest_1465360.acf`: 2 is a waiting update,
1024 a running one. Either blocks Start modded. A thread polls it for the UI, and renews the plans of
all mods once any pak has changed, all stayed the same for two polls and none is being written. It
waits while a session is open.

While a modded session waits for the game to start, two polls in a row that find a running update end
the session and restore. That is safe while Steam downloads, because Steam replaces the files last and
restoring leaves replaced paks alone.

## Logs

`logs.rs` lists `snowman.log`, the logs at and below the folder of `SnowRunner.exe`, and the game's own in
`Documents/My Games/SnowRunner/base/logs`. A mod's log in a folder that SnowMan has added goes to `made-by-mods` with that
folder after a session, so the list looks there too. `ReShade.log` is removed, so restoring first copies it to
`reshade-logs` in the data folder, with a folder for each installation. The list covers one installation: that of the
open session, or else the active one.

The UI names a log by its path, but `App::log_path` only accepts paths that are in a fresh list. Keep it
that way: otherwise the UI could read any file. The page asks for the list every three seconds, and reads
the log again only if its size or date has changed. All installed versions of a mod count as one owner of
a log.

## Versions of a mod

The library holds one `LibraryMod` per installed version, identified by `key` and `file_id`; `version` is
only text for people. A profile's entry names the version it uses and whether that is pinned. The rules are
in [spec 15](../../plan/spec-15-mod-versions.md). `Library::put_mod` adds an installed version, and
`Library::place` gives it to profiles by these rules, through `Reach`:

- `Reach::Update`: the newest version, for all unpinned entries on an older one.
- `Reach::Only`: one profile, and whether to pin, unpin or leave it. Used by the picker, imports,
  dependencies, and adding a mod to a profile.

`LibraryMod.folder` is the folder in `mods/`. A new version always gets a new one, and older libraries
keep `mods/<key>`. A version that no profile uses is taken out of `state.json` and its folder listed in
`discarded`. `App::clean_up` deletes only what is on that list, holds the `files` lock and does
nothing during a session, because the game folder can hold hard links to these files.

## Usage data

The design and its reasons are in [spec 26](../../plan/spec-26-usage-analytics.md). In short:

- `telemetry.rs` owns everything. The rest calls `Telemetry::note`, which never waits: it takes one short lock, never held
  during a request or while a file is written. So it may be called while `files` or `saves.work` is held.
- `usage.json` holds the switch, the numbers of the notice that was shown and answered, and the random id. A file that cannot
  be read means **off**, and only the player's use of the switch replaces it. That is why switching off empties the file if it
  cannot be replaced.
- Whether the notice was shown in an earlier run is read once at the start. Until then events are dropped.
- `isSending` in the state means that this run may send and the switch is on. The notice chooses its text by it.
- An event is noted where the final result is known, never in a command, and a refusal is never noted. The error itself decides,
  not what else goes on: `REFUSALS` in `app.rs`, `modio::is_gone`, `modio::NO_KEY`, `save_manager::STARTED_AGAIN` and
  `NotDeployed`. A new kind of refusal belongs in one of them.
- To send something new: add it to `Event`, to `functions/tests/events.json`, to the relay, to the list in Settings and to the
  privacy page, and raise `NOTICE`.
- The address comes from `SNOWMAN_USAGE_URL` at build time. With `SNOWMAN_DATA_DIR` set, that of the build does not count, and the
  variable is read at the start instead. Tests use a pretend relay on 127.0.0.1 (`telemetry_tests.rs`).
  They cannot reach mod.io either: a test that tries stops in `modio::reach`.

## Imported mods

A mod from a file has `modio_id` 0. Its `key` comes from the name of its first file and never changes; its `name` is
that of the newest file. `local_id` is the number of its folder in the game's Mods folder, given once and different for
every mod. `page` is its page on Nexus Mods, a note for the player: it identifies nothing, SnowMan never opens it by
itself, and the record for the game leaves it out. `sha256` is the checksum of the imported file.

`App::import_local` adds a file as a new mod or in the place of another imported one. `finish_install` refuses a file that
cannot be installed if the old one could: the player may no longer have that. It also takes over the `.ini` files of
ReShade add-ons.

## Shared profiles

A code is `SNOWMAN1:` and the compressed `SharedProfile`; a `.snowman` file holds the same text. Each
mod carries its mod.io file id, and the options are written out. A file id of 0 comes from an older
code and means the newest file. `pinned` is missing in older codes, which means not pinned. Downloads by file id are public, so neither key nor catalogue is
needed. `inspect_profile` compares a code with the library without downloading anything.

Imported mods have the `id` 0 in a code, with `page` and `sha256`. `shared_imports.rs` finds them here, for the whole code
at once: first by checksum, then by page if that leaves no doubt. Codes come from strangers, so `SharedMod::clean`
drops every page and checksum that is not valid. The page becomes a button.

### Updating one

The rules and their reasons are in [spec 27](../../plan/spec-27-update-shared-profiles.md). In short:

- `share_id` in a code is the id of the profile that was shared first, and stays the same when others share it on. Use
  `Profile::share_id()`, because the field is empty for a profile that was made here.
- `Profile::received` is the list as it was imported last, with what this profile got for each mod. The difference between
  the two is not the player's doing. `profile_updates.rs` compares by field, and has no side effects.
- `App::fill_profile` does the work for a new profile, an update and a restored copy. It puts each mod at the end, so the
  player's own come first after a merge. Mods to take out go last, in `Library::finish_import`.
- Never ask `install_one_modio` for the version that the profile uses: that is how a repair is requested, and downloads
  it again.
- `App::edit` notes when a profile's mods were changed, and copies the profile before if it is time. Every change of the
  library goes through it, so there is no other place to think of.
- `Profile::sent` holds what was shared from here, which is how one's own file is recognised. `find_base` picks what a
  code is compared with, from `sent` and `received`, by the code's `history`.
- `App::begin_filling` marks a profile while its mods are fetched. `App::edit` then refuses changes to it from other
  threads.
- `inspect_profile` changes the library in one case: a newer code without news becomes the received list.
- Code that changes a profile's mods without the player asking has to change `received`, `received_before` and
  `sent` as well. See `follow` in
  `library.rs` and `follow_restored` in `profile_sharing.rs`.
- `state()` leaves `received` and `sent` out: the UI gets the outcome of the comparison from `inspect_profile`.

## Start

`create_main_window` in `lib.rs` creates the window with the background of the Windows theme, so it is
never white while WebView2 loads. Its colours must equal `base-100` in `tailwind.config.js`. Then
`index.html` paints the splash screen, and `AppComponent` removes it once there is a state or an error.

## Icon

`src/assets/snowman-logo.svg` is the only source. After changing it, run
`npx tauri icon src/assets/snowman-logo.svg` in `app` and delete the `android` and `ios` folders.

## Working on it

```sh
cd app
npm start                  # UI only, at :1420, with a pretend backend: ?fake=setup|empty|broken|running|unrestored|update|updating|shared|back|two|choose|waiting|copies|untidy|recovering|stuck|foreign|reshade
npx tauri dev              # the real app
npm test && npm run lint && npm run format:check
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
```

- Set `SNOWMAN_DATA_DIR` to use a separate data folder and separate credentials. **Do this for every
  manual test**, together with a copy of the game folder.
- Score the analyser against a folder of real mods with the ignored test `corpus_score`
  (`analyse_tests.rs` explains the inputs).
- Development builds read the mod list from `SNOWMAN_CATALOGUE_URL` instead, if it is set: a folder with `catalogue.json.gz` and
  `mods/`, served on this computer.
