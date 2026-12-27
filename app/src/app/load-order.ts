import type { ProfileMod } from './backend.types';

/** Moves an item so that it ends up at `toIndex`. Returns the same array if nothing changes. */
export function moveItem<T>(items: readonly T[], fromIndex: number, toIndex: number): readonly T[] {
  const target = Math.min(items.length - 1, Math.max(0, toIndex));
  if (fromIndex < 0 || fromIndex >= items.length || fromIndex === target) {
    return items;
  }

  const result = [...items];
  const [moved] = result.splice(fromIndex, 1);
  result.splice(target, 0, moved);
  return result;
}

/**
 * Translates a move within the visible (perhaps filtered) list to an index in the full load order.
 *
 * The moved mod takes the place of the visible mod it was dropped on, so it always passes that mod
 * and hidden mods in between never swallow the move. Returns `null` if nothing would change.
 */
export function resolveLoadOrderIndex(
  order: readonly string[],
  visible: readonly string[],
  fromVisibleIndex: number,
  toVisibleIndex: number,
): number | null {
  const movedKey = visible[fromVisibleIndex];
  const targetKey = visible[toVisibleIndex];
  if (movedKey === undefined || targetKey === undefined || movedKey === targetKey) {
    return null;
  }

  const target = order.indexOf(targetKey);
  return target < 0 || !order.includes(movedKey) ? null : target;
}

export function moveProfileMod(
  mods: readonly ProfileMod[],
  key: string,
  toIndex: number,
): ProfileMod[] {
  const fromIndex = mods.findIndex((mod) => mod.key === key);
  return [...moveItem(mods, fromIndex, toIndex)];
}
