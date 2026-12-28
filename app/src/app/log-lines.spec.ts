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

  it('is not alarmed by the absence of problems', () => {
    expect(levelOf('Finished with 0 errors and no warnings')).toBe('info');
    expect(levelOf('errors: 0')).toBe('info');
    expect(levelOf('Loaded 12 plugins, 0 failed')).toBe('info');
    expect(levelOf('Finished with 10 errors')).toBe('error');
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
