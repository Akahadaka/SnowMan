import { Injectable, signal } from '@angular/core';

export type NotificationKind = 'info' | 'success' | 'error';

export interface AppNotification {
  id: number;
  kind: NotificationKind;
  message: string;
}

const NOTICE_LIFETIME_MS = 6000;
const MAX_VISIBLE = 4;

/** The one channel for errors and notices. Errors stay until dismissed. */
@Injectable({ providedIn: 'root' })
export class NotificationStore {
  private nextId = 1;
  private readonly entries = signal<readonly AppNotification[]>([]);
  readonly notifications = this.entries.asReadonly();

  info(message: string): void {
    this.add('info', message);
  }

  success(message: string): void {
    this.add('success', message);
  }

  error(message: string): void {
    this.add('error', message);
  }

  dismiss(id: number): void {
    this.entries.update((entries) => entries.filter((entry) => entry.id !== id));
  }

  private add(kind: NotificationKind, message: string): void {
    const id = this.nextId++;
    this.entries.update((entries) =>
      [
        // Repeating a message replaces the earlier copy, so retries do not pile up.
        ...entries.filter((entry) => entry.message !== message),
        { id, kind, message },
      ].slice(-MAX_VISIBLE),
    );

    if (kind !== 'error') {
      setTimeout(() => this.dismiss(id), NOTICE_LIFETIME_MS);
    }
  }
}
