---
title: How the game stays safe
description: What SnowMan changes in the game for a modded session, and how it undoes that afterwards.
---

SnowMan changes the game only for as long as you play with mods. Between sessions the game's files are the ones that
Steam or Epic installed, so starting the game without SnowMan gives you the game without SnowMan's mods.
Mods that you switched on in the game itself stay on.

SnowMan itself leaves something in the game's folder only if you choose it: with **Start with the game from Epic** it keeps
[two small files](/docs/going-back-to-a-save/#copy-saves-whenever-you-play) there. Some
[files that mods make](#files-that-mods-make) stay too.

## What happens in a modded session

1. **It works everything out first.** SnowMan combines your mods in memory. Until that has worked, it changes nothing in
   the game.
2. **It writes down what it is about to do.** The list says how long each game package was, and names every file that will
   be added or replaced.
3. **It adds, and does not rewrite.** The game keeps its content in large `.pak` files. SnowMan adds the changed files at
   the end of a package and leaves the original part as it is. Truck and map mods (`.pak`) go into the game's Mods folder
   instead, and are switched on in the game's profile file.
4. **It undoes it all when you quit.** SnowMan checks that each package is still the one it changed, and cuts it back
   to its old length. Files that it added are removed, and files that it replaced are put back. So are the Mods folder and
   the profile file.

## Files that mods make

Some mods write settings, logs or compiled shaders into a folder of their own beside the game. SnowMan takes that folder
out with the mod, keeps these files in its data folder under `made-by-mods`, and puts them back when you next play with
the mod. Files that a mod writes directly beside `SnowRunner.exe` stay there, except those of ReShade.

## If something interrupts it

If SnowMan or the PC stops in the middle, the list is still there. Open SnowMan again and it finishes the job. While you
play you can also close SnowMan's window: it goes on without it, and quits after it has restored the game.

If a file cannot be restored, for example because the game is still open, SnowMan says so and offers
**Restore game files**. See [Troubleshooting](/docs/troubleshooting/).

## What it leaves alone

- **A package that the store updated in the meantime.** It no longer holds your mods, so SnowMan does not touch it.
- **Program files that are no longer the ones SnowMan put there.** An update may have brought them.
- **Your saves,** unless you ask it to [go back to one](/docs/going-back-to-a-save/). The game writes them itself, with or
  without mods, and SnowMan keeps copies.

## What it cannot protect you from

- **Mods that add content can leave traces in a save.** If you remove a truck mod, the game can remove the truck too. Keep a
  copy of the save before you remove such a mod.
- **Mods with program code** run as part of the game, with full access to your PC. They
  [start switched off](/docs/mods-that-start-switched-off/). Only switch one on if you trust its author.
