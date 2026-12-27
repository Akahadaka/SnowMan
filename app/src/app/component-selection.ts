import type { InstallPlan, PlanComponent } from './backend.types';

export interface VariantGroup {
  name: string;
  variants: PlanComponent[];
}

export interface ComponentGroups {
  base: PlanComponent[];
  addons: PlanComponent[];
  variantGroups: VariantGroup[];
}

type Plan = Pick<InstallPlan, 'components'>;

/** Splits a plan into the parts the options panel shows, keeping the plan's order. */
export function groupComponents(plan: Plan): ComponentGroups {
  const groups: ComponentGroups = { base: [], addons: [], variantGroups: [] };

  for (const component of plan.components) {
    if (component.kind === 'base') {
      groups.base.push(component);
    } else if (component.kind === 'addon') {
      groups.addons.push(component);
    } else {
      const existing = groups.variantGroups.find((group) => group.name === component.group);
      if (existing) {
        existing.variants.push(component);
      } else {
        groups.variantGroups.push({ name: component.group, variants: [component] });
      }
    }
  }

  return groups;
}

/**
 * Resolves which non-base components are on, in plan order.
 *
 * `null` means the plan's defaults. At most one variant of a group is ever on: the first selected
 * one wins, so a stale or hand-edited selection cannot enable two exclusive variants. Ids the plan
 * no longer has (after an update) are dropped.
 */
export function resolveSelection(plan: Plan, selected: readonly string[] | null): string[] {
  const takenGroups = new Set<string>();

  return plan.components
    .filter((component) => {
      if (component.kind === 'base') {
        return false;
      }
      const isOn = selected ? selected.includes(component.id) : component.defaultOn;
      if (!isOn || component.kind === 'addon') {
        return isOn;
      }
      if (takenGroups.has(component.group)) {
        return false;
      }
      takenGroups.add(component.group);
      return true;
    })
    .map((component) => component.id);
}

export function withAddon(
  plan: Plan,
  selected: readonly string[] | null,
  addonId: string,
  isOn: boolean,
): string[] {
  const others = resolveSelection(plan, selected).filter((id) => id !== addonId);
  return resolveSelection(plan, isOn ? [...others, addonId] : others);
}

/** Chooses one variant, switching off the others in its group. */
export function withVariant(
  plan: Plan,
  selected: readonly string[] | null,
  variantId: string,
): string[] {
  const variant = plan.components.find((component) => component.id === variantId);
  const siblings = new Set(
    plan.components
      .filter((component) => component.kind === 'variant' && component.group === variant?.group)
      .map((component) => component.id),
  );
  const others = resolveSelection(plan, selected).filter((id) => !siblings.has(id));
  return resolveSelection(plan, [...others, variantId]);
}

export function isDefaultSelection(plan: Plan, selected: readonly string[] | null): boolean {
  const current = resolveSelection(plan, selected);
  const defaults = resolveSelection(plan, null);
  return current.length === defaults.length && current.every((id, i) => id === defaults[i]);
}

export function hasOptions(plan: Plan): boolean {
  return plan.components.some((component) => component.kind !== 'base');
}

/** True when the mod has parts but every one of them is off, so it would change nothing. */
export function hasNothingSelected(plan: Plan, selected: readonly string[] | null): boolean {
  return (
    plan.components.length > 0 &&
    !plan.components.some((component) => component.kind === 'base') &&
    resolveSelection(plan, selected).length === 0
  );
}
