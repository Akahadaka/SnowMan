import { afterNextRender, effect, untracked, type Injector } from '@angular/core';

/** Gives the focus a new place if the page has just removed the element that had it. */
export function rescueFocus(
  injector: Injector,
  findPlace: () => HTMLElement | null | undefined,
): void {
  afterNextRender(
    () => {
      if (!document.activeElement || document.activeElement === document.body) {
        findPlace()?.focus();
      }
    },
    { injector },
  );
}

/** Takes the player to a place that is there after the next change of the page. */
export function moveFocus(
  injector: Injector,
  findPlace: () => HTMLElement | null | undefined,
): void {
  afterNextRender(
    () => {
      const place = findPlace();
      place?.scrollIntoView({ block: 'start' });
      place?.focus({ preventScroll: true });
    },
    { injector },
  );
}

/**
 * Does the same as {@link rescueFocus} whenever the signals change that `follow` reads, if `isAtRisk` finds the focus on
 * an element that can go with them. A component's effect runs before its template is updated.
 */
export function rescueFocusOnChange(
  injector: Injector,
  follow: () => unknown,
  isAtRisk: () => boolean,
  findPlace: () => HTMLElement | null | undefined,
): void {
  effect(
    () => {
      follow();
      untracked(() => {
        if (isAtRisk()) {
          rescueFocus(injector, findPlace);
        }
      });
    },
    { injector },
  );
}
