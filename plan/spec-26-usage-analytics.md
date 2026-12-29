# Spec 26: Usage data

Status: **draft**. Builds on specs [13](spec-13-snowrunner-mod-manager.md), [14](spec-14-save-manager.md) and [16](spec-16-two-installations.md).
The website part builds on spec 24.

## Goal

The owner learns who uses SnowMan, where, and how, through Google Analytics. Players are told about it, and can switch it off.

## Questions that the data has to answer

| Question | Answered by |
|---|---|
| How many people use SnowMan, and how often? Which versions? | `app_opened` |
| Where are they? | country of the Windows region setting |
| Steam, Epic or both? How many mods? | `app_opened` |
| Do mods install without trouble, and from where? | `mod_installed` |
| Do people play with or without mods, and does the start work? | `game_started` |
| Is the save manager used, and does it work? | `save_restored` |
| Which part of SnowMan fails most? | `problem_met`, and `outcome` of the others |

An event that answers none of these is not sent.

## Decisions of the owner (2026-12-28)

- **On by default, with a notice** that has an off button. Nothing is sent during the session in which it is first shown. The
  owner chose this knowing that EU rules ask for consent first, and that Quebec's privacy act may want the most private default.
- **Country**: yes, from the Windows region setting. Nothing finer.
- **Relay**: a Firebase function. It needs billing, which only the owner can link.

The website's tag loads only after the visitor accepts. That is the plan of this spec, not a decision the owner was asked for.

## Design

### When the app may send

All four have to be true, and are checked again right before each request:

1. The build knows the relay's address (`SNOWMAN_USAGE_URL` at build time). Only the release workflow sets it, so forks and
   development builds send nothing, and show neither notice nor switch.
2. The switch is on.
3. The notice was on screen during an **earlier** run of SnowMan. A run without a window cannot show it, so it does not count.
4. The random id could be stored.

`usage.json` in the data folder holds the choice, whether the notice was shown, and the id. It is separate from `state.json`,
because settings are locked during a session and this switch never is. A file that is missing means a new player. One that
cannot be read or parsed means **off**, because it may have said so.

### The notice

A card at the bottom of the window, for new and existing players, after the game has been set up. It covers nothing that is
needed, and has two buttons of equal weight, **Turn off** and **Keep on**. It comes back at each start until one is pressed. It
names Google Analytics, the random id and the country, and links to the privacy page. The word "anonymous" is not used anywhere.

### The switch

Settings has a section **Usage data** with the same switch, a list of what is sent, and the id. Switching off stops sending at
once, drops what is waiting and deletes the id. The page then shows the old id until it is left, with a button to copy it,
because deleting data that was already sent needs it. Switching on again makes a new id.

### Sending

`telemetry.rs` owns everything: state, events and the thread that sends. `App` calls `telemetry.note(Event)`, which never
blocks and never fails: it puts the event into a queue of 50 and drops it if that is full. One thread sends, with a limit of
5 seconds per request, no second attempt, and no log line per failure. Quitting does not wait for it.

`Event` is an enum whose fields are enums, booleans and buckets. It has no text, so a path or a name cannot get in.

### What the app sends to the relay

`POST` with JSON:

```json
{
  "format": 1,
  "client": "1234567890.1798520827",
  "session": 1798520827,
  "elapsedMs": 5300,
  "version": "0.3.0",
  "windows": "11",
  "country": "CA",
  "event": { "name": "game_started", "store": "steam", "mods": "with", "outcome": "ok" }
}
```

- `client`: two positive whole numbers. The first is random (1 to 2^31 - 1), the second is the time when the id was made. Never
  taken from hardware.
- `session`: Unix seconds of the start of this run.
- `elapsedMs`: since the event before it in this run, 1 to 300,000. The cap keeps an open but unused window from counting as use.
- `windows`: `10`, `11` or `other`. `country`: two capital letters, or missing.

| Event | Fields |
|---|---|
| `app_opened` | `mode`: `window`, `background`; `stores`: `none`, `steam`, `epic`, `both`, `other`; `modCount`: `0`, `1_5`, `6_20`, `21_50`, `over_50` (mods in the active profile) |
| `mod_installed` | `source`: `modio`, `file`, `game`; `outcome`: `ok`, `failed` |
| `game_started` | `store`: `steam`, `epic`, `other`; `mods`: `with`, `without`; `outcome`: `ok`, `failed` |
| `save_restored` | `outcome`: `ok`, `failed` |
| `problem_met` | `area`: `restore_game`, `catalogue`, `sign_in` |

`stores` ignores installations from no store if there is another. `game_started` is `ok` once the game is seen to run, and
`failed` if an error refuses the start or the store cannot be opened. A start that is given up is not reported. Neither are
refusals that are no fault, such as a game that already runs.

### The relay

`functions/` (TypeScript, second generation), function `usage`:

- Accepts `POST` with JSON up to 1 KB. Everything has to match the table exactly: an unknown field, event or value gets 400.
  Nothing is passed on unchecked; the message to Google is built anew from the checked values.
- Sends to `https://region1.google-analytics.com/mp/collect` with `client_id`, `user_location.country_id`, `device` (category
  `desktop`, operating system and version), both ad consents `DENIED`, and `session_id` and `engagement_time_msec` in the
  event. No IP address is passed on.
- `api_secret` comes from Secret Manager, the measurement id from the function's configuration.
- Limits: one instance, a daily number of events counted in memory (a restart begins again), and `USAGE_ENABLED=false` as an
  off switch.
- Logs neither bodies nor addresses. Cloud Run writes request logs by itself, which can hold IP addresses: they are excluded in
  the project, and the privacy page says what remains.
- Anybody can call it, as the code is public. Some false data has to be expected.

### In Google Analytics (by the owner)

A web stream for the app, apart from the website's. Off: sharing with "Google products & services", Google signals, ads links,
"reset on new activity". Retention 2 months. Custom dimensions for the fields above.

### Website

`vanilla-cookieconsent`, self-hosted. Google's tag is requested only after **Accept**. Accept and Reject have equal weight, and
the footer has **Cookie settings**. One privacy page covers website and app.

## Never sent

Paths, Windows or computer name, hardware ids (also hashed), mod.io email, id or tokens, Steam or Epic ids, save data, profile
names, search text, log lines or error messages, which mods are installed, IP address.

## Acceptance criteria and tests

- **AC-01** Without an address in the build: no thread, no file, no request, no notice, no switch.
- **AC-02** In the run that first shows the notice nothing is sent, also not later in that run. In the next run it is. A run
  without a window that comes before the notice sends nothing, and neither does the run after it.
- **AC-03** After switching off no request is made, not even for events that were waiting. The id is gone from the disk.
  Switching on again gives another id.
- **AC-04** A damaged `usage.json` means off. If the choice cannot be saved, the player is told, and SnowMan sends nothing for
  the rest of the run.
- **AC-05** The JSON of every event equals its example in a file that the tests of the app and of the relay share.
- **AC-06** With a relay that does not answer, `note` returns at once, and starting, playing and quitting take as long as before.
- **AC-07** The switch works during a session.
- **AC-08** The relay refuses unknown fields, events, values, methods, types and sizes, and stops at the daily limit and with the
  off switch.
- **AC-09** What the relay sends passes Google's validation server with `ENFORCE_RECOMMENDATIONS` (by hand), and appears in
  Realtime (by hand, after the first deploy).
- **AC-10** The notice shows for new and existing players, with two equal buttons, and works with the keyboard.
- **AC-11** On the website, no request goes to Google before Accept or after Reject.

## Not in this iteration

- Deleting past data from within SnowMan. Sending from anything but Windows. Different defaults by region.
