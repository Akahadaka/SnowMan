---
title: How the game stays safe
description: What SnowMan changes in the game for a modded session, and how it undoes that afterwards.
---

SnowMan changes the game only for as long as you play with mods. Between sessions the game's files are the ones that
Steam or Epic installed, so starting the game without SnowMan simply gives you the game without mods.

There is one exception, and it is off unless you choose it: with **Start with the game from Epic**, SnowMan keeps a small
[starter file](/docs/going-back-to-a-save/#copy-saves-whenever-you-play) in the game's folder.

## What happens in a modded session

1. **It works everything out first.** SnowMan combines your mods in memory. Until that has worked, it changes nothing in
   the game.
2. **It writes down what it is about to do.** The list says how long each game package was, and names every file that will
   be added or replaced.
3. **It adds, and does not rewrite.** The game keeps its content in large `.pak` files. SnowMan adds the changed files at
   the end of a package and leaves the original part as it is.
4. **It undoes it all when you quit.** Each package is cut back to its old length and checked. Files that were added
   beside the game are removed, and files that were replaced are put back.

## If something interrupts it

If SnowMan or the PC stops in the middle, the list is still there. Open SnowMan again and it finishes the job. While you
play you can also close SnowMan's window: it goes on without it, and quits after it has restored the game.

If a file cannot be restored, for example because the game is still open, SnowMan says so and offers
**Restore game files**. See [Troubleshooting](/docs/troubleshooting/).

## What it leaves alone

- **A package that the store updated in the meantime.** It no longer holds your mods, so SnowMan does not touch it.
- **Program files that are no longer the ones SnowMan put there.** An update may have brought them.
- **Your saves.** The game writes those itself, with or without mods. SnowMan
  [keeps copies](/docs/going-back-to-a-save/), so that you can go back.

## What it cannot protect you from

- **Mods that add content can leave traces in a save.** If you remove a truck mod, the game can remove the truck too. Keep a
  copy of the save before you remove such a mod.
- **Mods with program code** run as part of the game, with full access to your PC. They
  [start switched off](/docs/mods-that-start-switched-off/). Only switch one on if you trust its author.
