import { describe, expect, it } from 'vitest';
import { parseLog, splitMatches } from './log-lines';

const levelOf = (line: string) => parseLog(line)[0].level;

describe('parseLog', () => {
  it('separates the time from the text, however it is written', () => {
    const lines = parseLog(
      [
        '2026-12-27 12:52:51  SnowMan started',
        '[12:52:51.123] Hook installed',
        '2026-01-12T18:00:07Z INFO  ready',
        '27.12.2026 12:52:51 - loaded',
        'no time here at 12:52:51',
      ].join('\r\n'),
    );
    expect(lines.map((line) => line.time.trim())).toEqual([
      '2026-12-27 12:52:51',
      '[12:52:51.123]',
      '2026-01-12T18:00:07Z',
      '27.12.2026 12:52:51',
      '',
    ]);
    expect(lines[0].text).toBe('SnowMan started');
    expect(lines[1].text).toBe('Hook installed');
  });

  it('takes the seconds since the start for a time as well', () => {
    const lines = parseLog('[      0.016] game version: 1.9\n[    100.781] belts enabled\n[2] two');
    expect(lines.map((line) => line.time)).toEqual(['[      0.016] ', '[    100.781] ', '']);
    expect(lines[1].text).toBe('belts enabled');
  });

  it('keeps every character of a line', () => {
    const line = '[12:52:51]   indented  text ';
    const [parsed] = parseLog(line);
    expect(parsed.time + parsed.text).toBe(line);
  });

  it('drops the empty line at the end, but none in between', () => {
    expect(parseLog('a\n\nb\n').map((line) => line.text)).toEqual(['a', '', 'b']);
    expect(parseLog('')).toEqual([]);
  });

  it('can count on from an earlier line', () => {
    expect(parseLog('a\nb', 7).map((line) => line.index)).toEqual([7, 8]);
  });

  it('believes a level that the log states', () => {
    expect(levelOf('12:00:00:123 [01234] | ERROR | Something')).toBe('error');
    expect(levelOf('12:00:00:123 [01234] | WARN  | Something')).toBe('warning');
    expect(levelOf('[info] error handler installed')).toBe('info');
    expect(levelOf('INFO  the last crash was reported')).toBe('info');
    expect(levelOf('Warning: low memory')).toBe('warning');
  });

  it('recognises problems in plain sentences', () => {
    expect(levelOf('Hook failed at 0x1234')).toBe('error');
    expect(levelOf('initial.pak cannot be changed')).toBe('warning');
    expect(levelOf('This game version is not supported, the mod does nothing')).toBe('warning');
    expect(levelOf('Hook installed')).toBe('info');
  });

  // As CargoStrap, Walk Mode and their loaders write it.
  it('recognises a mod that is not at work', () => {
    expect(levelOf("the mod is off: the exe's version 1.9 is not 1.8")).toBe('warning');
    expect(levelOf('Walk Mode is off after errors. Restart the game.')).toBe('error');
    expect(levelOf('on foot: FAULT 0xC0000005 in Look: it is off till the game restarts')).toBe(
      'error',
    );
    expect(levelOf('signatures: no match; the mod changes nothing')).toBe('warning');
    expect(levelOf('loaded: 0')).toBe('warning');
    expect(levelOf('mods loaded: 0')).toBe('warning');
    expect(levelOf('mods loaded: 1')).toBe('info');
    expect(levelOf('mods loaded: 0.4 s')).toBe('info');
    expect(levelOf('he gets in: it is off')).toBe('info');
    expect(levelOf('packed root is off: by 1.774 m')).toBe('info');
    expect(levelOf('walks 3, faults 0, errors 0')).toBe('info');
  });

  it('is not alarmed by a search that is still going on', () => {
    expect(levelOf('signature search: 107 of 127 addresses not found yet')).toBe('info');
    expect(levelOf('signature search: 107 of 127 addresses not found')).toBe('warning');
  });

  it('marks a miss that a log reports all the time only once', () => {
    const misses = (count: number) =>
      Array.from(
        { length: count },
        (_, i) => `[ ${i}.500]     board left: not found - floor edge ${i}.25 from center`,
      );
    const all = (lines: string[]) => parseLog(lines.join('\n')).map((line) => line.level);
    const levels = (lines: string[]) => new Set(all(lines));

    expect(levels(misses(3))).toEqual(new Set(['warning']));
    expect(all(misses(50))).toEqual(['warning', ...Array(49).fill('info')]);
    // Different names, or something that went wrong, are never routine.
    const files = Array.from('abcdefghijklmnopqrstuvwxyz', (name) => `${name}.pct not found`);
    expect(levels(files)).toEqual(new Set(['warning']));
    expect(levels(misses(50).map((line) => `${line}, failed`))).toEqual(new Set(['error']));
    expect(levels(misses(50).map((line) => `${line}, cannot go on`))).toEqual(new Set(['warning']));
  });

  it('is not alarmed by the absence of problems', () => {
    expect(levelOf('Finished with 0 errors and no warnings')).toBe('info');
    expect(levelOf('errors: 0')).toBe('info');
    expect(levelOf('Loaded 12 plugins, 0 failed')).toBe('info');
    expect(levelOf('Finished with 10 errors')).toBe('error');
    expect(levelOf('12 passed 1 failed 0 skipped')).toBe('error');
    expect(levelOf('Hook failed 0.3 s after the start')).toBe('error');
    expect(levelOf('Update failed 0/3 retries left')).toBe('error');
    expect(levelOf('Done: 3 errors 0 warnings')).toBe('error');
    expect(levelOf('Loaded 12 plugins, 10 failed')).toBe('error');
    expect(levelOf('Mod 1.0 failed to load')).toBe('error');
  });
});

describe('splitMatches', () => {
  it('marks every match, whatever its case', () => {
    expect(splitMatches('Walk and walk', 'WALK')).toEqual([
      { text: 'Walk', isMatch: true },
      { text: ' and ', isMatch: false },
      { text: 'walk', isMatch: true },
    ]);
  });

  it('takes the search literally', () => {
    expect(splitMatches('a.b axb', 'a.b')).toEqual([
      { text: 'a.b', isMatch: true },
      { text: ' axb', isMatch: false },
    ]);
    expect(splitMatches('text', '')).toEqual([{ text: 'text', isMatch: false }]);
  });
});
