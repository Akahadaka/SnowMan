# SnowMan user guide

SnowMan is a mod manager for SnowRunner on Windows (Steam and Epic). It works like r2modman: pick a
profile, install mods, click **Start modded**. Your game folder goes back to normal when you stop playing.

## First start

1. SnowMan looks for the game on Steam and Epic (old and new launcher). If it finds nothing, choose the folder that holds `en_us` and `Sources`.
   If you have the game on both, SnowMan asks which one to use first.
2. To browse mods online, open **Settings** and add a mod.io API key (free, from
   <https://mod.io/me/access>). Some builds include a key, and then there is nothing to do. Signing in
   by email is optional. Without a key you can still import files you downloaded yourself.

## Every day

| You want to | Do this |
|---|---|
| Install a mod | **Online** > find it > **Install**. Dependencies come with it |
| Install a file you downloaded | **Installed mods** > **Import** > **Import file…** (zip, rar, 7z or pak), also for [mods from Nexus Mods](#mods-from-nexus-mods) |
| Keep mods you got inside the game | **Installed mods** > **Import** > **Import mods from the game** |
| Choose a mod's options | Click **options to choose** in its row. What the author says about them is shown beside them |
| Change which mod wins | Move it down the list. Later mods win |
| See what mods do to each other | **Installed mods** > **Check conflicts** |
| Play with mods | **Start modded** |
| Play without mods | **Start vanilla**. Mods you switched on in the game itself are off for that session too |
| Use the game's own mod browser | Do it in a vanilla session. Changes made there in a modded session are not kept |
| Keep mods up to date | **Installed mods** > **Update all**. SnowMan refreshes its list of online mods once a day |
| Keep a mod at its version | Click the pin in its row. No update changes it in this profile, whichever profile you update from |
| Go back to an older version | Open the mod's details with the arrow in its row, then **Other versions…**. This pins it, in this profile only |
| Undo a disaster in the game | **Saves** > find the last good save > **Go back to this save**, then quit the game |
| Play together with the same mods | **Manage profiles** > **Share**. Send the code or the file to the others |
| Use a profile that you were sent | Open the `.snowman` file, or **Manage profiles** > **Import** and paste the code |
| Get the newest version of a shared profile | Open the newer file or code in the same way, and choose **Update** |
| Get a profile back | **Manage profiles** > **Earlier copies** > **Restore**. This makes a new profile |

You can close SnowMan's window while you play. SnowMan goes on without it, restores the game when the game closes,
and then quits. Open SnowMan again to get the window back. If SnowMan or the PC stops in the middle, open SnowMan
again and it finishes the job.

## Mods from Nexus Mods

SnowMan cannot download from Nexus Mods, but it installs what you download there yourself.

1. Download the mod in your browser and choose **Installed mods** > **Import** > **Import file…**.
2. Paste the address of the mod's page if you like. The mod's details then get the button **View on Nexus
   Mods**, and friends who import your profile get the link. You can add, change or remove it later there.
3. If you had an older version, choose it under **This is**. The new file takes its place in every profile,
   with the same order, switch and options. If the new file cannot be installed, the old mod stays.

SnowMan does not know whether a mod has a newer version there. Look at its page now and then.

## Going back to an earlier save

The game keeps only the latest save of each slot. SnowMan copies every save the game makes while SnowMan runs, with or
without mods, so you can go back to the one from before a bug threw your truck into the air.

1. Open **Saves**. Each slot has its own list, with the time, map, rank and money of each save.
2. Click **Go back to this save** at the last good one.
3. If the game is running, quit it in any way you like. SnowMan waits until it has closed, and about half a minute more,
   so that Steam or Epic can finish uploading. The game reads its saves only when it starts, so it cannot be done
   while you play.
4. Start the game again. If the save is still broken, go back to the next older one.

What you undo is kept as a copy too, marked **Undone**, so you can change your mind. Good to know:

- **Keep the last save** names a copy and keeps it for good. SnowMan thins out the others: it keeps the newest 100 of each
  slot, then one per 10 minutes of a week of play, then one a day.
- A line in the list shows where your mods changed. SnowMan warns you if a save used mods that are off now, because the
  game can then remove their trucks. It does not switch mods for you.
- If the store asks about cloud files at the next start, choose the ones on this PC.
- Keep SnowMan open when you start the game after going back. Steam can bring back the newer state of a map that the older
  save had not visited yet, and SnowMan removes it again.
- This is about saves on this PC. What going back does for guests in co-op is unknown.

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

## The game on both Steam and Epic

SnowMan lists every installation it finds. **Game**, above the profile, says which one it works on. Switch there. That
changes no game file.

- Your mods and profiles are shared, so you download a mod once. Each game remembers the profile you last used with it.
- One modded game at a time. SnowMan does not start one while the other runs.
- Steam and Epic share one Mods folder. If the other game is still open when you stop playing, SnowMan puts back the
  game you played at once, and tidies that folder when the other one is closed. Leave SnowMan open until then.
- A new installation has to run once without mods before SnowMan can switch on .pak mods in it.
- A copy that is not found by itself: **Settings** > **Add a folder…**. If you move it, use **Change folder…** there.

## Playing together

An imported profile has the same mods, versions, load order and options as the one that was shared.
Nobody needs a mod.io account for it. SnowMan tells you about the exceptions:

- Mods that were imported from a file. SnowMan cannot download them. If you entered a mod's page on Nexus
  Mods, the others get a link to it; send the files of the other ones along. It is best to import these
  files before the profile: SnowMan recognises them and gives them the shared order and options. After an
  import without them, get the files, then import the code again and update the profile. A mod without a
  page that was imported from a folder, or by an older SnowMan, cannot be recognised: enter its page or
  import its file again before you share the profile.
- Mods of yours from the same page as a shared one. SnowMan uses them, but asks you to compare the files.
- Versions that the author has deleted. SnowMan then takes the newest one.
- Mods with program code and complete game files stay off until each player turns them on.

The first import makes a new profile and leaves your others as they are. Mods that were pinned in the shared
profile are pinned in yours too. The rest changes when you update, so pin what has to stay the same
before you share, or share the profile again after updating.

### A newer version of a shared profile

When somebody has changed the profile, they share it again. SnowMan recognises it, also if the file or the
profile was renamed, and shows what will change. You can then:

- **Update** it, or **make it match the shared profile** if you have changed something yourself. You then have
  exactly what the others have, which is best for playing together.
- **Merge** both. This takes what is new and keeps your own changes. Where you and the other player have changed the
  same thing, theirs counts. Your own mods load before the shared ones. The others need the same mods to play
  with you, so share the result with them.
- **Make a new profile** and leave the one you have alone.

If a mod that you imported from a file has another file in the shared profile, SnowMan says so, but you have to fetch it
yourself. While a profile is being updated, you cannot change its mods.

SnowMan warns you if the file is older than what you have. A profile that you imported before this was
possible, or that only has the same name, can be updated too. Look at the list of changes first: SnowMan cannot tell then
which of the differences are yours.

When you share a profile that you have imported, it still lists the mods that you could not get, and code that SnowMan
left off counts as on. Your friends do not lose them that way.

### Earlier copies

SnowMan copies a profile before it is updated from a shared one or deleted, and otherwise before a change, once
an hour at most. **Earlier copies** on the Profiles page lists them. The newest 10 of each profile stay, and
before that the last one of each day for 60 days.

A copy holds the list of mods with their versions, order and options, not the mods themselves. Restoring it
downloads what is missing. A mod that you imported from a file and have uninstalled since has to be imported
again.

## Versions

Each profile knows which version of a mod it uses. Updating a mod, or installing its newest version in
another profile, changes it in every profile that has it, except where it is pinned. Unpin a mod to be offered updates again, or choose the newest version.

- A pin covers that mod only. Pin the mods it needs too if they have to stay the same.
- An older version may not suit the current game. SnowMan cannot check that.
- The list of versions comes from mod.io and needs an API key or a sign-in. Pinning does not.
- SnowMan deletes versions that no profile uses. It asks first if you had pinned that version, because
  the author may have removed it from mod.io.
- If you subscribed to a mod in the game itself, the game uses its own copy and keeps that up to date.
  If that is another version than the one you pinned, **Start modded** stops and says so. Unsubscribe in
  the game, or unpin the mod.
- Mods that you imported from a file have no other versions. To update one, import the newer file and
  choose under **This is** which mod it is a new version of.

## When the game is updated

An update replaces the files that mods are in. While Steam has one waiting, **Start modded** is off:
let Steam install it first. If Steam starts updating anyway, SnowMan takes the mods out. Steam may
then start the game by itself, without mods: close it and press **Start modded** again.
SnowMan then checks by itself how your mods fit the new version, so there is no need to reinstall them.
SnowMan cannot see waiting updates from the Epic Games Store.

## Mods that start switched off

- **Mods with program code** (`.dll`, `.asi`, `.addon`). They run as part of the game with full access to your
  PC, and antivirus software may block them. Only switch one on if you trust its author.
  Such a mod needs a loader, a DLL that starts it together with the game. If the download has one,
  SnowMan installs it too, also if it is in a folder of its own. If the loader is then listed as an
  option, leave it on, unless another loader already does its work. If SnowMan cannot tell where a file
  with program code belongs, it leaves it out and says so in the mod's details.
  If two mods bring different loaders with the same file name, SnowMan installs one of them under another
  name that it also works with. **Check conflicts** shows this under **Solved by SnowMan**. If
  none of them can get another name, this is listed as a conflict, and the lower mod wins. If two mods
  bring the same loader, the newer one is used for both where SnowMan can tell.
- **Mods that replace a complete game file.** They are often made for an old version of the game.

Mods that cannot be installed (tools, save games, 3D sources) stay in the list with the reason.

## ReShade and its add-ons

Some mods, such as wider menus or DLSS, are add-ons for ReShade (`.addon`, `.addon64`). SnowMan installs them, but not
ReShade itself: get that from <https://reshade.me> and install it for `SnowRunner.exe`, with DirectX 10/11/12.

There are two versions of it, and only the one **with full add-on support** loads add-ons. The normal one skips them
without a message. SnowMan tells them apart, and says beside **Start modded** if an add-on is on that will do nothing.

Settings that you change in the game stay, also when you import a newer version of the add-on. If you installed ReShade
yourself, SnowMan leaves its settings alone.

A mod can also change the settings of the game itself, and those stay when you play without it. SnowMan does not put them
back, as you may have changed them yourself. Luma, for example, saves its **Rendering Resolution** with the game's video
settings: set it to native before you stop using Luma. A mod's readme usually says so.

## Logs

**Logs** shows what SnowMan, your mods and the game wrote down, so there is no need to look for the
files. SnowMan names the mod that a log belongs to when it can tell. Lines that look like a problem are
marked, and **Only problems** hides the rest. The page follows a log while the game writes to it.

Mods make their logs while you play, so a mod that never ran has none. Of a very long log, only the
last part is shown. If you have the game on both Steam and Epic, the logs of mods are those of the game chosen above
the profile.

## Files that mods make

Some mods write settings, logs or compiled shaders into a folder of their own beside the game. SnowMan takes that folder
out with the mod, keeps these files in its data folder under `made-by-mods`, and puts them back when you next play with
the mod. Files that a mod writes directly beside `SnowRunner.exe` stay there, except those of ReShade.

## Troubleshooting

| Problem | What to do |
|---|---|
| A mod does nothing | Check it is switched on and not overruled by a later mod. It may also be made for an older game version: mods with program code say so in their log, see **Logs** |
| A ReShade add-on does nothing | Install the ReShade version **with full add-on support** from <https://reshade.me>, see [ReShade and its add-ons](#reshade-and-its-add-ons) |
| Truck or map mods (.pak) do not show up | See whether **Settings** says that the game does not use the chosen mods folder |
| **Waiting for the other game** | Close the other SnowRunner. SnowMan then tidies the Mods folder by itself |
| The game does not start | Start vanilla. If that works, switch off half of the mods at a time to find the cause |
| Epic reports a **Cloud sync conflict** when you start modded | Choose **Use local saves**, unless you have played on another PC since. SnowMan has just switched your mods on in a file that Epic syncs with your saves. With the cloud copy, .pak mods may not load |
| **Restore game files** is offered | Something kept a game file open. Close the game and click it |
| Restoring keeps failing | Connect the drive with the game under its old letter. If it is gone for good, choose **It cannot be restored…** and let the store verify the game |
| Files still look wrong | Steam: Properties > Installed Files > Verify. Epic has a Verify button too, in the options of the game in your library. SnowMan notices the new files |
| Asking for help | Include the log of the mod, or SnowMan's own. **Logs** > **Copy** or **Show in folder** |

Besides the copies on the **Saves** page, SnowMan puts all your saves into a zip file before every modded session, and keeps the last 10 copies for each account. They are
in its data folder, under `backups/saves`. Copies made by an older SnowMan lie there without a folder of their own, and are
not deleted any more.
Mods that add content can leave traces in a save, so keep a copy before removing such a mod.
