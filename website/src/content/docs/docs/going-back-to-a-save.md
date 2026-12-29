---
title: Going back to an earlier save
description: SnowMan copies every save the game makes, so that you can go back to the last good one.
---

The game keeps only the latest save of each slot. SnowMan copies every save the game makes while SnowMan runs, with or
without mods, so you can go back to the one from before a bug threw your truck into the air.

1. Open **Saves**. Each slot has its own list, with the time, map, rank and money of each save.
2. Click **Go back to this save** at the last good one.
3. If the game is running, quit it in any way you like. SnowMan waits until it has closed, and about half a minute more,
   so that Steam or Epic can finish uploading. The game reads its saves only when it starts, so it cannot be done
   while you play.
4. Start the game again. If the save is still broken, go back to the next older one.

What you undo is kept as a copy too, marked **Undone**, so you can change your mind.

## Good to know

- **Keep the last save** names a copy and keeps it for good. SnowMan thins out the others: it keeps the newest 100 of each
  slot, then one per 10 minutes of a week of play, then one a day.
- A line in the list shows where your mods changed. SnowMan warns you if a save used mods that are off now, because the
  game can then remove their trucks. It does not switch mods for you.
- If the store asks about cloud files at the next start, choose the ones on this PC.
- Keep SnowMan open when you start the game after going back. Steam can bring back the newer state of a map that the older
  save had not visited yet, and SnowMan removes it again.
- This is about saves on this PC. What going back does for guests in co-op is unknown.

## Copy saves whenever you play

If you start the game from Steam or Epic instead of from SnowMan, SnowMan can start along with it, without a window, and
quit after the game. Such a session has no mods. See **Copy saves whenever you play** on the Saves page. Everything there
is off unless you choose it:

- **Steam:** one line to paste into the game's launch options.
- **Epic:** the switch **Start with the game from Epic**. It puts a small file (`version.dll`) into the game's folder, with a
  text file (`snowman-starter.txt`) that says where SnowMan is. All it does is start SnowMan together with the game. Nothing
  runs while you do not play. Switching it off removes both files, and so does uninstalling SnowMan. Close the game before
  you use the switch. An antivirus program may ask about the file, because it runs as part of the game. If the folder
  already has a `version.dll` from somebody else, SnowMan leaves that alone and the switch cannot be used.
- **Any store:** the switch **Start with Windows**. SnowMan then always runs and waits for the game. You do not need it if
  you use one of the other two.

## Other backups

Besides the copies on the **Saves** page, SnowMan puts all your saves into a zip file before every modded session, and
keeps the last 10 copies for each account. They are in its data folder, under `backups/saves`. Copies made by an older SnowMan lie there without a folder of their own, and are
not deleted any more.

Mods that add content can leave traces in a save, so keep a copy before removing such a mod.
