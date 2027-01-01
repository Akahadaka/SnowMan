# Spec 28: Crash reports

Status: **built, not released**. Builds on spec [26](spec-26-usage-analytics.md), whose rules for the notice and the switch apply here too.

## Goal

The owner learns where SnowMan's own code crashes on a player's PC, through Sentry. Players are told about it, and can switch it off.

Until now a panic ends as "Something went wrong inside SnowMan", and an error in the window only reaches a console that nobody sees.

## Decisions of the owner (2026-12-31)

- **A switch of its own, on by default**, with a notice first. Chosen knowing that off by default fits EU rules better.
- **Crashes and errors only.** No performance tracing, logs or session replay, which could show folders, profile names and mods.
- **One Sentry project**, `nashwalt/snowman`, in the EU region. IP addresses are not stored (`scrubIPAddresses`).

Not asked: whoever has turned usage data off starts with crash reports off too, and sees no notice. The privacy page promised that off
stays off.

## What is reported

| What happened | Where it is noticed |
|---|---|
| A panic in the Rust code, on any thread | the panic hook |
| An uncaught error in the window | Angular's `ErrorHandler`, which hands it to Rust |

An ordinary error that the player is shown is not reported. Neither are rejected commands: they are texts, and can hold paths.
A crash inside a C library (UnRAR, SQLite) is not seen. That needs a minidump, which holds memory and so possibly a sign-in.

## What a report holds

A report is built from this list, not cleaned up afterwards, so nothing gets in by accident.

- a random id for the report itself, and the time
- the version of SnowMan, and whether it is a development build
- Windows 10, 11 or other
- **Panic:** the source file and line, the addresses of the calls that led there, and where `SnowMan.exe` was loaded, with its build id
- **Window:** the kind of error (`TypeError`), Angular's error number, and for each call the function, SnowMan's script, line and column

**Never:** the text of the error, paths on the player's PC, names of PC or user, other loaded DLLs, and any id of the player or of the copy
of SnowMan. Two reports of one player cannot be told to belong together, so the reports of one player can also not be found and deleted.
Sentry receives the IP address, as any server does, and is set to store neither it nor the place that it works out from it.

The `sentry` crate is used only to find the build id of `SnowMan.exe`. Its own client would send the path of every loaded DLL, which can
hold the user's name, and its events cannot describe source maps.

## When it may send

As usage data: there is an address, the switch is on, and the notice was on screen in an **earlier** run.

- The address is the DSN in `SNOWMAN_SENTRY_DSN` at build time, which only the release workflow sets. With `SNOWMAN_DATA_DIR` set it is
  read at the start instead. Without one there is no switch, notice, hook or file.
- The switch is in `crash-reports.json`, beside `usage.json` and with the same rules. A damaged file means off.
- At most 10 reports in a run, and one for each place.
- Reporting never waits and never fails. Only a panic on the main thread waits up to 3 seconds, because SnowMan may end then.

## The notice and the switch

One card for both, naming only what this SnowMan can send and the player has not answered. **Turn off** and **Keep on** count for all that
it names. In Settings, **Crash reports** has its own switch and list, below **Usage data**.

## Readable reports

The release workflow uploads the debug symbols (`.pdb`) and the source maps, with the secret `SENTRY_AUTH_TOKEN` (scope `org:ci`). Neither
is part of a download. If an upload fails, the release goes on and its reports are harder to read.

## Acceptance criteria and tests

- **AC-01** Without an address: no thread, file, request, notice or switch.
- **AC-02** Nothing is sent in the run that first shows the notice. In the next it is.
- **AC-03** After switching off no new request is started, also not for what was waiting.
- **AC-04** A damaged file means off. Off is kept even if the file cannot be replaced.
- **AC-05** Who turned usage data off has crash reports off, without a notice.
- **AC-06** A panic is reported with its place. Its text and the user's folder are nowhere in the request.
- **AC-07** An error of the window is reported without its text. Calls outside SnowMan's scripts are left out. Without any call of its own,
  or if it is no `Error`, nothing is sent.
- **AC-08** The same place counts once per run, and 10 reports are the most.
- **AC-09** The notice and Settings name exactly what can be sent. The privacy page and the guide say the same.
- **AC-10** By hand: a panic and an error of the window of the real program arrive in Sentry, readable, without an IP address or a place.
  Done on 2027-01-01 with a release build. Open: the uploads of the release workflow itself.

## What the owner has to do

Bring the privacy page to `main` with this version or earlier, as for usage data. To stop all reports at once, disable the DSN in Sentry.
