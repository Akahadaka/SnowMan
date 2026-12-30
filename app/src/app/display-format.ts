import type { Strategy, TaskProgress } from './backend.types';
import { decodeHtmlEntities } from './html-entities';

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;
const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export const STRATEGY_LABELS: Readonly<Record<Strategy, string>> = {
  pakOverlay: 'Game files',
  modioPak: 'Mod pak',
  wholePak: 'Full game file',
  gameDir: 'Graphics files',
  unsupported: 'Not installable',
};

/** “A”, “B” and “C”. */
export function listNames(names: readonly string[]): string {
  const quoted = names.map((name) => `“${decodeHtmlEntities(name)}”`);
  return [quoted.slice(0, -1).join(', '), ...quoted.slice(-1)].filter(Boolean).join(' and ');
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }

  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024;
    unit++;
  }

  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${BYTE_UNITS[unit]}`;
}

/** Shortens large counts: 950, 12.3K, 1.2M. */
export function formatCount(count: number): string {
  // The British locale shortens thousands to a lower-case k in some runtimes; en-US is stable.
  return new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 }).format(
    count,
  );
}

/** Formats Unix seconds as a date, or an empty string if unknown. */
export function formatUnixDate(seconds: number): string {
  if (seconds <= 0) {
    return '';
  }

  return new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium', timeZone: 'UTC' }).format(
    new Date(seconds * 1000),
  );
}

/** Describes how long ago something happened, in Unix seconds. After 30 days it gives the date. */
export function formatTimeSince(seconds: number, now: number, formatDate = formatUnixDate): string {
  if (seconds <= 0) {
    return 'never';
  }

  const elapsed = Math.max(0, now - seconds);
  if (elapsed < MINUTE) {
    return 'just now';
  }
  if (elapsed < HOUR) {
    return `${pluralise(Math.floor(elapsed / MINUTE), 'minute')} ago`;
  }
  if (elapsed < DAY) {
    return `${pluralise(Math.floor(elapsed / HOUR), 'hour')} ago`;
  }
  if (elapsed < 30 * DAY) {
    return `${pluralise(Math.floor(elapsed / DAY), 'day')} ago`;
  }
  return `on ${formatDate(seconds)}`;
}

/** Authors can leave the version empty. */
export function describeVersion(version: string): string {
  return version ? `version ${decodeHtmlEntities(version)}` : 'the version without a number';
}

export function pluralise(count: number, singular: string, plural = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

/** Percentage complete, or `null` when the total is unknown. */
export function progressPercent(task: Pick<TaskProgress, 'received' | 'total'>): number | null {
  if (task.total <= 0) {
    return null;
  }
  return Math.min(100, Math.max(0, Math.round((task.received / task.total) * 100)));
}

export function describeTask(task: TaskProgress): string {
  const percent = progressPercent(task);
  switch (task.phase) {
    case 'downloading':
      return percent === null
        ? `Downloading ${formatBytes(task.received)}`
        : `Downloading ${percent}%`;
    case 'extracting':
      return 'Extracting…';
    case 'analysing':
      return 'Analysing…';
    case 'syncing':
      return percent === null
        ? 'Refreshing the catalogue…'
        : `Refreshing the catalogue ${percent}%`;
    case 'done':
      return 'Done';
    case 'failed':
      return task.error || 'Failed';
  }
}

/** Lets a phrase begin a sentence. */
export function capitalise(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
