# Spec 18: Log reader

## Goal

Read every log that matters for a modded game inside SnowMan. Mods with program code often say only in
their own log that they do nothing, for example after a game update. Until now that meant searching
for a file such as `Sources\Bin\mods\WalkMode\WalkMode.log`.

## Where the logs are

| Source | Place | Files |
|---|---|---|
| SnowMan | Its data folder | `snowman.log`, `snowman.old.log` |
| Mods | The folder of `SnowRunner.exe` and below | `*.log`, and `*log.txt` |
| ReShade | Beside `SnowRunner.exe`, removed after the session | `ReShade.log`, of which SnowMan keeps the last copy |
| Game | `Documents\My Games\SnowRunner\base\logs` | `*.log`, `*.txt` |

## Acceptance criteria

- **AC-01 One place** A Logs page lists the logs of all sources, the newest first within each source.
  Empty logs are counted but not listed: the game makes eight of them.
- **AC-02 Whose log** A log carries the name of the mod it belongs to, if that is certain. In this order:
  a file of the same name beside it, a folder that only one mod uses, a readme that names the log.
- **AC-03 Readable** Times are dimmed; errors and warnings are marked with an icon and a colour. The log
  can be searched and reduced to its problems. Russian (code page 1251) and UTF-16 logs are readable.
- **AC-04 Live** While the page is open, new logs and new lines appear by themselves. The view follows
  the end of the log, unless the player has scrolled up.
- **AC-05 Large logs** Only the last megabyte is read, and the page says so.
- **AC-06 ReShade** Its log can be read after the session, and still does not stay in the game folder.
- **AC-07 Safe** The UI can only ask for a log that is in the list, not for any path. Logs are never
  changed. A log's text is shown as text only.
- **AC-08 Reporting** A log can be copied, and shown in Explorer to attach it.

## Tests

- Rust: finding, attributing, reading (encodings, cut-off characters, the size limit), refusing other
  paths, keeping ReShade's log.
- UI: line parsing, the store (choice, live updates, answers out of order), the page in a browser.

## Out of scope

- Telling the player unasked that a mod's log reports a problem. See `plan/todo.md`.
- Crash dumps, and the logs of Steam and Epic.
