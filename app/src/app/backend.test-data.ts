import type { AppState, Installation, LibraryMod, ProfileMod } from './backend.types';

export function createTestMod(key: string, patch: Partial<LibraryMod> = {}): LibraryMod {
  return {
    key,
    name: key,
    summary: '',
    author: 'Someone',
    modioId: 0,
    fileId: 0,
    version: '1.0',
    thumbnailUrl: '',
    profileUrl: '',
    tags: [],
    installedAt: '2026-01-01T00:00:00Z',
    sizeBytes: 1,
    plan: {
      strategy: 'pakOverlay',
      components: [],
      confidence: 1,
      warnings: [],
      readme: '',
      optIn: false,
    },
    updateAvailable: false,
    ...patch,
  };
}

/** What a profile holds that uses this mod. */
export function createTestEntry(mod: LibraryMod): ProfileMod {
  return { key: mod.key, fileId: mod.fileId, pinned: false, enabled: true, selected: null };
}

export const steamGame: Installation = {
  id: 'steam-1',
  store: 'steam',
  installPath: 'C:\\Games\\SnowRunner',
  name: 'Steam',
  phrase: 'the Steam game',
  isFound: true,
  isDetected: true,
};
export const epicGame: Installation = {
  ...steamGame,
  id: 'epic-1',
  store: 'epic',
  installPath: 'E:\\Epic Games\\SnowRunner',
  name: 'Epic',
  phrase: 'the Epic game',
};
/** A copy that no store knows, beside others. */
export const otherGame: Installation = {
  ...steamGame,
  id: 'other-1',
  store: 'other',
  installPath: 'D:\\Copy',
  name: 'Other (D:\\Copy)',
  phrase: 'the game in D:\\Copy',
};

/** A ready-to-launch state whose active profile holds one enabled mod per library entry. */
export function createTestState(
  library: LibraryMod[] = [],
  patch: Partial<AppState> = {},
): AppState {
  return {
    revision: 0,
    needsRestore: false,
    onlyModsFolderLeft: false,
    installations: [steamGame],
    activeInstallationId: steamGame.id,
    settings: {
      installPath: 'C:\\Games\\SnowRunner',
      store: 'steam',
      modsPath: '',
      profileConfigPath: '',
      launchMode: 'store',
      smartMerge: true,
      backupSaves: true,
      copySaves: true,
    },
    profiles: [
      {
        id: 'p1',
        name: 'Default',
        createdAt: '2026-01-01T00:00:00Z',
        mods: library.map(createTestEntry),
      },
    ],
    activeProfileId: 'p1',
    library,
    session: { phase: 'idle', modded: false, message: '', game: 'Steam', phrase: 'the Steam game' },
    account: { signedIn: false, email: '', hasApiKey: false },
    gameReady: true,
    gameProblem: '',
    modsPathProblem: '',
    reshadeProblem: null,
    gameUpdate: 'none',
    dataPath: '',
    appVersion: '0.0.0',
    usage: null,
    crashReports: null,
    ...patch,
  };
}
