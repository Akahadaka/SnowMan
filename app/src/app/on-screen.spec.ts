import '@angular/compiler';
import {
  DOCUMENT,
  RendererFactory2,
  platformCore,
  provideZonelessChangeDetection,
  signal,
} from '@angular/core';
import { TestBed, TestComponentRenderer } from '@angular/core/testing';
import { BrowserModule } from '@angular/platform-browser';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { reportOnScreen, whenSeen } from './on-screen';

let frames: (() => void)[];
let observers: { notify: () => void; isActive: boolean }[];

/** A page without a DOM. `cover` is what lies over it, such as a modal dialog. */
class FakePage extends EventTarget {
  visibilityState: DocumentVisibilityState = 'visible';
  cover: object | null = null;
  readonly body = {};
  readonly querySelector = vi.fn((_selector: string) => this.cover);

  setVisible(isVisible: boolean): void {
    this.visibilityState = isVisible ? 'visible' : 'hidden';
    this.dispatchEvent(new Event('visibilitychange'));
    paint();
  }

  setCover(cover: object | null): void {
    this.cover = cover;
    changePage();
    paint();
  }
}

/** The elements of the page have changed. */
function changePage(): void {
  for (const observer of observers.filter(({ isActive }) => isActive)) {
    observer.notify();
  }
}

function paint(): void {
  for (const frame of frames.splice(0)) {
    frame();
  }
}

beforeEach(() => {
  frames = [];
  observers = [];
  vi.stubGlobal('requestAnimationFrame', (frame: () => void) => frames.push(frame));
  vi.stubGlobal('cancelAnimationFrame', (id: number) => {
    frames[id - 1] = () => undefined;
  });
  vi.stubGlobal(
    'MutationObserver',
    class {
      private readonly entry: (typeof observers)[number];
      constructor(notify: () => void) {
        this.entry = { notify, isActive: false };
        observers.push(this.entry);
      }
      observe(): void {
        this.entry.isActive = true;
      }
      disconnect(): void {
        this.entry.isActive = false;
      }
    },
  );
});
afterEach(() => vi.unstubAllGlobals());

describe('whenSeen', () => {
  const start = (change: Partial<Pick<FakePage, 'cover' | 'visibilityState'>> = {}) => {
    const page = Object.assign(new FakePage(), change);
    const action = vi.fn();
    const stop = whenSeen(page as unknown as Document, action);
    return { page, action, stop };
  };

  it('acts once in a visible window', () => {
    const { page, action } = start();
    paint();
    changePage();
    page.setVisible(true);
    expect(action).toHaveBeenCalledTimes(1);
  });

  it('waits for a window that is hidden or minimised, and acts once', () => {
    const { page, action } = start({ visibilityState: 'hidden' });
    paint();
    page.setVisible(false);
    expect(action).not.toHaveBeenCalled();
    page.setVisible(true);
    page.setVisible(true);
    expect(action).toHaveBeenCalledTimes(1);
  });

  it('waits until the last dialog has closed', () => {
    const { page, action } = start({ cover: {} });
    paint();
    // One has closed, but there is another.
    page.setCover({});
    page.setVisible(true);
    expect(action).not.toHaveBeenCalled();
    page.setCover(null);
    page.setCover(null);
    expect(action).toHaveBeenCalledTimes(1);
    expect(page.querySelector).toHaveBeenCalledWith('dialog:modal, #splash');
  });

  it('notices a dialog that opens right after it was called', () => {
    const { page, action } = start();
    page.cover = {};
    paint();
    expect(action).not.toHaveBeenCalled();
  });

  it('does nothing after it was stopped', () => {
    const { page, action, stop } = start();
    stop();
    paint();
    page.setVisible(true);
    page.setCover(null);
    expect(action).not.toHaveBeenCalled();
  });
});

describe('reportOnScreen', () => {
  beforeAll(() => void TestBed.initTestEnvironment(BrowserModule, platformCore()));
  afterEach(() => void TestBed.resetTestingModule());
  afterAll(() => TestBed.resetTestEnvironment());

  const start = (isShown: () => boolean, page = new FakePage()) => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        { provide: DOCUMENT, useValue: page },
        // Nothing is rendered here, and without a DOM the real ones cannot be made.
        { provide: RendererFactory2, useValue: {} },
        { provide: TestComponentRenderer, useValue: { removeAllRootElements: vi.fn() } },
      ],
    });
    const action = vi.fn();
    TestBed.runInInjectionContext(() => reportOnScreen(isShown, action));
    const render = () => {
      TestBed.tick();
      paint();
    };
    return { page, action, render };
  };

  it('acts once something is on the page, and not before', () => {
    const isShown = signal(false);
    const { action, render } = start(isShown);
    render();
    expect(action).not.toHaveBeenCalled();

    isShown.set(true);
    render();
    render();
    expect(action).toHaveBeenCalledTimes(1);
  });

  it('does not act if it went before anybody could see it', () => {
    const isShown = signal(true);
    const { page, action, render } = start(isShown, Object.assign(new FakePage(), { cover: {} }));
    render();
    isShown.set(false);
    render();
    page.setCover(null);
    expect(action).not.toHaveBeenCalled();
  });
});
