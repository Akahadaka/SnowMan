---
title: Troubleshooting
description: What to do when a mod, the game or a restore does not work.
---

| Problem | What to do |
|---|---|
| A mod does nothing | Check it is switched on and not overruled by a later mod. It may also be made for an older game version: mods with program code say so in their log, see [Logs](/docs/logs/) |
| A ReShade add-on does nothing | Install the ReShade version **with full add-on support** from <https://reshade.me>, see [ReShade and its add-ons](/docs/reshade-add-ons/) |
| Truck or map mods (.pak) do not show up | See whether **Settings** says that the game does not use the chosen mods folder |
| **Waiting for the other game** | Close the other SnowRunner. SnowMan then tidies the Mods folder by itself |
| The game does not start | Start vanilla. If that works, switch off half of the mods at a time to find the cause |
| Epic reports a **Cloud sync conflict** when you start modded | Choose **Use local saves**, unless you have played on another PC since. SnowMan has just switched your mods on in a file that Epic syncs with your saves. With the cloud copy, .pak mods may not load |
| **Restore game files** is offered | Something kept a game file open. Close the game and click it |
| Restoring keeps failing | Connect the drive with the game under its old letter. If it is gone for good, choose **It cannot be restored…** and let the store verify the game |
| Files still look wrong | Steam: Properties > Installed Files > Verify. Epic has a Verify button too, in the options of the game in your library. SnowMan notices the new files |
| **SnowMan's list of mods** cannot be reached or is not available | You can still use the last list and everything you have installed. Try again later. If you cannot wait, get a free API key from <https://mod.io/me/access> and save it in **Settings** > **mod.io** > **Advanced**. SnowMan then asks mod.io directly |
| Asking for help | Include the log of the mod, or SnowMan's own. **Logs** > **Copy** or **Show in folder** |
