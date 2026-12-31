---
title: ReShade and its add-ons
description: What ReShade add-ons need to work, and which settings stay in the game.
---

Some mods, such as wider menus or DLSS, are add-ons for ReShade (`.addon`, `.addon64`). SnowMan installs them, but not
ReShade itself: get that from <https://reshade.me> and install it for `SnowRunner.exe`, with DirectX 10/11/12.

## The right version of ReShade

There are two versions of it, and only the one **with full add-on support** loads add-ons. The normal one skips them
without a message. SnowMan tells them apart, and says beside **Start modded** if an add-on is on that will do nothing.

## Settings that stay

Settings that you change in the game stay, also when you import a newer version of the add-on. If you installed ReShade
yourself, SnowMan leaves its settings alone.

A mod can also change the settings of the game itself, and those stay when you play without it. SnowMan does not put them
back, as you may have changed them yourself. Luma, for example, saves its **Rendering Resolution** with the game's video
settings: set it to native before you stop using Luma. A mod's readme usually says so.
