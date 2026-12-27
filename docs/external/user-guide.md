# SnowMan user guide

SnowMan is a mod manager for SnowRunner on Windows (Steam and Epic). It works like r2modman: pick a
profile, install mods, click **Start modded**. Your game folder goes back to normal when you stop playing.

## First start

1. SnowMan looks for the game. If it finds nothing, choose the folder that holds `en_us` and `Sources`.
2. To browse mods online, open **Settings** and add a mod.io API key (free, from
   <https://mod.io/me/access>). Some builds include a key, and then there is nothing to do. Signing in
   by email is optional. Without a key you can still import files you downloaded yourself.

## Every day

| You want to | Do this |
|---|---|
| Install a mod | **Online** > find it > **Install**. Dependencies come with it |
| Install a file you downloaded | **Installed mods** > **Import** > **Import file…** (zip, rar, 7z or pak) |
| Keep mods you got inside the game | **Installed mods** > **Import** > **Import mods from the game** |
| Choose between variants | Open the mod's options. One variant is on, extras are off |
| Change which mod wins | Move it down the list. Later mods win |
| See what mods do to each other | **Installed mods** > **Check conflicts** |
| Play with mods | **Start modded** |
| Play without mods | **Start vanilla**. Mods you switched on in the game itself are off for that session too |
| Use the game's own mod browser | Do it in a vanilla session. Changes made there in a modded session are not kept |
| Keep mods up to date | **Installed mods** > **Update all**. SnowMan refreshes its list of online mods once a day |
| Share your setup | **Manage profiles**, export the profile and send the code |

Keep SnowMan open while you play. It restores the game when the game closes. If SnowMan or the PC
stops in the middle, open SnowMan again and it finishes the job.

## Mods that start switched off

- **Mods with program code** (`.dll`, `.asi`). They run as part of the game with full access to your
  PC, and antivirus software may block them. Only switch one on if you trust its author.
- **Mods that replace a complete game file.** They are often made for an old version of the game.

Mods that cannot be installed (tools, save games, 3D sources) stay in the list with the reason.

## Troubleshooting

| Problem | What to do |
|---|---|
| A mod does nothing | Check it is switched on and not overruled by a later mod. It may also be made for an older game version |
| The game does not start | Start vanilla. If that works, switch off half of the mods at a time to find the cause |
| **Restore game files** is offered | Something kept a game file open. Close the game and click it |
| Restoring keeps failing | Connect the drive with the game under its old letter. If it is gone for good, choose **It cannot be restored…** and let Steam verify the game |
| Files still look wrong | Steam: Properties > Installed Files > Verify. SnowMan notices the new files |
| Asking for help | **Help** shows the log. Include it |

SnowMan copies your save games before every modded session. The copies are in its data folder.
Mods that add content can leave traces in a save, so keep a copy before removing such a mod.
