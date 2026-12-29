import { DOCUMENT, afterRenderEffect, inject, type Signal } from '@angular/core';

type Page = Pick<Document, 'visibilityState' | 'addEventListener' | 'removeEventListener'>;

/** Acts once, as soon as the window is visible. Returns what stops the wait. */
export function whenVisible(page: Page, action: () => void): () => void {
  if (page.visibilityState === 'visible') {
    action();
    return () => undefined;
  }
  const stop = () => page.removeEventListener('visibilitychange', check);
  const check = () => {
    if (page.visibilityState === 'visible') {
      stop();
      action();
    }
  };
  page.addEventListener('visibilitychange', check);
  return stop;
}

/** Acts each time that `isShown` has put something on the page and the player can see it. */
export function reportOnScreen(isShown: Signal<boolean>, action: () => void): void {
  const page = inject(DOCUMENT);
  afterRenderEffect((onCleanup) => {
    if (isShown()) {
      onCleanup(whenVisible(page, action));
    }
  });
}
