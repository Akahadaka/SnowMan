import { describe, expect, it } from 'vitest';
import type { PlanComponent } from './backend.types';
import {
  describeOptions,
  groupComponents,
  hasNothingSelected,
  hasOptions,
  isDefaultSelection,
  resolveSelection,
  withAddon,
  withVariant,
} from './component-selection';

const component = (id: string, patch: Partial<PlanComponent>): PlanComponent => ({
  id,
  label: id,
  kind: 'addon',
  group: '',
  strategy: 'pakOverlay',
  defaultOn: false,
  fileCount: 1,
  targets: ['initial.pak'],
  ...patch,
});

const plan = {
  components: [
    component('base', { kind: 'base', defaultOn: true }),
    component('lights', {}),
    component('low', { kind: 'variant', group: 'power', defaultOn: true }),
    component('high', { kind: 'variant', group: 'power' }),
    component('sounds', { defaultOn: true }),
    component('red', { kind: 'variant', group: 'colour' }),
    component('blue', { kind: 'variant', group: 'colour', defaultOn: true }),
  ],
};

describe('resolveSelection', () => {
  it('uses the defaults for null and leaves base parts out', () => {
    expect(resolveSelection(plan, null)).toEqual(['low', 'sounds', 'blue']);
  });

  it('treats an empty list as everything off, not as the defaults', () => {
    expect(resolveSelection(plan, [])).toEqual([]);
  });

  it('keeps one variant per group and drops unknown and base ids', () => {
    expect(resolveSelection(plan, ['high', 'low', 'gone', 'base', 'lights'])).toEqual([
      'lights',
      'low',
    ]);
  });

  it('allows only one variant even if several are on by default', () => {
    const greedy = {
      components: [
        component('a', { kind: 'variant', group: 'g', defaultOn: true }),
        component('b', { kind: 'variant', group: 'g', defaultOn: true }),
      ],
    };
    expect(resolveSelection(greedy, null)).toEqual(['a']);
  });
});

describe('changing a selection', () => {
  it('turns an add-on on and off, starting from the defaults', () => {
    expect(withAddon(plan, null, 'lights', true)).toEqual(['lights', 'low', 'sounds', 'blue']);
    expect(withAddon(plan, null, 'sounds', false)).toEqual(['low', 'blue']);
  });

  it('swaps a variant without touching other groups', () => {
    expect(withVariant(plan, null, 'high')).toEqual(['high', 'sounds', 'blue']);
    expect(withVariant(plan, ['high', 'red'], 'low')).toEqual(['low', 'red']);
  });

  it('recognises the defaults however they are written', () => {
    expect(isDefaultSelection(plan, null)).toBe(true);
    expect(isDefaultSelection(plan, ['blue', 'sounds', 'low'])).toBe(true);
    expect(isDefaultSelection(plan, ['low'])).toBe(false);
  });
});

describe('describing a plan', () => {
  it('groups components for display', () => {
    const groups = groupComponents(plan);
    expect(groups.base.map((c) => c.id)).toEqual(['base']);
    expect(groups.addons.map((c) => c.id)).toEqual(['lights', 'sounds']);
    expect(groups.variantGroups.map((g) => [g.name, g.variants.length])).toEqual([
      ['power', 2],
      ['colour', 2],
    ]);
  });

  it('shows notes once when every choice of a group has the same', () => {
    const variants = (...notes: string[]) => ({
      components: notes.map((text, i) =>
        component(`v${i}`, { kind: 'variant', group: 'driver', notes: text }),
      ),
    });
    const [same] = groupComponents(variants('Who drives', 'Who drives')).variantGroups;
    expect(same.notes).toBe('Who drives');
    expect(same.variants.map((v) => v.notes)).toEqual(['', '']);

    const [different] = groupComponents(variants('A', 'B')).variantGroups;
    expect(different.notes).toBe('');
    expect(different.variants.map((v) => v.notes)).toEqual(['A', 'B']);
  });

  it('counts optional parts and choices for the row', () => {
    // Two add-ons, and two groups to choose one from.
    expect(describeOptions(plan, null)).toEqual({ total: 4, on: 3, isReviewed: false });
    expect(describeOptions(plan, ['lights'])).toEqual({ total: 4, on: 1, isReviewed: true });
    expect(describeOptions({ components: [component('base', { kind: 'base' })] }, null)).toBeNull();
  });

  it('detects options and empty selections', () => {
    const baseOnly = { components: [component('base', { kind: 'base' })] };
    const addonOnly = { components: [component('extra', {})] };
    expect(hasOptions(plan)).toBe(true);
    expect(hasOptions(baseOnly)).toBe(false);
    expect(hasNothingSelected(baseOnly, null)).toBe(false);
    expect(hasNothingSelected(addonOnly, null)).toBe(true);
    expect(hasNothingSelected(addonOnly, ['extra'])).toBe(false);
    expect(hasNothingSelected({ components: [] }, null)).toBe(false);
  });
});
