# Spec 19: Nexus Mods pages and ReShade add-ons

Status: built; a small part of AC-13 (by hand) is open, see [Results](#results). Builds on
[spec 13](spec-13-snowrunner-mod-manager.md) and [spec 15](spec-15-mod-versions.md).

## Goal

A mod that was downloaded from Nexus Mods by hand keeps its connection to its page: the player gets back
to it with one click, a newer download replaces the older one, and friends who import a shared profile
are told where to get it. Mods that are ReShade add-ons install correctly, and SnowMan says so when the
ReShade that they need is missing or is the wrong kind.

## Why not a full Nexus integration

Studied on 2026-12-28 (planning repo, `research/nexus-mods`):

- Nexus has 45 SnowRunner mods, mod.io 4,941. At least 16 of the 45 are on mod.io too.
- Only Premium members can download through the API. Everybody else needs a key from the website for
  every file, so installing, updating and sharing with one click would not work for most players.
- A public app has to be registered with Nexus, and may not ask players for personal API keys.

This spec therefore never contacts Nexus. It needs no key, sign-in or registration. Count the mods again
in 3 to 6 months: 21 of the 45 were added since late September 2026.

## Part A: mods from Nexus

"Imported mod" means one that came from a file or folder on this computer, not from mod.io.

### The page

- **Only imported mods** can have a page. Mods from mod.io have theirs already.
- **Accepted addresses:** `https`, host exactly `nexusmods.com` or `www.nexusmods.com`, no user name or
  port, path `/snowrunner/mods/<number>` or `/games/snowrunner/mods/<number>`. A tab, file number or
  anything else after it is dropped. The number is read as a `u32` above 0 and written back in decimal, so
  every page has one stored form: `https://www.nexusmods.com/snowrunner/mods/<number>`. Anything else is
  refused with a sentence that shows what a right address looks like.
- **One function checks addresses, in Rust,** wherever they come from: typed in, or read from a shared
  code. A shared code is untrusted, and its address becomes a button on somebody else's PC.
- **The page is a note, not an identity.** One page can offer a main file, extras and old versions, so
  two mods may have the same page. SnowMan never replaces a mod because the pages match; it only
  suggests it.
- **No guessing of pages from file names.** Nexus changed how it names downloads, and the names can be edited.

### Importing

After a file or folder has been chosen, a small dialog opens. It takes the place of today's question
"You already have …". For a player who does not use Nexus it is one press of Enter.

| Field | Content |
|---|---|
| Name | The file's name, as today. Not editable |
| **Page on Nexus Mods** (optional) | "Only if you downloaded it from Nexus Mods. You can add it later." |
| **This is** | *A new mod*, or *A new version of* one of the imported mods. Not shown if there are none |

- The dialog is a form. The page field has the focus and **Import** is the main button.
- The list holds the imported mods of the whole library. Those that the active profile does not have say so.
- *This is* starts at *A new mod*. The player has to choose if an imported mod has the same name, or the
  same page as the one entered. Then the untouched default is cleared, that mod is first in the list, and a
  sentence says why: "You already have “X”" or "“X” has the same page", followed by "Is this a new version
  of it, or a different mod?" It is tied to the choice and announced to screen readers.
- A choice that the player has made is never cleared.
- The dialog asks Rust with one command: path and address in; name, stored address or error, and matching
  mods out. Answers that arrive late for an older address are ignored, as in the profile import dialog.

**A new version** takes the place of the old one in every profile that has it: same place in the load
order, same switch, and the options where they still exist. As today, it is added to the active profile if
that does not have it. Beyond the rules for replacing that exist already:

- **What does not install does not replace.** If the new file cannot be installed and the old one could,
  the import is refused with the reason and the old mod stays. The player may no longer have its file.
- **Name.** The mod takes the name of the new file, as that often holds the version. Its key still comes from
  its first file, so names are now compared with names. A name that another imported mod has gets a number.
- **A new mod gets a number also if its key is taken.** Otherwise it would silently replace a mod that
  started with this name and has another one by now.
- **Kept:** the page, unless a new one was given, and the folder number (see below).
- **Settings files.** For a mod with a ReShade add-on (part B) and no shaders, an `.ini` with the same target
  is carried over, or each update would reset what the player tuned in the game. If several parts have
  that target, only within the part with the same id. Other mods get the new file: there the `.ini` is the
  mod.
- A mod from mod.io cannot be replaced by an import.

### Afterwards

- A mod's details show **View on Nexus Mods**, and for imported mods **Add page…** or **Change page…**. That
  opens a small dialog with the same address field and, if there is a page, **Remove page**. The existing text
  prompt does not fit: it stops at 60 characters and cannot show an error.
- SnowMan does not know whether there is an update. It does not pretend to: no *up to date*, no badge.

### Sharing

Everyone in a co-op group needs the same file, so SnowMan has to recognise it. When an archive or pak is
imported, its SHA-256 checksum is kept, and a shared code carries it with the page. Folders have none, nor do
mods imported before this version.

**Which imported mod here is the shared one?** Decided for the whole code at once. Each mod here is used for
one shared mod at most:

1. **The same checksum:** it is the same file. Status *Already installed*.
2. **The same page,** if exactly one shared mod and one mod here are left for that page. Status *Same page,
   maybe another file*. It is used, but it can be another version or an extra from that page, so the result
   lists it with its link and says to compare the file.
3. Otherwise none. Status *To fetch by hand*. If mods with the same page are here, the result names them and
   says to add them to the profile by hand.

A match is added with the sharer's place, switch and options. Program code stays off.

**What the friend sees.** The links are in the preview, before anything is imported:

- Beside a mod with a page: **Get it on Nexus Mods**. Above **Import**: "2 mods have to be fetched by hand. For
  the same order and options, get them first with **Import a file**, then come back to this code. They are
  also added to the profile that is open now; take them out of it afterwards."
- For a shared mod with a page but no checksum, preview and result add: "Enter its page when you import it,
  or SnowMan cannot recognise it."
- After importing without them, the result lists them apart from the failures, with the link and: "Keep the
  code. When you have imported the missing mods, import it again and delete this profile."
- "Ask the other player for the file" is only said about mods without a page.

**What the sharer sees.** The share dialog lists two groups: "Your friends get a link to these" and "Send
these files along".

**Untrusted codes.** For an entry with an `id` of 0 or less, `pinned` is ignored: an imported mod cannot be
pinned, so the player could not undo it. For one with an `id` above 0, `page` and `sha256` are ignored. A `page` or `sha256`
that is not valid counts as absent; the rest of the code still loads.

### Storage

```
state.json   mods[]  page      optional
                     sha256    optional, of the imported file
                     localId   number of the mod's folder in the game, see below
code         mods[]  page, sha256   optional; `id` stays 0, or an older SnowMan would ask mod.io for it
to the UI    page on the preview's mods; a list of mods to fetch by hand, with page, in the import result
```

An older SnowMan ignores the new fields and drops them when it saves. `page` is a field of its own rather
than `profileUrl`, because that one is also written to the record beside a pak in the game's folder
(`game_record`), and how the game treats a foreign address there is unknown.

### Folder numbers of imported paks

An imported `.pak` gets a folder number between 900,000,000 and 999,999,998, computed from its key. Two
mods can get the same one: `truck 196` and `truck 2488` do. Both are then put in one folder, and the
second can overwrite the first one's stored file through a hard link. It is rare, but importing by hand
gets more common with this spec.

The number is now stored as `localId`. On loading and importing, a mod without one gets the computed
number, or the next free one if a mod with another key has it. Mods are numbered in library order, so
nobody's numbers change unless they collide. A new version keeps the number of the mod that it replaces.

## Part B: ReShade add-ons

Add-ons are program code that ReShade loads: `.addon` or `.addon64` files beside `SnowRunner.exe`. Three
of the best mods that only Nexus has are add-ons:

| Mod (Nexus number, version) | Files besides texts | SnowMan 0.2, from reading the code |
|---|---|---|
| Luma DLSS/FSR (53, 0.5.4) | `Luma-SnowRunner.addon`, `Luma/d3dcompiler_47.dll`, `Luma/**/*.hlsl` | Refused |
| 8bit Fix (80, V1.1) | `SnowRunnerBandingFix.addon64`, `SnowRunnerBandingFix.ini` | See below |
| Ultrawide HUD (81, V1.0) | `SnowRunnerUltrawideHUD.addon64`, `SnowRunnerUltrawideHUD.ini` | See below |

The last two install if their name or readme mentions ReShade, but are called a preset. Otherwise they are
refused.

### Recognising and installing

The order in which the analyser decides stays: mod paks and edits of the game's paks first, then loaders
(`dxgi.dll` …), then ReShade files. What is new is in the last group:

- **An `.addon` or `.addon64` file is enough,** whatever the readme says.
- **With shaders** (`.fx`, `.fxh`, `reshade-shaders`) the root folder is found as today.
- **Without shaders** the folder of the add-on is the root: its content goes beside `SnowRunner.exe`,
  folders included. Several such folders are versions to choose from, as with loaders. If files other than
  texts lie outside, a warning says that they were left out.
- **An add-on that ends up anywhere else** than directly beside the program, or is left out because the
  archive is a pak mod or has a loader elsewhere, gets a warning that names it. ReShade would not find it.
- `.addon32` files are left out: the game is a 64-bit program. An archive that has no other add-on, no
  loader and no shaders is refused with that reason, even if it has an `.ini`.
- Add-ons stay off until the player turns them on, like all program code. That rule covers them already.
- Instead of the preset warning: "This is an add-on for ReShade. It needs the ReShade version with full
  add-on support in the game folder."
- The plan format number goes up, so that mods which are already installed are judged again. One that
  was refused becomes installable, and stays off.

### Finding the right ReShade

reshade.me offers two builds. The normal one refuses add-ons and says so only in its log. SnowMan tells
them apart by two texts in the file:

| Text in the DLL | Not ReShade | Normal build | Add-on build |
|---|---|---|---|
| `Searching for add-ons` | no | yes | yes |
| `only limited add-on functionality` | no | yes | no |

Checked with the 64-bit DLLs of ReShade 5.9.2 and 6.9.1, both builds. The word `ReShade` alone proves
nothing: `WalkMode.dll`, part of a mod from mod.io, contains it.

- **Looked at:** `.dll` and `.asi` files directly beside `SnowRunner.exe`, as they would be during the
  session. An enabled mod's file replaces the one in the folder with the same name.
- **Files with a loader's name decide** (`is_loader`), because Windows loads those. Other names count only
  if no loader is ReShade: an unused `ReShade64.dll` must not hide that `dxgi.dll` is the normal build. If
  loaders hold both builds, the answer is *normal build*.
- **The answer** is a field of `AppState`: nothing, or *missing* or *normal build* with the names of the
  enabled mods that have an add-on switched on. It is worked out in Rust from the full plans, as the UI only
  has summaries. The loop that watches Steam's updates (`watch_game`) renews it, so the message goes away
  when the player installs ReShade. It is also worked out when the active profile, its mods or their options
  change, and for the preview. A file is read again only if its size or date changed.
- **Shown** in the message at **Start modded** and in the preview, with a button **Open reshade.me**.
- **The start is not refused:** the mod does nothing then, but breaks nothing, and the texts could change
  in a later ReShade.
- SnowMan does not download or install ReShade.

### The player's own ReShade

During a session with any `.dll`, SnowMan removes `ReShade.ini`, `ReShadePreset.ini` and `ReShade.log`
afterwards if they were not there before: it assumes that ReShade came from a mod. Add-ons make the player's
own ReShade the normal case, and Luma brings a `.dll`. So this clean-up is skipped if the game folder has a
ReShade under a loader's name that no enabled mod replaces. An unused one does not count.

## Acceptance criteria and tests

Tests first, as always. Rust tests unless marked UI.

- **AC-01 Addresses.** The accepted forms, and `/mods/053`, become the stored form. Refused: `http`, other
  hosts (`nexusmods.com.evil.com`, `evilnexusmods.com`), `https://www.nexusmods.com@evil.com/…`, a port,
  other games, no number, `0`, 30 digits, `javascript:`.
- **AC-02 New version under another name** keeps order, switch and options in every profile, and page and
  folder number. The old folder goes. Importing that file once more finds the mod by its new name. A name
  that another mod has gets a number. A file that cannot be installed is refused and changes nothing.
- **AC-03 New mod.** A taken name gets a number. Import 1.0, replace it with 2.0, import 1.0 as a new mod:
  both exist, and 2.0 is untouched. A mod from mod.io cannot be replaced.
- **AC-04 Codes** round-trip page and checksum. Invalid ones, also of the wrong type, are dropped and the rest
  loads. Codes from before load. A new code loads with the fields that SnowMan 0.2 knows, with `id` 0.
- **AC-05 Shared mod already here.** The same checksum matches, with and without a page. The same page
  matches with a note. Two shared mods of one page: with one of them here, the other is still to be fetched;
  with both here, each is matched by its checksum; without checksums, none is picked. One of two matched by
  checksum and an old version of it left over: that one is used for the other, with link and note. A code
  without checksums finds a mod whose page was entered, and says so beforehand. `pinned` has no effect on an
  imported mod, with `id` 0 or below. Program code stays off.
- **AC-06 Folder numbers.** `truck 196` and `truck 2488` get different ones, play together and restore, and
  both stored files stay intact. The numbers survive a restart. A library without the field keeps its
  numbers, also if an older SnowMan saved it in between, unless a mod that it collided with has gone.
- **AC-07 The record** beside an imported pak holds no Nexus address.
- **AC-08 Add-ons.** The file lists above, without any readme, give the right targets, are off, and have the
  new warning. Two add-on folders are a choice. Only `.addon32` is refused, also with an `.ini`. An `.ini`
  outside the add-on's folder is named as left out. A pack with
  `Pack/reshade-shaders`, `Pack/preset.ini` and `Pack/Addons/x.addon64` keeps its shaders and preset and
  warns. So do an add-on beside a pak mod, and a loader and an add-on in separate folders. The existing
  ReShade tests pass unchanged.
- **AC-09 ReShade.** None, normal and add-on build are told apart with small made-up files that hold the
  texts; a file with only the word `ReShade` is none. A normal `dxgi.dll` with an unused add-on build beside
  it is *normal*, also if that one is called `opengl32.dll`. A ReShade from an enabled mod counts, one from a
  disabled mod does not. Turning an add-on on gives the answer at once. Adding the right
  file while SnowMan runs clears the answer.
- **AC-10 Restore.** A session with an add-on, its settings file and its folder leaves the game folder as
  it was. Settings changed in the game are there in the next session, and after a new version of the add-on.
  With the player's own ReShade, a `ReShade.ini` that was made during the session stays. With an unused
  `ReShade64.dll` and a ReShade from a mod, it is removed as today and is back in the next session.
- **AC-11 UI, importing.** Enter accepts the defaults. The choice is required in the two cases above, with the
  reason announced; a choice already made stays. A wrong address is announced. All of it works by keyboard.
- **AC-12 UI, elsewhere.** The page can be added, changed and removed. Preview and result show the three
  statuses and the links, and ask for a file only where there is no page. The ReShade message has its button.
- **AC-13 By hand,** on the sandbox: import the three mods from Nexus, share, fetch and import as a second
  player. With the real game: one add-on with each ReShade build.

## Order of work

Three steps that can be merged one by one:

| Step | Rust | UI |
|---|---|---|
| 1. Folder numbers | `model.rs`, `library.rs`, `app.rs` | |
| 2. Part B | `analyse.rs`, `deploy.rs`, `app.rs`, `model.rs`; new `reshade.rs` | `backend.types.ts`, `launch-readiness.ts`, sidebar, preview dialog, help |
| 3. Part A | `app.rs`, `library.rs`, `model.rs`, `lib.rs`; new `nexus_page.rs` | `backend.types.ts`, new import and page dialogs, mod details; share, profile import and result dialogs; help |

Carrying `.ini` files over to a new version belongs to step 3. The pretend backend, the user guide and the
architecture page are updated with steps 2 and 3. Spec 16 also changes `state.json`, and spec 18 `app.rs`,
`deploy.rs`, `model.rs` and `lib.rs`: whoever merges second rebases.

## Out of scope

- Browsing, downloading, update checks or signing in on Nexus, and `nxm://` links.
- Pages on other sites.
- Fetching what an add-on needs besides ReShade, such as NVIDIA's `nvngx_dlss.dll` for Luma. The readme
  says what; files that the player puts in the game folder stay there.
- Files that an add-on creates itself. They stay in the game folder, as with other program mods today.
- An `AddonPath` in `ReShade.ini` that points elsewhere.
- Versions and pins for imported mods.
- Completing a profile that was imported before all of its mods were there.

## Results

Built in the three steps above. All criteria that can be tested without Nexus and the real game have tests.

- The two texts were checked again with the finished code, on the official DLLs of ReShade 5.9.2 and 6.9.1.
- The dialogs were tried in a browser with the pretend backend, by keyboard: `e2e/fake.mjs` in the planning repo.
- The real app was tried on made-up data, without a session: importing, replacing, changing a page, the warning about
  ReShade when its file changes, and a shared code with and without the mod: `e2e/real.mjs` in the planning repo.
- The warning about ReShade asks the code that settles loaders in a session, as a newer own ReShade stays in place.
- A shared mod with neither page nor checksum can never be recognised. SnowMan says so, instead of advising to import
  the code again.
- Complete sessions ran in the real app with a stand-in for the game (`e2e/session.mjs` in the planning repo): SnowRunner
  Radio from Nexus (put in place, but the stand-in does not run it), a small add-on made for the test, and both
  builds of ReShade 6.9.1. ReShade's log agreed with every
  warning: the normal build skipped the add-on, the full one loaded it. All files were put back.
- That download showed how Nexus names files now (`<name> <mod> <version> <time>Z <code>.zip`). SnowMan leaves the
  technical end out of the mod's name.
- The same sessions with Luma 0.5.4 from Nexus: the normal build of ReShade skipped it, the full one loaded it, also beside
  SnowRunner Radio.
- Luma compiles its shaders into its folder `Luma`. These `.cso` files stay in the game's folder after a session, as
  SnowMan only removes a folder of its own when it is empty. That is so for every mod that makes files. The game's own files
  are all put back.
- **In the real game** (Epic, 2026-12-29, started from SnowMan, with ReShade 6.9.1 with add-on support, Luma 0.5.4,
  SnowRunner Radio 1.4.1 and the GXO Car as a file): Luma upscaled and showed its tab in ReShade, the radio played a station,
  and the truck store offered both GXO Cars and showed one in the garage. The car ran under a folder number of SnowMan's
  own, which mod.io does not know, so `.pak` imports work. Afterwards the game's files and the video settings were as before.
- **Not done (AC-13):** the normal build of ReShade with an add-on in the real game (only with the stand-in), and a
  second player with the mods from Nexus.
  The file lists in the tests are those that Nexus shows for the three mods.
- The advice about files to fetch is above the list of mods in the import dialog, not above its button: below the list
  it was out of sight.

## Still to check by hand

- A mod's address in a browser is `https://www.nexusmods.com/snowrunner/mods/85` (seen 2026-12-29). Search results also
  mention a short form, `nexusmods.com/mods/<text>`. If players get to see that one, accept it as well.
- What is left of AC-13, see above.
