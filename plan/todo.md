# Backlog / Out-of-Scope Ideas

Items captured here were identified during development but deferred.
Review and prioritise at the end of the initial development phase.

---

## Game Discovery

Nothing open. (Steam library folders are scanned since iteration 13.)

## Save Management

- ~~**Start with the game from Epic**~~
  Built in iteration 23, see `plan/spec-23-epic-starter.md`.
  _Raised during Iteration 14._

## mod.io Metadata and Updates

- **Secure mod.io API key handling (temporary client key, then backend proxy)**
  Continue using a low-privilege mod.io key in the client during active
  feature development so browse/search work without blocking iteration speed.

  Before release hardening, move mod.io requests behind a controlled backend
  proxy that stores the real key server-side, enforces rate limits, and
  supports key rotation without shipping new client builds.
  _Raised during Iteration 11._

- **Monitor subscribed mods on app startup and auto-download updates**
  On app open, sync only the authenticated user's subscribed mods (not the full
  game catalog) and compare local installed `file_id/version` against latest
  modfile data from mod.io. Queue and auto-download updates for subscribed mods
  only, with per-mod controls (auto, notify-only, ignore version) and bandwidth
  safeguards.

  Keep this conservative by default: do not install updates that require manual
  patching steps without explicit user confirmation; instead show update-available
  state and required manual actions.
  _Raised during Iteration 09._

- **Subscribe on mod.io when a mod is installed**
  SnowMan places paks in the game's mod.io folder and enables them itself. If the game turns out to
  remove mods that the account is not subscribed to, subscribe through the API (needs sign-in).
  _Raised during Iteration 13._

## Sharing Profiles

- **Update a profile from a newer shared file**
  Importing always makes a new profile, so every update of a friend's profile leaves another copy. Give
  a shared profile an identity and the moment it was shared, both inside the code. If the player already
  has it, offer "Update" first and "Make a new profile" second, show what changes, and warn if the file is
  older than what they have. Codes from before have no identity: offer the profile of the same name.
  If the player changed the profile since, list those changes and offer both "Match the shared profile" and
  "Merge". Merging compares three lists: the one last received (so keep it with the profile), the player's
  and the new one. What only one side changed is taken over, what the sharer removed goes, and the
  sharer wins where both changed the same mod. The player's own mods go before the shared ones, so that the
  shared ones win file conflicts. Say after a merge that co-op needs equal mods, and name the extra ones.
  Build on spec 19, which changes the same dialog and import.
  _Raised after Iteration 23._

- **Backups of the player's profiles, and going back to one**
  Copy the profiles before anything replaces or deletes one, and once a day if they changed. Going back
  to one makes a new profile, so it can do no harm itself. Backups are only lists: mods from mod.io are
  downloaded again, but the files of mods imported by hand must be kept or named as missing.
  Build this before or together with updating, which is the first thing that overwrites a profile.
  _Raised after Iteration 23._

## Logs

- **Tell the player when a mod's log reports a problem**
  After a modded session, look for errors in the logs that mods wrote during it, and say so on the
  mod's row. Needs real logs first, to see how often the marking of lines is wrong.
  _Raised during Iteration 18._
