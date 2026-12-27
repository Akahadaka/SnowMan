import type { StoreId } from './backend.types';

/** Guesses the store from an install path. Settings lets the user correct it. */
export function guessStore(installPath: string): StoreId {
  const path = installPath.toLowerCase();
  if (path.includes('steamapps')) {
    return 'steam';
  }
  return path.includes('epic') ? 'epic' : 'other';
}
