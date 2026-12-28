# Spec 22: Mods whose loaders have the same name

Builds on [spec 13](spec-13-snowrunner-mod-manager.md).

## Goal

Mods with program code bring a loader: a DLL with the name of a Windows library that the game uses, such
as `dinput8.dll`. If two mods bring different loaders under one name, only one of them could start.
SnowMan gives one of them another name, so that both work. The player does nothing.

## Acceptance criteria

- **AC-01** If two active mods want the same name for different loaders, and one of the loaders can work
  under a free name, it gets that name. As many loaders as possible are installed. The load order only
  decides who loses if not all can be.
- **AC-02** A loader is moved only if all of this is true:
  - `SnowRunner.exe` itself loads a library of the new name at its start.
  - The loader has every function that the game, its libraries and those of the mods need from it.
  - The texts of a mod that brings this loader mention the new name.
  - No file of these mods goes by the loader's name, such as `dinput8.ini`.
  - It is not the Ultimate ASI Loader.
- **AC-03** The new names are `version.dll`, `winmm.dll` and `powrprof.dll`, in this order. A name that a
  mod uses, or that is taken in the game's folder, is not given.
- **AC-04** If two mods bring the same loader, one is enough. The newer one is used where that can be told.
- **AC-05** A loader that the player put in the game's folder keeps its name, and a mod's loader moves. If
  it is a newer version of the mod's loader, it is used for the mod too. If the mod's
  loader cannot move, or another mod needs the name, a mod replaces the player's file during the
  session as before, and SnowMan says so.
- **AC-06** If nothing can be moved, the last mod wins as before and **Check conflicts** lists it.
- **AC-07** **Check conflicts** and SnowMan's log say what was solved.
- **AC-08** Restoring removes the file under its new name.

## Decisions

- Every way to give the three names away is tried, and the best one taken. Deciding one loader after the
  other left some without a name in some load orders.
- The names are decided at every start, not stored. They depend on which mods are on.
- DLLs are only read, never loaded or run.
- The functions alone are not enough evidence. The Ultimate ASI Loader has those of `version.dll`, but
  the game from Steam then crashes at its start. That comes from Walk Mode's readme. It is recognised by
  its setting `DontLoadFromDllMain`, which versions 4.68 (2022) to 10.1.4 (2026) all have,
  the older ones in lower case.
- Neither are the texts. CargoStrap's mention `dinput8.dll` only to say that it should be deleted. That
  name is never given, because the game from the Epic Games Store does not start with some such loaders.
- Names of graphics libraries (`dxgi.dll`, `d3d11.dll`) are never given either: ReShade and similar
  programs depend on which one they are.
- Two loaders are the same if one has all the functions of the other that are not Windows' own, such as
  `SnowRunnerModLoader`. The one with all functions of the other and more is the newer one.
- If a library cannot be read, nothing is moved: what it needs is then unknown.

## Tests

`pe.rs`, `proxy_loaders_tests.rs` and `app_tests.rs`. `real_loaders` checks the rules on the game and real
loaders, and is run by hand.
