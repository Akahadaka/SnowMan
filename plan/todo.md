# Backlog / Out-of-Scope Ideas

Items captured here were identified during development but deferred.
Review and prioritise at the end of the initial development phase.

---

## Game Discovery

Nothing open. (Steam library folders are scanned since iteration 13.)

## Save Management

- **Add save file versioning and rollback history**
  Track timestamped versions of backed-up save data so users can inspect and
  restore older save states, not just the most recent backup. This would allow
  safer experimentation with profiles and deployments when mod changes affect
  game progression or save compatibility. Extend this to watch the active save
  directory while the game is running, detect periodic save-file updates
  (roughly every 10 minutes), and keep a rolling version history automatically
  after launch.
  _Raised during Iteration 07._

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

## Logs

- **Tell the player when a mod's log reports a problem**
  After a modded session, look for errors in the logs that mods wrote during it, and say so on the
  mod's row. Needs real logs first, to see how often the marking of lines is wrong.
  _Raised during Iteration 18._
