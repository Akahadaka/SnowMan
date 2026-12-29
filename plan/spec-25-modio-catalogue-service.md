# Spec 25: Browse mods without a mod.io key

Status: **built, not deployed**. The service needs the owner, see [below](#needs-the-owner). Open: AC-07 with a real key, and everything with the real
bucket. Replaces the backlog item "Secure mod.io API key handling" of iteration 11.

## Goal

A new player opens **Online** and sees the mods. No key, no account. A scheduled function in the Firebase project
`snowrunner-mod-manager` holds the owner's mod.io key and publishes the catalogue as files, which every SnowMan reads.

## What we know

Measured with the owner's key on 2026-12-28, unless a source is given.

| Fact | Consequence |
|---|---|
| A user's key gets 60 requests a minute in total (mod.io's docs) | A function that forwards requests, or a key inside releases, fails when two new players sync at once |
| The list `/games/306/mods` has every field of `/mods/{id}`: 4,948 mods, 50 requests. In the mod compared, only the download's `date_expires` and the author's `date_joined` differed | Complete records cost nothing extra |
| 220 mods have the `dependencies` flag. 40 sampled mods had 1 to 24 files, all on one page | Versions need one request per mod, dependencies 220 in all |
| 26 mods changed in 24 hours, 100 in a week | After the first run there is little to fetch |
| The fields that browsing uses: 3.9 MB, compressed **733 KB** | Everybody can fetch the whole list. No deltas, so nothing old to clean up |
| A complete record: median 2.1 KB compressed, at most 34 KB; 11.9 MB for all | One small file for each mod |
| `emailrequest` with a user's key and an invalid address: 422 "must be a valid email address", not 403 | A user's key seems to be allowed. Not proven: no real code was requested |
| Records contain the author's time zone, language, avatar and when they were last online | Not published |
| mod.io's docs recommend caching. The terms do not mention republishing a cache | The owner asks mod.io, see [the message](#message-to-modio) |
| Cloud Storage in `us-central1`: 5 GB, 5,000 writes, 50,000 reads and 100 GB of traffic a month are free, then $0.12 per GB (Google's price list) | Traffic is free up to about 4,500 players a day |

### What the app asks mod.io

| Call | For | Fields used |
|---|---|---|
| `list_mods` | Browsing, updates | those in `parse_mod` |
| `fetch_mod` | Details, installing | `description_plaintext`, `media.images[].original`, `dependencies`; the whole record goes beside the mod, where the game reads it |
| `fetch_file` | Shared profiles, older versions | the whole file record |
| `list_files` | List of versions | `id`, `version`, `changelog`, `date_added`, `filesize`, `download.binary_url` |
| `fetch_dependencies` | Installing what a mod needs | `mod_id`, `name` |
| `download` | Files | needs no key, always directly from mod.io |

## Design

### Published files

In a Cloud Storage bucket of their own, so that a deploy of the website cannot remove them. Readable by everyone, but not
listable. The files are gzip, unpacked by the app itself.

- `v1/catalogue.json.gz`: `{ format: 1, source, generated_at, mods: [...] }`. The mods have mod.io's own shape, cut down
  to the fields of `parse_mod` and `dependencies`.
- `v1/mods/{id}.json.gz`: `{ format: 1, source, record, files, dependencies }`. `record` is the complete record with the
  author cut down to id, name and profile page. `files` are complete file records, newest first. `dependencies` are
  `{ mod_id, name }`.
- `source` credits mod.io and links to it.

### The publisher (`functions/`)

Every hour, one instance only:

1. Read the whole list. If it is not complete, or has less than 80% of the mods of last time, stop and change nothing.
   The owner can accept a shorter list by hand.
2. Fetch files and dependencies of mods that are new or have changed (`date_updated` or current file), then of those checked
   longest ago, because a withdrawn file or a changed dependency need not change the mod's date. It ends after a time
   budget, and the next run goes on. The first fill takes a few runs.
3. Publish the mods' files, then the catalogue, then delete the files of mods that are gone. A mod is only in the
   catalogue once its own file exists. If a step fails, the next run repeats it.

It sends at most 40 requests a minute, so the owner can use the same key. On 429 it waits for `retry-after`, where 0 means
60 seconds. The key is in Secret Manager and bound to this function only. No error or log contains an address with the key.

There is **no public function**: nobody can make our key ask mod.io anything. We see no email address, code or token.

### The app

- **With a sign-in or an own key** SnowMan asks mod.io directly, as before. **Without** it reads the published files.
- An empty catalogue is downloaded when **Online** is opened. The first start and Settings ask for nothing.
- The own key and the sign-in stay in Settings as **Advanced**. The email sign-in still needs an own key, and the text
  says so.
- If our service is down, the last catalogue stays and installing works from it. SnowMan says when required mods could
  not be looked up. For that the local catalogue remembers which mods need others.
- A published catalogue that is older than the local one is not used. An answer that is too large, damaged or empty
  changes nothing.
- While syncing directly, a 429 is waited out as mod.io asks.
- `MODIO_API_KEY` is no longer compiled in, and the release workflow no longer passes it.

## Acceptance criteria and tests

- **AC-01** Publisher: the first fill is spread over several runs, each within its time budget. A run without changes only
  refreshes the catalogue and checks the oldest mods.
- **AC-02** Publisher: a mod that is gone from mod.io is gone from the catalogue, and its file is deleted, after the next
  complete run. Only its number and name can stay, where another mod needs it and mod.io still says so. Players then hear that
  a required mod is missing.
- **AC-03** Publisher: an incomplete list, one with far fewer mods, or an error from mod.io deletes nothing.
- **AC-04** Publisher: 429 waits for `retry-after`, 0 for 60 seconds. The key is in no error, log or published file.
- **AC-05** Publisher: private details of authors are in no published file.
- **AC-06** App, no key, empty data folder: the catalogue loads, a mod that needs another installs both, the versions are
  listed.
- **AC-07** App, service unreachable: the last catalogue shows, a player's own key works, and the message is clear.
- **AC-08** App: a damaged, empty, too large or older catalogue leaves the local one as it was.
- **AC-09** The first start, Online, Settings, help and user guide do not ask for a key.
- **AC-10** The built program contains no key, also when `MODIO_API_KEY` is set during the build.

## Needs the owner

1. Link billing to `snowrunner-mod-manager`. Budget alerts do not stop spending.
2. Create the bucket and the secret, and deploy (commands in `docs/internal/architecture.md`). The bucket must exist
   **before** a release that names it: bucket names are worldwide, and somebody else could take it.
3. Send the message to mod.io, and wait for the answer before a public release.

### Message to mod.io

> **To:** developers@mod.io. **Subject:** A free SnowRunner tool: caching the mod list
>
> Hello, I make SnowMan, a free mod manager for SnowRunner on PC (game 306). It uses the REST API with the key of my own
> account.
>
> To respect the rate limit, I would like one scheduled job to read the public SnowRunner mod list once an hour and publish
> it as a static file that SnowMan reads. Mods that are removed from mod.io disappear from it with the next run. mod.io is
> credited, every mod links to its page, and mod files are always downloaded from mod.io directly.
>
> 1. Is it fine to redistribute that cached metadata to users of the tool?
> 2. Could the limit of 60 requests a minute be raised for my key?
> 3. May email sign-in be used with a user's API key, or does it need the game's key? Is Device Login open to third-party
>    tools?
>
> Thank you!

## Not in this iteration

- Email sign-in without an own key. It depends on mod.io's answer.
- Subscribing or rating on mod.io.
