# Spec 27: Updating a shared profile, and copies of profiles

Status: in progress. Builds on [spec 15](spec-15-mod-versions.md) and
[spec 19](spec-19-nexus-pages-and-reshade-addons.md).

## Goal

A co-op group plays with one shared profile that changes over time. Importing a newer file updates the
profile that the player has, instead of leaving another one behind each time. The player sees what will
change, loses no changes of their own without being asked, and is warned about an old file. Whatever goes
wrong, an earlier copy of every profile can be brought back.

## Part A: updating

### Which profile it is

- **A code carries `share_id` and `shared_at`.** The id is that of the profile that was shared first. Whoever
  imports it keeps the id, so a friend can change the profile and share it back. A duplicate is a
  profile of its own. Files keep their date in the name for people; SnowMan only reads the one inside, so
  renaming a file changes nothing.
- **The id says for certain which profile is meant.** If several have it, the active one, or else the newest.
- **Without a match by id, a profile of the same name is offered,** but not as certain: everybody's first
  profile is called “Default”. One that is known to come from another shared profile is left out.
- **Codes come from strangers.** An id is letters, digits and `-`, up to 64. A time that cannot be read
  counts as none, and one in the future as now, or every later file would look old.
- A code with more than 2,000 mods is refused, because what it lists is kept with the profile.
- **`history` lists when the versions were shared that a code was made from,** the newest 20. It is how SnowMan
  finds the last version that both players had.
- Sharing a profile again without a change keeps the time, so it does not look newer.
- Older versions of SnowMan ignore the new fields. A code with neither works as before.

### What is remembered

With an imported profile, SnowMan keeps the list **as it was received**, and beside each mod what this
profile got from it. The two differ if a mod with program code was left off, the version had gone, or a
file still has to be fetched. Without the second, those would look like changes that the player made.

`changed_at` is set in one place, whenever the mods of a profile change. It is what tells that a player opens
an old file of their *own* profile. Each profile also remembers when it was shared from here (the last 100 times),
and what it was then (the last 10 times). A code with one of those times is the player's own.

**A shared profile is compared with the last version that both had:** the newest one in the code's `history` that was
received or shared from here. When a friend shares a profile back, that is the one the player had sent, not the one that
the player had once received. Comparing with that one would take back what the player has changed since, and call it news.
The last 10 received ones are kept for that, so friends can change the same version at the same time.
If a code has a `history`, but none of it is known here, there is nothing to compare with, and nothing is chosen at first.
A code without one is compared with what was received last.

**What a player could not have is passed on as it was received:** a mod that still has to be fetched stays in the
code, and program code that was left off counts as on. Otherwise a friend who shares a profile back would take these mods
from everybody else.

- **A newer code without news is remembered as soon as it is looked at.** Otherwise the next one would be compared with
  a list that is out of date, and the sharer's changes would look like the player's.
- **What SnowMan changes by itself is not the player's doing either:** fitting the options to another version, and
  what a restored copy could not bring back.

### What the player has changed

Compared by field: on or off, options, and version with pin. Also mods added and removed, and the load order.

- **A version counts only if it is pinned, or was unpinned.** Unpinned mods move when any other profile is
  updated, which is not a decision about this one.
- A file that was fetched after the import starts as SnowMan sets it up. Only what differs from that counts.
- **Another file of a mod that was imported by hand** is listed as a change, and never as the player's. SnowMan cannot
  fetch it.
- A file that the player replaced here still is the mod that was received, and is not “taken out”.
- A mod with neither a checksum nor a page is recognised by its name, but only within the profile in question.
- What the shared profile has as well by now is no longer a difference, so nothing is asked about it.

### The dialog

| Situation | Offered, in this order | Chosen at first |
|---|---|---|
| Not here yet | New profile | New profile |
| Here, same id, nothing changed by the player | **Update**, New | Update |
| Here, same id, changed by the player | **Match the shared profile**, Merge, New | Match |
| Here, same id, but no version that both had (a code from before, or a profile that never left here) | Match, Merge if there is something to keep, New | Nothing: the player has to choose |
| Same name only | the same | New |
| The file is older | the same, but no Merge if there is a received list | New, with a warning |
| Already the same | New | Nothing |

- **What changes** is listed before anything happens: added, taken out, another version, on, off, options, pin,
  order.
- **The player's own changes** are listed too: what Match loses, and what Merge keeps or replaces.
- Updating does not rename a profile and does not switch to it.

### Merging

Three lists: as last received, the player's, and the new one.

- What only one side changed is taken. **Where both changed the same thing, the shared profile wins,** and the
  dialog says so.
- A mod that the player took out stays out. One that the sharer took out goes.
- **The player's own mods go before the shared ones,** so the shared ones win file conflicts. Among the shared
  ones, the shared order counts.
- **Without a received list,** nobody can tell whether a mod that only the player has was added here or taken out
  there. Each one is listed with a tick, and the player decides. Everything else comes from the shared profile.
- Not offered for an older file with a received list: the older values would look like news.
- Afterwards the result names what differs from the shared profile, since co-op needs the same mods.

### While it runs

- The mods are fetched one by one into the profile, as in an import. Mods that are to go are only taken out at
  the end. A failed download leaves the version that was there, and is reported.
- A mod that is there in the right version is not downloaded again.
- **Until it is done, nothing else can change the mods of that profile** or delete it. That would be lost, or end up in
  neither list. What SnowMan does by itself for another profile goes through: updating a mod, and adding what it needs.
- **A mod with program code that the player has turned on stays on.** One that is off is never turned on.
- Mods imported by hand are found as in spec 19. After fetching the missing ones, the same code is imported again,
  which now completes the profile.

## Part B: copies of profiles

- **One place makes them:** `App::edit`, before it changes the mods of a profile, if the last copy (or the
  profile) is at least an hour old. Before an update from a file and before a deletion, there is always one. If
  that cannot be written, the update or deletion does not happen.
- Hourly copies are made before a *change*, not by a clock, so nothing piles up while nothing happens.
- **Kept:** the newest 10 of each profile, and the last of each day for 60 days. Those of a deleted profile stay.
- One file each in `backups/profiles`. It holds the list with versions, order and options, not the mods.
- **Restoring makes a new profile,** so it cannot do damage. It keeps the shared id and the received list, so the
  next file from a friend updates it. Mods from mod.io are downloaded again if needed. Mods imported by hand
  are used if they are still here, and named if not. What was on is on again, also program code, if it is the same
  file as then.
- The Profiles page gets **Earlier copies**, a list with name, time, reason, number of mods and **Restore**.

## Left out

- Fetching updates by itself: there is no server, and the file still has to be sent.
- Keeping the files of mods imported by hand with each copy. They stay installed unless removed everywhere.

## Acceptance criteria

1. A code holds the id and time; one without them imports as before; a bad id or time is dropped.
2. Importing a newer code of an unchanged profile offers Update first and leads to the same list as a new
   import, in the same profile, without downloading what is there.
3. The player's changes are listed. Match removes them, Merge keeps them by the rules above, and a second merge
   still knows them.
4. Mods left off, versions that have gone and files still to fetch do not count as the player's changes.
5. An older file is recognised, also for the player's own profile, and is not chosen by default.
6. A same name alone never makes Update the default.
7. Program code that is on stays on, and none is turned on.
8. There is a copy for each update and deletion, and one an hour at most otherwise. Old ones go by the rule.
9. A restored copy has the same mods, versions, order, options and switches, in a new profile.
10. A copy's id that names anything outside the folder is refused.
11. A profile that is being updated cannot be changed or deleted from elsewhere.
12. All of it works with the keyboard, and the choices are announced.
