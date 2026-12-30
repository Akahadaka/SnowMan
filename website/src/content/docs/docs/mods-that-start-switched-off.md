---
title: Mods that start switched off
description: Why some mods are off after you install them, and what to know before you switch them on.
---

Most mods are on as soon as you install them. These two kinds wait until you switch them on yourself.

## Mods with program code

These mods contain `.dll`, `.asi` or `.addon` files. They run as part of the game with full access to your PC, and antivirus software
may block them. Only switch one on if you trust its author.

### Loaders

Files that end in `.addon` or `.addon64` need [ReShade](/docs/reshade-add-ons/). Any other such mod needs a loader, a DLL that starts it together with the game. If the download has one, SnowMan installs it too,
also if it is in a folder of its own.

- If the loader is listed as an option, leave it on, unless another loader already does its work.
- If two mods bring different loaders with the same file name, SnowMan installs one of them under another name that it also
  works with. **Check conflicts** shows this under **Solved by SnowMan**. If none of them can get another name, this is
  listed as a conflict, and the lower mod wins.
- If two mods bring the same loader, the newer one is used for both where SnowMan can tell.
- If SnowMan cannot tell where a file with program code belongs, it leaves it out and says so in the mod's details.

## Mods that replace a complete game file

They are often made for an old version of the game.

## Mods that cannot be installed

Tools, save games and 3D sources stay in the list with the reason.
