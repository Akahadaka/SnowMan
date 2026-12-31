/**
 * What SnowMan sends, in words. Settings shows all of it, so a new event or field needs a line
 * here, and the notice then has to be shown again (its number in the backend).
 */
export const USAGE_EVENTS: readonly { name: string; text: string }[] = [
  {
    name: 'app_opened',
    text: 'SnowMan was opened: with or without a window, whether your games are from Steam or Epic, and roughly how many mods your profile has.',
  },
  {
    name: 'mod_installed',
    text: 'A mod was installed or updated: from mod.io, a file or the game, and whether it worked. Not which mod.',
  },
  {
    name: 'game_started',
    text: 'You started the game from SnowMan: from Steam, Epic or neither, with or without mods, and whether it worked.',
  },
  {
    name: 'save_restored',
    text: 'You went back to an earlier save, and whether it worked.',
  },
  {
    name: 'problem_met',
    text: 'Something failed: restoring the game’s files, refreshing the list of online mods, or signing in to mod.io.',
  },
];

export const SENT_WITH_EACH_EVENT: readonly string[] = [
  'A random id for this copy of SnowMan, and a random number for each time it runs.',
  'The version of SnowMan, and whether you have Windows 10 or 11.',
  'The country that is set in Windows under Region.',
  'How much time has passed since the event before, up to 5 minutes. Google also notes when each event arrives.',
];

export const NEVER_SENT =
  'Your name or email address, the names of your PC and Windows user, hardware numbers, your Steam, Epic or mod.io id, folders, saves, profile names, searches, logs, error messages, and which mods you have.';
