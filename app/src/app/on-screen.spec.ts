import { describe, expect, it, vi } from 'vitest';
import { whenVisible } from './on-screen';

function createPage(visibilityState: DocumentVisibilityState) {
  return Object.assign(new EventTarget(), { visibilityState });
}

describe('whenVisible', () => {
  it('acts at once in a visible window', () => {
    const action = vi.fn();
    whenVisible(createPage('visible'), action);
    expect(action).toHaveBeenCalledTimes(1);
  });

  it('waits for a window that is hidden or minimised, and acts once', () => {
    const page = createPage('hidden');
    const action = vi.fn();
    whenVisible(page, action);
    page.dispatchEvent(new Event('visibilitychange'));
    expect(action).not.toHaveBeenCalled();

    page.visibilityState = 'visible';
    page.dispatchEvent(new Event('visibilitychange'));
    page.dispatchEvent(new Event('visibilitychange'));
    expect(action).toHaveBeenCalledTimes(1);
  });

  it('does nothing after it was stopped', () => {
    const page = createPage('hidden');
    const action = vi.fn();
    whenVisible(page, action)();
    page.visibilityState = 'visible';
    page.dispatchEvent(new Event('visibilitychange'));
    expect(action).not.toHaveBeenCalled();
  });
});
