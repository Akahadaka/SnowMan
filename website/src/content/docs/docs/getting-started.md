---
title: Getting started
description: Install SnowMan, find the game and start it with mods for the first time.
---

## What you need

- A PC with Windows.
- SnowRunner from Steam or the Epic Games Store. SnowMan is made for these two.

## Install SnowMan

There are two downloads in [SnowMan's releases on GitHub](https://github.com/Akahadaka/SnowMan/releases). If the list is
empty, the first release is not out yet.

- **Installer** (ends in `-setup.exe`): the best choice for most players. It installs SnowMan for everybody on the PC, and
  asks for permission to do that. A double click on a `.snowman` file then opens it in SnowMan.
- **Portable** (ends in `-portable.zip`): nothing to install. Unpack it into a folder that stays where it is, and run
  `SnowMan.exe`. It needs Microsoft's WebView2, which is part of Windows 11 and on most PCs with Windows 10.

Neither is signed, so Windows may warn you about it.

The portable version keeps your mods and profiles where the installed one does, in `%APPDATA%\com.akahadaka.snowman`, and not
beside the program. Before you move or delete the program, switch off **Start with Windows** and **Start with the game from
Epic**, if you use them.

## First start

1. SnowMan looks for the game on Steam and Epic (old and new launcher). If it finds nothing, choose the folder that
   holds `en_us` and `Sources`. If you have the game on both, SnowMan asks which one to use first.
2. To browse mods online, open **Settings** and add a mod.io API key (free, from <https://mod.io/me/access>). Some builds
   include a key. Then you can skip this, and click **browse without an account** the first time you open **Online**. The
   list of mods takes about a minute to download. Signing in by email is optional. Without a key you can still import
   files you downloaded yourself.

## Play with your first mod

1. Open **Online**, find a mod and click **Install**. The mods it needs come with it.
2. Click **Start modded**. SnowMan adds your mods and starts the game through Steam or Epic. If the
   game has never run on this PC, click **Start vanilla** once first: truck and map mods need a file that the game makes then.
3. Play. When you quit, SnowMan [puts the game's files back](/docs/how-the-game-stays-safe/).

If **Installed mods** says that a mod has options to choose, click that text to see them. Some mods
[start switched off](/docs/mods-that-start-switched-off/), and for good reasons.
