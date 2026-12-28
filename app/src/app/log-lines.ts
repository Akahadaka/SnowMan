export type LogLevel = 'error' | 'warning' | 'info';

export interface LogLine {
  /** Position in the log. Names the line for as long as the log is open. */
  index: number;
  /** The time as the log writes it, with the space after it. Empty if there is none. */
  time: string;
  text: string;
  level: LogLevel;
}

export interface TextPart {
  text: string;
  isMatch: boolean;
}

const DATE = String.raw`(?:\d{4}[-./]\d{2}[-./]\d{2}|\d{2}[-./]\d{2}[-./]\d{4})`;
const CLOCK = String.raw`\d{1,2}:\d{2}:\d{2}(?:[.,:]\d+)?(?:Z|[+-]\d{2}:?\d{2})?`;
/** A date, a time or both, with or without brackets, at the start of a line. */
const TIME = new RegExp(
  String.raw`^(?:\[(?:${DATE}[T ]+)?${CLOCK}\]|(?:${DATE}[T ]+)?${CLOCK})\s*`,
);

const LEVEL_NAMES = 'fatal|critical|error|warning|warn|info|debug|trace|verbose';
/** A level that the log itself states: `[info]`, `| WARN |` or `Error:`. */
const STATED_LEVELS = [
  new RegExp(String.raw`\[(${LEVEL_NAMES})\]`, 'i'),
  new RegExp(String.raw`\b(${LEVEL_NAMES.toUpperCase()})\b`),
  new RegExp(String.raw`^(${LEVEL_NAMES})\s*:`, 'i'),
];
/** Where a stated level can be. Further on, the word is part of the message. */
const LEVEL_REACH = 40;

// "0 failed" only in a summary: "Mod 1.0 failed" is a problem.
const NO_PROBLEMS =
  /(?:^|[,;:(]\s*|\band )(?:0|none) failed\b|\b(?:no|0|without) (?:errors?|warnings?|failures?|exceptions?)\b|\b(?:errors?|warnings?|failures?|failed)\s*[:=]\s*0\b/gi;
const ERROR_WORDS = /\b(?:errors?|fatal|failed|fails|failure|exception|crash(?:ed)?)\b/i;
const WARNING_WORDS =
  /\b(?:warnings?|cannot|can['’]t|could not|couldn['’]t|unable|not found|not supported|unsupported|missing|mismatch|incompatible|does nothing)\b/i;

/** Splits a text at every kind of line break. */
export const splitLines = (text: string): string[] => text.split(/\r\n|\n|\r/);

/** Splits a log into lines and finds out which of them report a problem. */
export function parseLog(log: string, firstLine = 0): LogLine[] {
  const lines = splitLines(log);
  if (lines.at(-1) === '') {
    lines.pop();
  }
  return lines.map((line, position) => {
    const time = TIME.exec(line)?.[0] ?? '';
    const text = line.slice(time.length);
    return { index: firstLine + position, time, text, level: findLevel(text) };
  });
}

function findLevel(text: string): LogLevel {
  const start = text.slice(0, LEVEL_REACH);
  for (const pattern of STATED_LEVELS) {
    const stated = pattern.exec(start)?.[1].toLowerCase();
    if (stated) {
      return toLevel(stated);
    }
  }

  const claims = text.replace(NO_PROBLEMS, '');
  if (ERROR_WORDS.test(claims)) {
    return 'error';
  }
  return WARNING_WORDS.test(claims) ? 'warning' : 'info';
}

function toLevel(stated: string): LogLevel {
  switch (stated) {
    case 'fatal':
    case 'critical':
    case 'error':
      return 'error';
    case 'warn':
    case 'warning':
      return 'warning';
    default:
      return 'info';
  }
}

/** Cuts a text at every place where the search is found. */
export function splitMatches(text: string, search: string): TextPart[] {
  if (!search) {
    return [{ text, isMatch: false }];
  }
  const literal = search.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return text
    .split(new RegExp(`(${literal})`, 'gi'))
    .map((part, index) => ({ text: part, isMatch: index % 2 === 1 }))
    .filter((part) => part.text);
}
