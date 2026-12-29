import type { LogFile, LogText } from './backend.types';

/** Stands for the folder of the game's program, which depends on the installation. */
const BIN = '<bin>';
const DATA = 'C:\\Users\\driver\\AppData\\Roaming\\com.akahadaka.snowman';
const GAME_LOGS = 'C:\\Users\\driver\\Documents\\My Games\\SnowRunner\\base\\logs';
const GROWTH_MS = 4000;

const WALK_MODE = `[18:02:11.402] Walk Mode 1.1, game build 26218478
[18:02:11.404] Reading mods\\WalkMode\\WalkMode.ini
[18:02:11.431] WARNING: key "Crouch" is not known, using the default
[18:02:11.502] Looking for the camera code
[18:02:11.977] ERROR: the camera code was not found. This version of the game is not supported.
[18:02:11.978] The mod does nothing in this session. Wait for a new version.`;

const RESHADE = Array.from(
  { length: 5200 },
  (_, i) =>
    `18:02:${String(Math.floor(i / 100)).padStart(2, '0')}:${String(i % 1000).padStart(3, '0')} [07164] | ${i % 900 === 899 ? 'WARN ' : 'INFO '} | Compiled shaders\\Effect_${i}.fx`,
).join('\n');

const SNOWMAN = `2026-12-27 16:41:04  Preparing the mods
2026-12-27 16:41:05  Deploying 3 mod(s), 2589 file(s)
2026-12-27 16:41:07  The mods are in place. Starting the game.
2026-12-27 16:42:12  The game is running
2026-12-27 16:47:55  Restoring the game files
2026-12-27 16:47:55  Cannot restore dxgi.dll: the file is used by another process.
2026-12-27 16:47:56  The game has closed. Its files are back to normal.`;

/** Logs for the pretend backend. SnowMan's own log grows, to see the page follow it. */
export class FakeLogs {
  private readonly startedAt = Date.now();
  private readonly texts: ReadonlyMap<string, string>;

  constructor(private readonly scenario: string) {
    this.texts = new Map(
      scenario === 'empty'
        ? []
        : [
            [`${BIN}\\mods\\WalkMode\\WalkMode.log`, WALK_MODE],
            [`${BIN}\\ReShade.log`, RESHADE],
            [`${BIN}\\mods\\loader.log`, 'loaded WalkMode.dll\nfinished with 0 errors'],
            [`${BIN}\\HFFBSDK.log`, ''],
            [`${GAME_LOGS}\\BackendLog.txt`, ''],
            [`${GAME_LOGS}\\LegacyLog.txt`, 'Legacy log opened'],
          ],
    );
  }

  /** `installPath` is that of the installation in use, or empty. */
  list(installPath: string): LogFile[] {
    const now = Math.floor(Date.now() / 1000);
    const own = this.ownLog();
    return [
      {
        id: `${DATA}\\snowman.log`,
        name: 'snowman.log',
        source: 'snowman',
        mods: [],
        size: own.length,
        modified: now - 400,
      },
      ...[...this.texts].flatMap(([place, text], index): LogFile[] => {
        if (!installPath && place.startsWith(BIN)) {
          return [];
        }
        const id = place.replace(BIN, `${installPath}\\Sources\\Bin`);
        const name = id.split('\\').at(-1) ?? id;
        const file: LogFile = {
          id,
          name,
          source: id.startsWith(GAME_LOGS) || name === 'HFFBSDK.log' ? 'game' : 'mod',
          mods: name === 'WalkMode.log' ? ['Walk Mode &amp; Backpack'] : [],
          size: text.length,
          modified: Math.floor(this.startedAt / 1000) - 60 - index * 5000,
        };
        return [file];
      }),
    ];
  }

  read(id: string, installPath: string): LogText {
    const place = id.replace(`${installPath}\\Sources\\Bin`, BIN);
    const text = id.endsWith('snowman.log') ? this.ownLog() : this.texts.get(place);
    if (text === undefined) {
      throw 'This log no longer exists.';
    }
    return { text, isTruncated: id.endsWith('ReShade.log') };
  }

  private ownLog(): string {
    if (this.scenario === 'empty') {
      return '2026-12-27 16:40:00  SnowMan started';
    }
    const added = Math.floor((Date.now() - this.startedAt) / GROWTH_MS);
    const lines = Array.from({ length: added }, (_, i) => `2026-12-27 16:50:00  New line ${i + 1}`);
    return [SNOWMAN, ...lines].join('\n');
  }
}
