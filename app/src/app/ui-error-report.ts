import { ErrorHandler, Injectable, inject } from '@angular/core';
import { BACKEND, type BackendBridge } from './backend.bridge';
import type { UiErrorReport } from './backend.types';

/** A line of a stack that is a call. What comes before the first one repeats the text of the error. */
const CALL = /^\s+at .*$/gm;
const SCRIPT = /\/([\w.-]+\.js):\d+/;

/** The release build leaves the id of each script's source map here, by a stack from that script. */
function findSourceMapIds(): Record<string, string> {
  const { _sentryDebugIds: ids = {} } = globalThis as { _sentryDebugIds?: Record<string, string> };
  const named = Object.entries(ids).map(([stack, id]) => [SCRIPT.exec(stack)?.[1] ?? '', id]);
  return Object.fromEntries(named.filter(([script]) => script));
}

/**
 * What may be told about an error that nobody has caught: never its text, which can hold a path or a name.
 * The backend's own errors are only texts, so they are never reported.
 */
export function describeUiError(error: unknown): UiErrorReport | null {
  // zone.js wraps what a promise was rejected with.
  const cause = (error as { rejection?: unknown } | null | undefined)?.rejection ?? error;
  if (!(cause instanceof Error)) {
    return null;
  }
  const { code } = cause as { code?: unknown };
  return {
    name: cause.name,
    code: Number.isInteger(code) ? (code as number) : null,
    stack: (cause.stack?.match(CALL) ?? []).join('\n'),
    debugIds: findSourceMapIds(),
  };
}

/** Never fails, or that would be reported as well. */
export async function reportUiError(backend: BackendBridge, error: unknown): Promise<void> {
  try {
    const report = describeUiError(error);
    if (report) {
      await backend.invokeCommand('report_ui_error', { error: report });
    }
  } catch {
    // There is nobody left to tell.
  }
}

/** Reports what nobody has caught. The backend knows whether the player allows that. */
@Injectable()
export class ReportingErrorHandler extends ErrorHandler {
  private readonly backend = inject(BACKEND);

  override handleError(error: unknown): void {
    super.handleError(error);
    void reportUiError(this.backend, error);
  }
}
