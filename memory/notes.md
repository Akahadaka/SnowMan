# Working Notes

Use this file for short-lived planning notes, reminders, and decisions that are not yet ready for formal docs.

## Scratchpad
- Iteration 00 branch: feature/00-hello-world-bootstrap
- Iteration 00 commit: 505ccd1
- Iteration 01 branch: feature/01-app-shell
- Iteration 02 branch: feature/02-typed-tauri-bridge
- Iteration 03 branch: feature/03-settings-persistence-foundation
- Iteration 04 branch: feature/04-game-discovery-architecture
- Iteration 05 branch: feature/05-profiles-crud
- Iteration 06 branch: feature/06-safety-engine-dry-run
- Iteration 07 branch: feature/07-controlled-deploy-launch-restore
- Iteration 08 branch: feature/07-controlled-deploy-launch-restore (spec-08-profile-create-and-launch-flow, merged with PR #8)
- Iteration 09 branch: feature/09-local-mod-import-metadata
- Iteration 10 branch: feature/10-guided-onboarding-flow
- Iteration 11 branch: feature/11-modio-catalog-browse-search
- Iteration 12 branch: feature/12-modio-auth-install
- Iteration 13 branch: feature/13-snowrunner-mod-manager
- Iteration 14 branch: feature/14-save-manager (built; AC-13 with the real games is open)
- Iteration 15 branch: feature/15-mod-versions (on top of 13)
- Iteration 17 branch: feature/17-splash-screen
- Iteration 16 branch: feature/16-two-installations (built; AC-14 with the real games is open)
- Iteration 18 branch: feature/18-log-reader
- Iteration 23 branch: feature/23-epic-starter (on top of 14; AC-08 and AC-09, by hand and with the real game, are open)
- Iteration 24 branch: feature/24-website
- Iteration 25 branch: feature/25-modio-catalogue-service (on top of 26 and 24)
- Iteration 26 branch: feature/26-usage-analytics (on top of 24 and 25; AC-09, after the first deploy, is open)
- Iteration 27 branch: feature/27-update-shared-profiles (holds feat/date-in-shared-file-name)
- Iteration 28 branch: feature/28-crash-reports

## Decision Log
- Use `npm` as frontend package manager for V1 baseline.
- Use Vitest for frontend tests in Iteration 00.
- Keep app source in `app/` and planning/docs at repo root.
- Use a persistent sidebar shell with placeholder routed pages for the first app navigation skeleton.
- Use a typed settings model + pure persistence helpers before adding game-path discovery logic.
- Build discovery as a game-provider architecture: SnowRunner implementation first, but generic contracts from day one.
- Make profiles and persisted game paths game-aware (`gameId` namespacing) to support multi-game expansion.
- Safety dry-run should be pure and deterministic: report risks before deploy, no file I/O in Iteration 06.
- Controlled deploy/launch/restore should compose dry-run results and remain pure until file I/O lands.
- Local mod import keeps file-system walking injectable (pure unit tests) — existsChecker and file list are injected, not real I/O.
- Iteration 10 (guided onboarding): store/game selection done via wizard (game-select → store-select → discovery-loading → profiles). `onboardingComplete` flag in AppSettings gates startup routing. Settings page simplified to show read-only game/store context + "Change game / store" link. Mods page redesigned with Installed/Online tabs + Update-all. Do NOT add FormsModule to standalone component @Component({ imports }) unless the template actually uses ngModel — importing it triggers Angular JIT PlatformLocation error in Vitest.
- Iteration 13: all state and file work moved to Rust; the Angular side only shows snapshots. Reason: crash recovery has to work without the UI.
- Iteration 13: paks are patched by appending, never rewritten. Reason: they are up to 25 GB, and restoring is then a truncate.
- Iteration 13: the analyser decides from files, not from readmes. Reason: of about 440 labelled mods, the file paths decide nearly all of them and the readmes disagree with their own archives.
- Walk Mode fix: a loader in a folder of its own is an option, not part of the mod's base. Reason: Spotter and other loaders can do its work, and switching it off must not need any file work by the player.
- Iteration 22: a loader is renamed only if the game, its functions and the author's own texts all agree. Reason: functions alone would turn the Ultimate ASI Loader into `version.dll`, with which the game from Steam crashes.
- Iteration 13: new pak entries carry a current date (the game's own say 1980), so that the game can tell its cached copy is stale.

- Iteration 13: shared profiles name the exact mod.io file. Reason: co-op needs equal versions. (Importing no longer replaces other versions, see iteration 15.)
- Iteration 13: "SnowMan" stands for Snow[Runner] Mod Man[ager]. The icon is a gear with a snowflake, not a snowman.
- Iteration 19: no Nexus Mods integration, only a link to the page of an imported mod. Reason: 45 mods, and only Premium members can download through the API. Study in the planning repo, `research/nexus-mods`.
- Iteration 19: a page never identifies a mod, and only a checksum proves that two players have the same file. Reason: one page can offer several files, and Nexus lets authors rename them.
- Iteration 19: a missing or wrong ReShade is a warning, not a refusal. Reason: the add-on then does nothing but breaks nothing, and the texts that tell the builds apart could change.
- Iteration 19: the game loads a mod.io `.pak` without a subscription (GXO Car on Epic). Open: whether it also loads an imported one, whose folder number mod.io does not know.
- Epic's new launcher: its games are found through the installed programs of Windows, not `installations.jsonl`. Reason: that file is undocumented and only ever appended to. Entries for the whole PC (HKLM) are read too, but were never seen.
- Iteration 15: each profile has its own version of a mod. Updates reach every profile, except where the mod is pinned; sharing carries the version, and the pin only if the sharer pinned it. Reason: the owner's decision, with npm as the example.
- Iteration 15: choosing the newest version in the picker ends a pin. Reason: "pinned at the newest" would silently go stale; whoever wants that can pin it with one more click.
- Iteration 15: migration moves no files, and a version's folder is never replaced in place. Reason: nothing can then be interrupted halfway.
- Iteration 15: a pinned mod whose copy in the game's own subscriptions is another version blocks the start. Reason: the game loads its own copy, so the pin would be broken silently.
- Iteration 14: a save is only put back while the game is closed. Reason: tested in the real game, which reads its saves once at start-up and writes over anything swapped later.
- Iteration 14: SnowMan runs without a window only while there is something to do; starting with Windows is an option, never the default. Reason: the owner's decision, players do not want another program that always runs.
- Iteration 18: the UI may only read logs that the backend lists. Reason: a command that reads any path would hand every file of the player to a flaw in the UI.
- Iteration 18: once a log has ten "not found" or "missing" lines that differ only in numbers, only the first is marked. Reason: CargoStrap writes about 200 of them in a quarter of an hour of normal play, which hid the one line that mattered.
- Iteration 23: a `version.dll` in the game's folder starts SnowMan with the game from Epic. Reason: Epic has no launch options that can start another program, and a program that always runs is not wanted.
- Iteration 23: SnowMan's starter leaves a folder that is no longer listed as a game from Epic (removed, other store, other folder), and the change is refused if the starter cannot go. Reason: otherwise it would stay for good, with no switch to turn it off.
- Iteration 23: the starter holds no lock while it loads Windows' `version.dll`. Reason: a test showed that the game hangs if another library asks for a version while Windows loads it.
- Iteration 24: the user guide lives in `website/src/content/docs/docs/`, not in `docs/`. Reason: Starlight expects its pages there, and a second copy would drift.
- Iteration 24: deploying is a job of its own that runs no npm code of the website. Reason: building runs hundreds of packages, and none of them should have the right to deploy.
- Iteration 24: the live site and the releases follow `main`. Reason: the owner's decision, so that the documentation matches the released version.
- Iteration 24: the licence is GPL-3.0 (the owner's decision), with an extra permission for UnRAR in the README. Reason: UnRAR may not be used to make a RAR archiver, a restriction that the GPL does not allow. Without the permission nobody else could pass SnowMan on.
- Iteration 24: releases have no `.msi`. Reason: its uninstaller does not run `installer-hooks.nsh`, which takes the Epic starter out of the game's folder.
- Iteration 24: the release workflow does not open the pull request to `main` itself. Reason: GitHub runs no checks for a pull request that a workflow opened, and this repository does not allow it.
- Iteration 25: a scheduled function publishes the mod list as files, and nothing forwards requests to mod.io. Reason: the owner's key gets 60 requests a minute for everybody together, and one first refresh takes 50.
- Iteration 25: a Firebase function rather than a GitHub Action. Reason: the owner's decision; it needs billing.
- Iteration 25: everybody downloads the whole list, without deltas. Reason: it is 0.7 MB, and what mod.io removes must not live on in old deltas.
- Iteration 26: usage data is on by default, with a notice, and nothing is sent in the run that shows it first. Reason: the owner's decision. It was made knowing that EU rules ask for consent first.
- Iteration 26: the app sends to a relay of ours, not to Google. Reason: Google's secret must not be in a program whose code is public.
- Iteration 26: the switch has a file and a command of its own. Reason: settings are locked during a session, and off always has to work.
- Iteration 26: a damaged `usage.json` means off. Reason: it may have said so.
- Iteration 26: WebView2 calls a page visible while its window is minimised, so the program and not the page decides when the notice counts as shown.
- Iteration 27: importing a newer code updates the profile, and the player chooses between matching and merging. Matching is the default. Reason: co-op needs equal mods, and a merge is only equal once the others have it too.
- Iteration 27: an unpinned version is never the player's own change. Reason: it moves whenever another profile is updated, so every import would ask about something that nobody decided.
- Iteration 27: a profile of the same name is offered but not chosen. Reason: everybody's first profile is called "Default".
- Iteration 27: restoring a copy always makes a new profile. Reason: going back can then never destroy anything itself.
- Iteration 27: codes carry the times of the versions they were made from (`history`). Reason: without a common version, a profile that goes back and forth between friends loses changes, and nobody is told.
- Iteration 28: crash reports have a switch of their own, on by default, with the notice first. Reason: the owner's decision.
- Iteration 28: whoever turned usage data off starts with crash reports off. Reason: the privacy page promised that off stays off.
- Iteration 28: SnowMan builds the report itself and does not use Sentry's client. Reason: the client sends the path of every loaded library, which can hold the user's name, and cannot describe source maps.
- Iteration 28: the text of an error is never sent. Reason: SnowMan's errors name files and mods. The place in the code is enough to find most faults.

## Backlog
- Out-of-scope ideas are tracked in `plan/todo.md`. Add to it as they arise; review and prioritise at the end of the initial development phase.

## Risks / Follow-ups
- Environment: some terminals may not have Node/NPM on PATH even when repository scripts assume it.
- The first session with the real game worked (2026-12-27). A Steam update came in between; see the follow-up in spec 13.
- Epic: every modded start seems to raise its "Cloud sync conflict" question (seen twice on 2026-12-28), because `user_profile.dat` is synced. Players have to choose the local saves. Spec 16 only explains it at the start; preventing it is open.
- Iteration 16: `e2e/run.sh` in the planning repo's `feature/16-two-installations` plays every case of two games against the real SnowMan, with a stand-in game. Needs no store and takes about 5 minutes.
- Iteration 14: `sandbox-background.sh` in the planning repo's `feature/14-save-manager` runs the real program without a window against a stand-in game: it waits, copies, refuses a cut-off save and quits.
- Iteration 14: when the Steam launch option starts SnowMan, Steam may count it as part of the game and show the game as running until SnowMan is closed. Not checked yet. If so, SnowMan has to be started outside Steam's process tree.
- Files that mods make in folders that SnowMan added go to `made-by-mods` in the data folder and come back at the next start. Found with Luma (Nexus 53), which compiles about 20 shaders. A folder with a library that is not SnowMan's is left alone, so a mod that unpacks a DLL of its own still leaves its files in the game.
- mod.io lists only a mod's current file unless `platform_status=live_and_approved` is sent. Without the `X-Modio-Platform` header it lists console files too.
- mod.io's email sign-in needs an API key (401 error_ref 11000 without it), and so does the catalogue. Downloads do not. A user's own key passes the first check of the email sign-in (tested with an invalid address); a real code was not tried.
- Iteration 25: mod.io's permission to republish its list is still to be asked (message in spec 25). Its terms allow it to end access without notice.
