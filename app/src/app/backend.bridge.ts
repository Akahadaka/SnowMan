import { InjectionToken } from '@angular/core';
import type { BackendEvents, Commands } from './backend.types';

export type CommandName = keyof Commands;
export type CommandResult<N extends CommandName> = Commands[N][1];
export type CommandParams<N extends CommandName> = Commands[N][0] extends void
  ? []
  : [args: Commands[N][0]];
export type EventName = keyof BackendEvents;
export type StopListening = () => void;

/** Everything the UI may ask of the backend. Implemented by Tauri and by the development fake. */
export interface BackendBridge {
  /** Rejects with a readable string. */
  invokeCommand<N extends CommandName>(
    name: N,
    ...params: CommandParams<N>
  ): Promise<CommandResult<N>>;
  listenTo<N extends EventName>(
    name: N,
    handler: (payload: BackendEvents[N]) => void,
  ): Promise<StopListening>;
}

export const BACKEND = new InjectionToken<BackendBridge>('BACKEND');

/** Turns whatever a command rejected with into a sentence that can be shown. */
export function describeError(error: unknown): string {
  if (typeof error === 'string' && error.trim()) {
    return error;
  }
  if (error instanceof Error && error.message) {
    return error.message;
  }
  return 'Something went wrong. SnowMan’s log on the Logs page may say more.';
}
