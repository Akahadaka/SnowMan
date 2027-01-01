import type {
  AppState,
  CatalogMod,
  InstallPlan,
  Installation,
  LibraryMod,
  PlanComponent,
  Settings,
  StoreId,
  Strategy,
  UsageData,
  CrashReportState,
} from './backend.types';

const COLOURS = ['#355c7d', '#6c5b7b', '#8a5a44', '#4f7942', '#7a6a4f', '#46647a'];

function thumbnail(index: number): string {
  const colour = COLOURS[index % COLOURS.length];
  const peak = 40 + ((index * 17) % 60);
  return `data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><rect width="320" height="180" fill="${colour}"/><path d="M0 180L${peak} 70l60 60 70-90 130 140z" fill="#fff" opacity=".35"/><rect x="${peak + 60}" y="120" width="90" height="34" rx="4" fill="#1d232a"/><rect x="${peak + 120}" y="100" width="36" height="54" rx="4" fill="#1d232a"/><circle cx="${peak + 80}" cy="156" r="12"/><circle cx="${peak + 136}" cy="156" r="12"/></svg>`,
  )}`;
}

const component = (patch: Partial<PlanComponent> & Pick<PlanComponent, 'id'>): PlanComponent => ({
  label: patch.id,
  kind: 'base',
  group: '',
  strategy: 'pakOverlay',
  defaultOn: true,
  fileCount: 12,
  targets: ['initial.pak'],
  ...patch,
});

export function planFor(strategy: Strategy, patch: Partial<InstallPlan> = {}): InstallPlan {
  const targets: Record<Strategy, string[]> = {
    pakOverlay: ['initial.pak'],
    modioPak: ['.modio\\mods'],
    wholePak: ['initial.pak'],
    gameDir: ['Sources\\Bin'],
    unsupported: [],
  };
  return {
    strategy,
    components:
      strategy === 'unsupported'
        ? []
        : [component({ id: 'base', label: 'Mod files', strategy, targets: targets[strategy] })],
    confidence: 0.95,
    warnings: [],
    readme: '',
    optIn: strategy === 'wholePak',
    ...patch,
  };
}

const ENGINE_NOTES =
  'Pick one. All of them also raise fuel use, so plan your route. Realistic is what most people want; Strong is for the heavy trailers in the north. Unlimited is mostly there for videos. You can switch at any time, without starting a new game or losing your trucks.';

const TRUCK_BUNDLE = planFor('pakOverlay', {
  components: [
    component({ id: 'base', label: 'Core truck changes', fileCount: 38 }),
    component({
      id: 'lights',
      label: 'Brighter headlights',
      kind: 'addon',
      defaultOn: false,
      notes: 'Doubles the range of every headlight.',
    }),
    component({
      id: 'textures',
      label: 'High-resolution textures',
      kind: 'addon',
      fileCount: 96,
      targets: ['shared_textures.pak'],
    }),
    component({
      id: 'mild',
      label: 'Realistic (+10%)',
      kind: 'variant',
      group: 'Engine power',
      notes: ENGINE_NOTES,
    }),
    component({
      id: 'strong',
      label: 'Strong (+50%)',
      kind: 'variant',
      group: 'Engine power',
      defaultOn: false,
      notes: ENGINE_NOTES,
    }),
    component({
      id: 'silly',
      label: 'Unlimited',
      kind: 'variant',
      group: 'Engine power',
      defaultOn: false,
      notes: ENGINE_NOTES,
    }),
  ],
  warnings: ['3 files were left out because the game has nothing that matches them.'],
  readme:
    'TRUCK TWEAKS BUNDLE v2.4\n\n1. Open initial.pak with WinRAR\n2. Drag the [media] folder in\n3. Pick ONE engine folder\n\nBack up your files first!\n' +
    '\nEvery truck gets a better gearbox, a wider steering angle and stiffer springs.'.repeat(12),
});

interface SampleMod {
  name: string;
  author: string;
  strategy: Strategy;
  /** Not from mod.io but from a file. */
  isImported?: true;
  patch?: Partial<LibraryMod>;
}

const SAMPLE_LIBRARY: SampleMod[] = [
  {
    name: 'Realistic Engines',
    author: 'IronHauler',
    strategy: 'pakOverlay',
    patch: { updateAvailable: true },
  },
  { name: 'Longer Winch', author: 'mudlark', strategy: 'pakOverlay' },
  {
    name: 'Mud &amp; Tyres Overhaul',
    author: 'Ivan D.',
    strategy: 'pakOverlay',
    patch: { updateAvailable: true },
  },
  {
    name: 'Truck Tweaks Bundle',
    author: 'northroad',
    strategy: 'pakOverlay',
    patch: { plan: TRUCK_BUNDLE },
  },
  { name: 'Kenworth 963 &#39;Legacy&#39; Edition', author: 'BigRigModding', strategy: 'modioPak' },
  {
    name: 'Clear Skies ReShade With a Remarkably Long Name That Will Not Fit on One Line',
    author: 'shade_runner',
    strategy: 'gameDir',
  },
  {
    name: 'Season 4 Full Pak',
    author: 'oldtimer',
    strategy: 'wholePak',
    patch: {
      plan: planFor('wholePak', {
        components: [
          component({
            id: 'whole',
            label: 'Replacement initial.pak',
            kind: 'addon',
            strategy: 'wholePak',
            defaultOn: false,
            fileCount: 1840,
          }),
        ],
        warnings: [
          'This mod replaces 1840 game files, some of which no longer exist. It is probably older than your game and may undo newer content.',
        ],
      }),
    },
  },
  {
    name: 'Save Game Editor',
    author: 'toolbox',
    strategy: 'unsupported',
    patch: {
      plan: planFor('unsupported', {
        warnings: ['This is a Windows program, not a mod. SnowMan does not run or install tools.'],
      }),
    },
  },
  {
    name: 'Ultrawide HUD 1.0',
    author: '',
    strategy: 'gameDir',
    isImported: true,
    patch: {
      page: 'https://www.nexusmods.com/snowrunner/mods/81',
      plan: planFor('gameDir', {
        optIn: true,
        warnings: [
          'This is an add-on for ReShade. It needs the ReShade version with full add-on support in the game folder.',
        ],
      }),
    },
  },
];

function createLibrary(): LibraryMod[] {
  return SAMPLE_LIBRARY.map(({ name, author, strategy, isImported, patch }, index) => ({
    key: isImported ? `local-${index}` : `modio-${1000 + index}`,
    name,
    summary: 'Sample mod for trying the interface.',
    author,
    modioId: isImported ? 0 : 1000 + index,
    fileId: isImported ? 0 : 5000 + index,
    version: isImported ? '' : `1.${index}`,
    thumbnailUrl: isImported ? '' : thumbnail(index),
    profileUrl: isImported ? '' : 'https://mod.io/g/snowrunner',
    tags: index % 2 ? ['Truck'] : ['Tweaks'],
    installedAt: '2026-01-04T10:00:00Z',
    sizeBytes: (index + 1) * 7_400_000,
    plan: planFor(strategy),
    updateAvailable: false,
    ...patch,
  }));
}

const FAKE_MODS_PATH = 'C:\\Users\\driver\\Documents\\My Games\\SnowRunner\\base\\Mods';

const FAKE_STEAM: Installation = {
  id: 'steam',
  store: 'steam',
  installPath: 'D:\\SteamLibrary\\steamapps\\common\\SnowRunner',
  name: 'Steam',
  phrase: 'the Steam game',
  isFound: true,
  isDetected: true,
};
const FAKE_EPIC: Installation = {
  ...FAKE_STEAM,
  id: 'epic',
  store: 'epic',
  installPath: 'C:\\Program Files\\Epic Games\\SnowRunner',
  name: 'Epic',
  phrase: 'the Epic game',
};
/** What a search for the game finds. */
export const FAKE_INSTALLATIONS: readonly Installation[] = [FAKE_STEAM, FAKE_EPIC];

/** Two from Steam, and one from no store. */
const FAKE_COPIES = nameInstallations([
  FAKE_STEAM,
  {
    ...FAKE_STEAM,
    id: 'second',
    installPath: 'F:\\Backup\\VeryLongFolderNameWithoutAnySpaces\\SnowRunner',
    isDetected: false,
    isFound: false,
  },
  {
    ...FAKE_STEAM,
    id: 'copy',
    store: 'other',
    installPath: 'E:\\OldSteamLibrary\\steamapps\\common\\SnowRunner',
  },
]);

/** Names them as the backend does. */
export function nameInstallations(games: readonly Installation[]): Installation[] {
  const names: Record<StoreId, string> = { steam: 'Steam', epic: 'Epic', other: 'Other' };
  return games.map((game) => {
    const store = names[game.store];
    const isAlone = games.filter((other) => other.store === game.store).length === 1;
    const isClear = isAlone && (game.store !== 'other' || games.length === 1);
    const phrase = game.store === 'other' ? 'the game' : `the ${store} game`;
    return {
      ...game,
      name: isClear ? store : `${store} (${game.installPath})`,
      phrase: isAlone && game.store !== 'other' ? phrase : `${phrase} in ${game.installPath}`,
    };
  });
}

/** The settings that belong to one installation, before the player changes them. */
export function createFakeGameSettings(
  game?: Installation,
): Pick<Settings, 'store' | 'installPath' | 'profileConfigPath' | 'launchMode'> {
  const profileConfigPaths: Record<StoreId, string> = {
    steam: 'C:\\Program Files (x86)\\Steam\\userdata\\1234567\\1465360\\remote\\user_profile.cfg',
    epic: 'C:\\Users\\driver\\Documents\\My Games\\SnowRunner\\base\\storage\\user_profile.dat',
    other: '',
  };
  return {
    store: game?.store ?? 'steam',
    installPath: game?.installPath ?? '',
    profileConfigPath: game ? profileConfigPaths[game.store] : '',
    launchMode: 'store',
  };
}

function createFakeUsage(scenario: string): UsageData | null {
  if (!['notice', 'unanswered', 'unsaved'].includes(scenario)) {
    return null;
  }
  const id = scenario === 'notice' ? '' : '1234567890.987654321';
  return { isOn: true, isSending: scenario !== 'notice', isNoticeDue: true, id, formerId: '' };
}

function createFakeCrashReports(scenario: string): CrashReportState | null {
  const usage = createFakeUsage(scenario);
  return usage && { isOn: true, isSending: usage.isSending, isNoticeDue: true };
}

export function createFakeState(scenario: string): AppState {
  const library = scenario === 'empty' ? [] : createLibrary();
  const isBroken = scenario === 'broken';
  const isWaiting = scenario === 'waiting';
  const hasSession = scenario === 'running' || isWaiting;
  const installations =
    scenario === 'setup'
      ? []
      : ['two', 'choose', 'foreign'].includes(scenario) || isWaiting
        ? [...FAKE_INSTALLATIONS]
        : scenario === 'copies'
          ? FAKE_COPIES
          : [{ ...FAKE_STEAM, isFound: !isBroken }];
  const active = scenario === 'choose' ? undefined : installations.at(0);

  return {
    installations,
    activeInstallationId: active?.id ?? '',
    settings: {
      ...createFakeGameSettings(active),
      modsPath: installations.length ? FAKE_MODS_PATH : '',
      smartMerge: true,
      backupSaves: true,
      copySaves: true,
    },
    profiles: [
      {
        id: 'default',
        name: 'Default',
        createdAt: '2025-12-01T09:00:00Z',
        mods: library.map((mod, index) => ({
          key: mod.key,
          fileId: mod.fileId,
          pinned: index === 2,
          enabled: index !== 4 && index !== 7,
          selected: null,
        })),
      },
      {
        id: 'coop',
        name: 'Co-op with friends',
        createdAt: '2025-12-20T19:30:00Z',
        mods: library.slice(0, 2).map((mod) => ({
          key: mod.key,
          fileId: mod.fileId,
          pinned: mod === library[0],
          enabled: true,
          selected: null,
        })),
      },
    ],
    activeProfileId: 'default',
    library,
    session: {
      phase: isWaiting ? 'waiting' : hasSession ? 'running' : 'idle',
      modded: hasSession,
      message: isWaiting
        ? 'The Steam game is back to normal. SnowMan tidies the Mods folder when the Epic game is closed.'
        : '',
      game: active?.name ?? '',
      phrase: active?.phrase ?? 'the game',
    },
    account: {
      signedIn: false,
      email: '',
      hasApiKey: scenario !== 'empty' && scenario !== 'setup',
    },
    gameReady: !!active && !isBroken,
    modsPathProblem: '',
    reshadeProblem:
      scenario === 'reshade' ? { kind: 'normalBuild', mods: ['Ultrawide HUD 1.0'] } : null,
    gameUpdate: scenario === 'updating' ? 'running' : scenario === 'update' ? 'waiting' : 'none',
    gameProblem: isBroken ? 'initial.pak was not found in the game folder.' : '',
    dataPath: 'C:\\Users\\driver\\AppData\\Roaming\\SnowMan',
    needsRestore: scenario === 'unrestored' || scenario === 'untidy',
    onlyModsFolderLeft: scenario === 'untidy',
    revision: 0,
    usage: createFakeUsage(scenario),
    crashReports: createFakeCrashReports(scenario),
    appVersion: '0.2.0-dev',
  };
}

const WORDS = [
  ['Heavy', 'Arctic', 'Siberian', 'Rusty', 'Ultimate', 'Better', 'Realistic', 'Classic'],
  ['Hauler', 'Scout', 'Trailer', 'Winch', 'Tyres', 'Crane', 'Engine', 'Headlights', 'Sounds'],
  ['Pack', 'Overhaul', 'Tweaks', 'Edition', '&amp; Friends', 'Redux', 'Mk II'],
];
const TAGS = ['Truck', 'Scout', 'Trailer', 'Tweaks', 'Sound', 'Tyres', 'Map', 'Graphics'];
const MORE_TAGS = ['Manual install', 'Co-op', 'Off-road', 'Military', 'Heavy', 'Real brand'];

export function createFakeCatalog(): CatalogMod[] {
  const installed: Partial<CatalogMod>[] = createLibrary().map((mod) => ({
    modioId: mod.modioId,
    name: mod.name,
    author: mod.author,
    // The newest version, which is another one where an update is available.
    fileId: mod.fileId + (mod.updateAvailable ? 1000 : 0),
    version: mod.updateAvailable ? '2.0' : mod.version,
  }));

  return Array.from({ length: 130 }, (_, index) => {
    const [first, second, third] = WORDS.map((words, i) => words[(index * (i + 3)) % words.length]);
    return {
      modioId: 1000 + index,
      name: index === 12 ? 'Broken Download' : `${first} ${second} ${third}`,
      summary:
        'Adds new suspension, engines &amp; tyres tuned for deep mud. Balanced for the base game and made to work alongside other truck mods.',
      author: ['northroad', 'mudlark', 'IronHauler', 'shade_runner'][index % 4],
      profileUrl: 'https://mod.io/g/snowrunner',
      thumbnailUrl: thumbnail(index),
      fileId: 5000 + index,
      version: `1.${index % 9}`,
      fileSize: ((index * 37) % 400) * 1_000_000 + 250_000,
      tags: [
        TAGS[index % TAGS.length],
        MORE_TAGS[index % MORE_TAGS.length],
        ...(index % 5 === 0 ? ['Dually wheels', 'Season 14'] : []),
      ],
      dateUpdated: 1_765_000_000 - index * 260_000,
      downloads: 900_000 - index * 6_731,
      subscribers: 300_000 - index * 1_931,
      manual: index % 4 === 0,
      installable: index !== 13,
      ...installed[index],
    };
  });
}
