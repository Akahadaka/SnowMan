import '@angular/compiler';
import { Injector, runInInjectionContext, type StaticProvider, type Type } from '@angular/core';
import { vi } from 'vitest';
import { BACKEND, type BackendBridge, type CommandName } from './backend.bridge';
import type { BackendEvents } from './backend.types';
import { NotificationStore } from './notification.store';

type Handler = (args: never) => unknown;

/** A scriptable backend for store specs: set a handler per command, emit events by hand. */
export class TestBridge implements BackendBridge {
  readonly calls: { name: CommandName; args: unknown }[] = [];
  readonly handlers = new Map<CommandName, Handler>([['take_opened_profile', () => null]]);
  private readonly listeners = new Map<string, ((payload: never) => void)[]>();

  on(name: CommandName, handler: Handler): this {
    this.handlers.set(name, handler);
    return this;
  }

  emit<N extends keyof BackendEvents>(name: N, payload: BackendEvents[N]): void {
    for (const listener of this.listeners.get(name) ?? []) {
      listener(payload as never);
    }
  }

  callsTo(name: CommandName): unknown[] {
    return this.calls.filter((call) => call.name === name).map((call) => call.args);
  }

  readonly invokeCommand: BackendBridge['invokeCommand'] = async (name, ...params) => {
    this.calls.push({ name, args: params[0] });
    const handler = this.handlers.get(name);
    if (!handler) {
      throw `No handler for ${name}`;
    }
    return (await handler(params[0] as never)) as never;
  };

  readonly listenTo: BackendBridge['listenTo'] = async (name, handler) => {
    this.listeners.set(name, [...(this.listeners.get(name) ?? []), handler]);
    return () => undefined;
  };
}

/** A promise that the test settles by hand. */
export function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** Builds a store, or the class of a component, with the given backend and without TestBed or a DOM. */
export function createStore<T>(
  store: Type<T>,
  backend: BackendBridge,
  providers: StaticProvider[] = [],
) {
  const notifications = new NotificationStore();
  const injector = Injector.create({
    providers: [
      { provide: BACKEND, useValue: backend },
      { provide: NotificationStore, useValue: notifications },
      ...providers,
    ],
  });
  return { store: runInInjectionContext(injector, () => new store()), notifications };
}

/** Node has no `localStorage`. Undo it with `vi.unstubAllGlobals()`. */
export function stubLocalStorage(): void {
  const values = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  });
}
