import { describe, expect, it } from 'vitest';
import { moveItem, moveProfileMod, resolveLoadOrderIndex } from './load-order';

const order = ['a', 'b', 'c', 'd', 'e'];

describe('moveItem', () => {
  it('moves down and up to the exact index', () => {
    expect(moveItem(order, 0, 2)).toEqual(['b', 'c', 'a', 'd', 'e']);
    expect(moveItem(order, 4, 1)).toEqual(['a', 'e', 'b', 'c', 'd']);
  });

  it('clamps the target and ignores moves that change nothing', () => {
    expect(moveItem(order, 0, 99)).toEqual(['b', 'c', 'd', 'e', 'a']);
    expect(moveItem(order, 1, -4)).toEqual(['b', 'a', 'c', 'd', 'e']);
    expect(moveItem(order, 2, 2)).toBe(order);
    expect(moveItem(order, -1, 2)).toBe(order);
  });
});

describe('resolveLoadOrderIndex', () => {
  it('matches the visible index when nothing is filtered', () => {
    expect(resolveLoadOrderIndex(order, order, 0, 3)).toBe(3);
  });

  it('jumps past mods hidden by the filter', () => {
    const visible = ['a', 'c', 'e'];
    const down = resolveLoadOrderIndex(order, visible, 0, 1);
    expect(moveItem(order, 0, down ?? -1)).toEqual(['b', 'c', 'a', 'd', 'e']);

    const up = resolveLoadOrderIndex(order, visible, 2, 1);
    expect(moveItem(order, 4, up ?? -1)).toEqual(['a', 'b', 'e', 'c', 'd']);
  });

  it('returns null for no-ops and out-of-range moves', () => {
    expect(resolveLoadOrderIndex(order, order, 1, 1)).toBeNull();
    expect(resolveLoadOrderIndex(order, order, 0, -1)).toBeNull();
    expect(resolveLoadOrderIndex(order, order, 4, 5)).toBeNull();
    expect(resolveLoadOrderIndex(order, ['a', 'ghost'], 0, 1)).toBeNull();
  });
});

describe('moveProfileMod', () => {
  const mods = order.map((key) => ({ key, enabled: true, selected: null }));

  it('moves by key and leaves the order alone for an unknown key', () => {
    expect(moveProfileMod(mods, 'e', 0).map((mod) => mod.key)).toEqual(['e', 'a', 'b', 'c', 'd']);
    expect(moveProfileMod(mods, 'x', 0)).toEqual(mods);
  });
});
