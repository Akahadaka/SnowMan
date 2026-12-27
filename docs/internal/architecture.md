# Architecture

Tauri 2. All state and file work is in Rust (`app/src-tauri/src`); the Angular UI (`app/src/app`)
shows a snapshot (`AppState`) and sends commands. The contract is `backend.types.ts` and `model.rs`:
change both together.

| Module | Job |
|---|---|
| `lib.rs` | Tauri commands, one instance only, no exit during a modded session |
| `app.rs` | Ties the rest together; testable without a window |
| `library.rs` | Settings, profiles, mods, profile codes (`state.json`) |
| `game.rs`, `game_index.rs` | Finds the game and lists what its paks contain |
| `archive.rs` | Unpacks untrusted zip, RAR and 7z files |
| `analyse.rs` | Chooses the install strategy from the files alone |
| `merge.rs` | Three-way merge against the game's own file |
| `deploy.rs`, `pak.rs` | Prepares, applies and restores a session |
| `profile_config.rs` | Switches mod.io paks on in the game's own `user_profile.cfg` |
| `modio.rs`, `catalog.rs`, `secrets.rs` | mod.io, the local catalogue, Windows Credential Manager |

## How a mod is installed

`analyse.rs` never reads the readme. It resolves each file against the index of the game's paks, then
groups files by the folder they were rooted at. Folders that write the same targets are variants,
folders below another root are optional extras. The strategies are listed in
[spec 13](../../plan/spec-13-snowrunner-mod-manager.md).

## How a session stays reversible

1. `prepare` merges all mods in memory. Nothing is changed yet.
2. The journal is written to the data folder: original length and tail hash of each pak, and every
   file that will be added or replaced.
3. Paks are changed by appending new entries and a new central directory. The original bytes stay.
4. Restoring cuts the pak to its original length and checks the tail hash. If the game was updated in
   the meantime, the file is left alone.
5. The journal is deleted last. If it exists at start-up, the session is restored first.

## Working on it

```sh
cd app
npm start                  # UI only, at :1420, with a pretend backend: ?fake=setup|empty|broken|running|unrestored
npx tauri dev              # the real app
npm test && npm run lint && npm run format:check
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
```

- Set `SNOWMAN_DATA_DIR` to use a separate data folder and separate credentials. **Do this for every
  manual test**, together with a copy of the game folder.
- Score the analyser against a folder of real mods with the ignored test `corpus_score`
  (`analyse_tests.rs` explains the inputs).
- Set `MODIO_API_KEY` at build time to include a key. The release workflow takes it from the
  repository secret of the same name.
