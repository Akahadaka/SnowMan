import { DOCUMENT, afterRenderEffect, inject, type Signal } from '@angular/core';

/** What can lie over the whole page: a dialog, or the splash screen of index.html. */
const COVERS = 'dialog:modal, #splash';

/** Acts once, as soon as the window is visible and nothing covers the page. Returns what stops the wait. */
export function whenSeen(page: Document, action: () => void): () => void {
  let frame = 0;
  const check = () => {
    // A dialog that was just asked for is only open in the next frame. A hidden window has none.
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      if (page.visibilityState === 'visible' && !page.querySelector(COVERS)) {
        stop();
        action();
      }
    });
  };
  // No event of the page tells when the last dialog closes.
  const changes = new MutationObserver(check);
  const stop = () => {
    cancelAnimationFrame(frame);
    changes.disconnect();
    page.removeEventListener('visibilitychange', check);
  };
  changes.observe(page.body, { attributeFilter: ['open'], childList: true, subtree: true });
  page.addEventListener('visibilitychange', check);
  check();
  return stop;
}

/** Acts each time that `isShown` has put something on the page and the player can see it. */
export function reportOnScreen(isShown: Signal<boolean>, action: () => void): void {
  const page = inject(DOCUMENT);
  afterRenderEffect((onCleanup) => {
    if (isShown()) {
      onCleanup(whenSeen(page, action));
    }
  });
}
