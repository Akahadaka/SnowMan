# Releasing

An update of `main` does two things:

- **The website** goes live, if something in it changed (`website.yml`).
- **SnowMan is built and released**, if the version in `tauri.conf.json` has no tag yet (`release-on-merge.yml`). The release
  has an installer (`SnowMan_x.y.z_x64-setup.exe`) and a portable version (`SnowMan_x.y.z_x64-portable.zip`). Afterwards the
  website is built again, so that it offers the download, and `develop` gets the next minor version.

## Making a release

**Before the first release that reads SnowMan's own list of mods** (spec 25), the bucket must exist and be filled, and mod.io must
have agreed. Otherwise players without a key see no mods, and somebody else could take the bucket's name. The commands are in
[architecture.md](architecture.md#setting-the-service-up).

1. On GitHub: **Actions** > **Prepare Release Branch** > **Run workflow**, and type the version. This makes
   `release/x.y.z` from `develop`, and gives both that version.
2. The run's summary has a link. Open the pull request to `main` with it, and wait for the checks.
3. Merge with a merge commit, not a squash. With a squash, the next release gets conflicts.
4. The release is there after about half an hour. Install it once and start the game with it.

Between steps 1 and 4, merge nothing into `develop` that changes `.github/workflows`. GitHub refuses a release from a workflow
if those files differ between `main` and `develop`. If it happened, bring the same files to `main`. That starts the release again.

For an urgent fix: branch `hotfix/x.y.z` from `main`, run `node .github/scripts/set-version.mjs x.y.z`, copy `.github/workflows` from
`develop` if it differs, and open a pull request to `main`. After the release, merge `main` into `develop` and keep the
version of `develop`. Without that, the next release gets conflicts.

If a build fails, nothing is published. Repeat it with **Re-run failed jobs**, or merge a fix: the version still has no tag.

## Crash reports

Releases report crashes to the Sentry project `nashwalt/snowman` (EU region), by [spec 28](../../plan/spec-28-crash-reports.md).
The workflow needs the variable `SNOWMAN_SENTRY_DSN` and the secret `SENTRY_AUTH_TOKEN` (an organisation token, scope `org:ci`).

The project has three settings that a new one would need too. Without the second, Sentry adds the player's city to each report,
which it works out from the IP address, and nothing in a report can prevent that.

- `scrubIPAddresses` is on.
- `relayPiiConfig` removes `$user.geo` and `$user.geo.**`.
- `groupingEnhancements` marks `snowman_lib::**` as the app's own code, except `snowman_lib::crash_reports::**` and `backtrace::**`.

`sentry api projects/nashwalt/snowman/` shows them.

- Without the variable, a release has no crash reports, notice or switch for them.
- Without the secret, or if Sentry is down, the release goes on, but its reports have no names of functions. Upload later with
  `sentry debug-file upload` only if you still have that build's `.pdb`.
- To stop all reports at once: in Sentry, **Project Settings** > **Client Keys (DSN)**, and disable the key.
- To try it with your own build: set `SNOWMAN_DATA_DIR` to an empty folder and `SNOWMAN_SENTRY_DSN` to a DSN, and start SnowMan twice.
  The first run only shows the notice.

## Things to know

- Without Windows' WebView2 the portable program does not start. The installer fetches it when it is missing.
- The portable version keeps its data in `%APPDATA%` like the installed one, and does not open `.snowman` files by a double click.
- There is no `.msi`: its uninstaller does not run `installer-hooks.nsh`, so the starter for Epic would stay in the game's folder.
- Neither download is signed, so Windows warns about both.
- To pack both on your own PC: `npm run tauri build` in `app/`, then `.github/scripts/pack-portable.ps1`.

## macOS, later

`publish-release` takes every artifact whose name starts with `bundles-`, so a macOS build is one more job. What it needs first:
the app has to find the game and its processes there, and Apple wants a paid developer account for signing. Without signing,
macOS refuses to open a downloaded program until the player allows it in the settings.
