# Spec 26: Usage data

Status: **built, not deployed**. Until the owner has done the steps below, nothing is sent and no notice shows. Open: AC-09. Builds on specs [13](spec-13-snowrunner-mod-manager.md), [14](spec-14-save-manager.md),
[16](spec-16-two-installations.md) and [24](spec-24-website.md).

## Goal

The owner learns who uses SnowMan, where, and how, through Google Analytics. Players are told about it, and can switch it off.

## Questions that the data has to answer

| Question | Answered by |
|---|---|
| How many people use SnowMan, and how often? Which versions? | `app_opened` with `start_mode` `window` |
| Where are they? | country of the Windows region setting |
| Steam, Epic or both? How many mods? | `app_opened` |
| Do mods install without trouble, and from where? | `mod_installed` |
| Of the starts from SnowMan, how many are with mods, and does SnowMan manage to start the game? | `game_started` |
| Is the save manager used, and does it work? | `save_restored` |
| Which part of SnowMan fails most? | `problem_met`, and `outcome` of the others |

An event that answers none of these is not sent. Starts from Steam or Epic, and starts where the store does nothing, are not seen.

## Decisions of the owner (2026-12-28)

- **On by default, with a notice** that has an off button. Nothing is sent during the session in which it is first shown. The
  owner chose this knowing that EU rules ask for consent first, and that Quebec's privacy act may want the most private
  default. Google Analytics' terms also ask for consent where the law requires it. Players can be minors; SnowMan cannot tell.
- **Country**: yes, from the Windows region setting. Nothing finer.
- **Relay**: a Firebase function. It needs billing, which only the owner can link.

Not asked, but planned: Google's tag on the website loads only after the visitor accepts.

## Design

### When the app may send

1. SnowMan knows the relay's address. It comes from `SNOWMAN_USAGE_URL` at build time, which only the release workflow sets, so
   forks and development builds send nothing, and show neither notice nor switch. With `SNOWMAN_DATA_DIR` set, the address of
   the build does not count, and `SNOWMAN_USAGE_URL` is read when SnowMan starts. Empty means none.
2. The switch is on. This is checked again right before each request.
3. The current notice was on screen during an **earlier** run. This is read once at the start and does not change during the
   run. Until it is true, events are dropped, not queued.
4. The random id could be stored. It is made right before the first request, once the other three are true.

`usage.json` in the data folder holds the switch, the number of the notice that was shown, the number that was answered, and the id. It
is separate from `state.json`, because settings are locked during a session and this switch never is.

- Missing: a new player. The switch is on, and no notice was shown.
- Cannot be read or parsed: **off**, because it may have said so. Reading is retried for a moment first.
- While the data is off, only the player's use of the switch writes the file.
- The number of the notice is raised when something new is sent, or somebody new receives it. Everybody whose switch is on then
  sees the notice again, and nothing is sent until a later run. Off always stays off.

### The notice

A card at the bottom of the window, for new and existing players, after the game has been set up. It shows while the switch is on and
the current notice was not answered, so it comes back at each start until then. Two buttons of equal weight: **Turn off** and
**Keep on**. Using the switch in Settings counts as an answer, and as having seen the notice.

It says that usage data is on, and when it is sent: in the run that shows it first, that sending starts with the next start of
SnowMan unless it is turned off; in later runs, that SnowMan sends it now. It also says which data it is (the parts of
SnowMan that are used and whether they work, the store, the country), that Google Analytics gets it with a random id, and links
to the privacy page. The word "anonymous" is not used anywhere, nor is "consent" for the app.

It counts as shown once it is on screen, in a window that is not minimised, and no dialog covers it. Screen readers are told that it is there. Messages
do not cover its buttons.

If there is an id when **Turn off** is pressed, Settings opens at **Usage data**, where the old id is.

### The switch

Settings has a section **Usage data** with the switch, a complete list of what is sent, and the id once there is one. Switching off:

1. stops sending and empties the queue in memory,
2. writes the file, with a few attempts, without the id. If that fails, the file is emptied, which also means off. If that fails too, the
   player is told that the choice lasts only until SnowMan is closed,
3. shows the old id with a button to copy it, until SnowMan is closed. Deleting data that was already sent needs it. The text says to send
   it to the address on the privacy page, not to put it in a GitHub issue.

Switching on again makes a new id.

### Sending

`telemetry.rs` owns everything: state, events and the thread that sends. `App` calls `telemetry.note(Event)`, which never
blocks and never fails. It takes only a short lock of its own, because it is called while others are held. The queue holds 50 events; more are
dropped. Each carries the id it was noted under, if there was one. One thread sends, with a limit of 5 seconds per request, no second attempt, and no
log line per failure. The lock is not held during a request or while the file is written. Quitting does not wait.

`Event` is an enum whose fields are enums, booleans and buckets. It has no text, so a path or a name cannot get in.

### What the app sends to the relay

`POST` with JSON. `functions/tests/events.json` has an example of every event, which the tests of the app and of the relay share.

```json
{
  "format": 1,
  "client": "1234567890.987654321",
  "session": 1122334455,
  "elapsed_ms": 5300,
  "version": "0.3.0",
  "windows": "11",
  "country": "CA",
  "event": { "name": "game_started", "store": "steam", "mods": "with", "outcome": "ok" }
}
```

- `client`, `session`: random whole numbers from 1 to 2^31 - 1. `client` is two of them, `session` is new for each run. Never
  taken from hardware or the clock.
- `elapsed_ms`: since the event before it in this run, or since the start, 1 to 300,000. Measured when the event is noted. The cap
  keeps an open but unused window from counting as use.
- `windows`: `10`, `11` or `other`. `country`: two capital letters, or missing.

| Event | Fields |
|---|---|
| `app_opened` | `start_mode`: `window`, `background`; `stores`: `none`, `steam`, `epic`, `both`, `other`; `mod_count`: `0`, `1_5`, `6_20`, `21_50`, `over_50` (mods in the active profile) |
| `mod_installed` | `mod_source`: `modio`, `file`, `game`; `outcome`: `ok`, `failed` |
| `game_started` | `store`: `steam`, `epic`, `other`; `mods`: `with`, `without`; `outcome`: `ok`, `failed` |
| `save_restored` | `outcome`: `ok`, `failed` |
| `problem_met` | `area`: `restore_game`, `catalogue`, `sign_in` |

### When an event is noted

Refusals are never reported: a session that is open, a game that runs, a waiting update, a wrong code, a missing key, a mod or file that is
not there. What counts is the error itself, not what else goes on at that moment.
Events are noted where the final result is known, not where a command returns.

- `app_opened`: `background` once, when a run starts without a window. `window` each time a main window is **created**, also later in a
  background run, not when one comes to the front. `stores` ignores installations from no store if there is another.
- `mod_installed`: one attempt to add the files of one version. Updates, repairs and dependencies count. Changing to a version that is
  already here does not. If a wanted file is gone from mod.io, only the fallback counts.
- `game_started`: `ok` when the game is seen to run after a start from SnowMan. `failed` when preparing the mods fails, or the
  store or program cannot be started. A session that is recovered after a crash reports nothing. At most one per session.
- `save_restored`: once, when it has ended for good, also if that is after a restart.
- `problem_met`: `restore_game` when SnowMan gives up, not per attempt. `catalogue` when a refresh that the player asked for fails.
  `sign_in` for anything but a wrong code.

### The relay

`functions/src/usage.ts`, function `usage`, in `europe-west1`. Its region and name do not change after the first release, or the old
one has to stay as well. Options: one instance, 512 MB, 10 seconds.

- Accepts `POST` with JSON. Everything has to match the table exactly: an unknown field, event or value gets 400. The message to
  Google is built anew from the checked values. At most 1 KB, measured on the unpacked body. That is a rule for valid
  messages and does not protect memory, because the platform unpacks first.
- Sends to `https://region1.google-analytics.com/mp/collect`: `client_id`, `user_location.country_id`, `device` (category `desktop`,
  operating system and version), both ad consents `DENIED`, and in the event `session_id`, `engagement_time_msec`, `app_version`
  and the fields of the table under the same names. A value that is missing or `other` for `windows` and `country` is left out, not sent empty. `ip_override` is
  never sent.
- Waits for Google for at most 3 seconds, then answers 204, or 502. Never logs the address of the request or the error, because the address holds
  the secret.
- `GA_API_SECRET` is in Secret Manager. `GA_MEASUREMENT_ID` and `USAGE_ENABLED` are settings of the function; anything but `true` is off. Changing one needs a
  deploy. To stop at once, delete the function.
- 5,000 events a day, counted in memory: best effort, and a limit on false data, not on cost. Against cost there is Firebase's spend cap.
- Anybody can call it, as the code is public. Some false data has to be expected.

The platform writes request logs with IP addresses, and prints bodies that are no JSON. An exclusion in Cloud Logging drops
both. It has to exist **before** the first deploy.

### Website

- `vanilla-cookieconsent`, self-hosted. Google's tag is requested only after **Accept**. Accept and Reject have equal weight, and the footer has
  **Cookie settings**. A later Reject removes the `_ga` cookies and reloads the page, also in other tabs and in pages that the Back button brings back.
  The banner does not hold the keyboard.
- `GOOGLE_TAG_ID` in `site-details.mjs` is empty until the owner has made the stream. Without it there is no banner and no tag.
- One privacy page at `/privacy/`, with separate parts for app and website. The part on the app also names mod.io (catalogue, pictures, downloads,
  sign-in), and says that the relay receives the IP address, that the random id is not linked to any account or to the website, and that uninstalling stops the sending.

## Never sent

Paths, Windows or computer name, hardware ids (also hashed), mod.io email, id or tokens, Steam or Epic ids, save data, profile
names, search text, log lines or error messages, which mods are installed.

The relay, run by Google, receives the IP address with each request, as any server does. It neither stores it nor passes it to
Google Analytics.

## What the owner has to do, in this order

1. Done: the name and the email address are on the privacy page (`website/src/site-details.mjs`).
2. In Google Analytics: a property of its own for the app, with one web stream, and a web stream for the website. In both: all data sharing settings,
   Google signals, ads links, granular location and device data, and "reset on new activity" off. Retention 2 months. Accept the data
   processing terms. For the app, event-scoped custom dimensions for `app_version` and each field of the table. Country and Windows version are built in.
3. Link billing, and set a spend cap for Cloud Functions.
4. The log exclusion, the secret, the settings, then the first deploy. The commands are in `functions/README.md`.
5. Check by hand: AC-09.
6. The privacy page has to be online before a release that sends anything. Both come from `main`: the website within minutes, a new version
   after about half an hour. So bring the name, the address and the website's id (`website/src/site-details.mjs`) to `main` with that version or
   earlier, and set the repository variable `SNOWMAN_USAGE_URL` just before the merge. Then look at `/privacy/`. If it is not right, cancel the
   run "Build and Publish Release". The variable counts only for versions that are built after it was set.

People are "Total users" or "Active users" with `app_opened`. "New users", acquisition and landing pages do not work for this data.
To delete a player's data: delete the user by client id in Google Analytics, answer, and delete the email.

## Acceptance criteria and tests

- **AC-01** Without an address: no thread, no file, no request, no notice, no switch. The same in a sandbox without one of its own.
- **AC-02** In the run that first shows the notice nothing is sent, also if a background run opens its window twice, and there is no id on the disk.
  In the next run it is sent. After a run without a window nothing has changed.
- **AC-03** After switching off no new request is started, not even for events that were waiting; one under way may finish. The id is
  gone from the disk. Switching on again gives another id, and no old event is sent with it.
- **AC-04** A damaged file means off, and stays untouched. If the choice cannot be saved by replacing the file, SnowMan is still off after a restart. If
  nothing can be written, the player is told.
- **AC-05** The JSON of every event equals its example in the shared file.
- **AC-06** With a relay that does not answer, `note` returns at once, and starting, playing and quitting take as long as before.
- **AC-07** The switch works during a session.
- **AC-08** The relay refuses unknown fields, events, values, methods, types and sizes, and stops at the daily limit and with the off
  switch. The whole message to Google equals an example (Vitest, without Firebase).
- **AC-09** By hand, after the first deploy: the message passes Google's validation server (`/debug/mp/collect`, with
  `ENFORCE_RECOMMENDATIONS`, which production does not send). Users, country, Windows version, `app_version` and a custom dimension show in a report after
  two days, as Google supports data without its own tag only in part. An event without a country shows none. Logs Explorer shows neither requests nor
  a malformed body.
- **AC-10** The notice shows for new and existing players, with two equal buttons, works with the keyboard, and says that doing nothing
  means on. Turning off when there is an id leads to the id. Every event has its line in the list in Settings.
- **AC-11** On the website, no request to Google Analytics or for its tag and no cookie of it before Accept, after Reject, or after a later Reject.
- **AC-12** Refusals, recovered sessions, repeated attempts and changes of version note nothing (the rules above).

## Not in this iteration

- Deleting past data from within SnowMan. Sending from anything but Windows. Different defaults by region.
