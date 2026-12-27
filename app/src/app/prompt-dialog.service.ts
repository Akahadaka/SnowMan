import { Injectable, signal } from '@angular/core';

export interface ConfirmOptions {
  title: string;
  message: string;
  confirmLabel: string;
  isDangerous?: boolean;
}

export interface TextPromptOptions extends ConfirmOptions {
  inputLabel: string;
  value: string;
}

export interface PromptRequest extends ConfirmOptions {
  /** Absent for a plain yes-or-no question. */
  input?: { label: string; value: string };
  /** Receives the text (empty for a plain question), or `null` if the user backed out. */
  answer: (value: string | null) => void;
}

/** Asks the user something and waits for the answer. Rendered by `PromptDialogComponent`. */
@Injectable({ providedIn: 'root' })
export class PromptDialogService {
  private readonly current = signal<PromptRequest | null>(null);
  readonly request = this.current.asReadonly();

  async confirm(options: ConfirmOptions): Promise<boolean> {
    return (await this.ask(options)) !== null;
  }

  askText({ inputLabel, value, ...options }: TextPromptOptions): Promise<string | null> {
    return this.ask({ ...options, input: { label: inputLabel, value } });
  }

  private ask(options: Omit<PromptRequest, 'answer'>): Promise<string | null> {
    this.current()?.answer(null);
    return new Promise((resolve) => {
      this.current.set({
        ...options,
        answer: (value) => {
          this.current.set(null);
          resolve(value);
        },
      });
    });
  }
}
