import { computed, signal } from '@angular/core';
import type { AppStateStore } from './app-state.store';
import type { ImportInspection } from './backend.types';
import { listNames } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { findActiveProfile } from './installed-mods';

/** The choice to add the file as a mod of its own. Every other choice is the key of a mod. */
export const NEW_MOD = 'new';

export interface ReplaceableMod {
  key: string;
  name: string;
  isInProfile: boolean;
}

/** What still keeps a file from being imported, or `done`. */
export type ImportOutcome = 'done' | 'failed' | 'needsPage' | 'needsChoice';

/** What the player says about a file before it is imported. */
export class ModImport {
  private readonly picked = signal<string | null>(null);
  private readonly isPageChecked = signal(false);
  /** The look at the file that belongs to the current page. */
  private latest: Promise<void> = Promise.resolve();

  readonly page = signal('');
  readonly inspection = signal<ImportInspection | null>(null);
  readonly pageError = computed(() =>
    this.isPageChecked() ? (this.inspection()?.pageError ?? '') : '',
  );
  /** The keys of the mods that the file may be a new version of. */
  private readonly likely = computed(() => {
    const { sameName = [], samePage = [] } = this.inspection() ?? {};
    return [...new Set([...sameName, ...samePage])];
  });
  /** The imported mods of the whole library, the likely ones first. */
  readonly options = computed((): ReplaceableMod[] => {
    const state = this.store.state();
    const inProfile = new Set(state && findActiveProfile(state)?.mods.map((mod) => mod.key));
    const imported = (state?.library ?? [])
      .filter((mod) => mod.modioId <= 0)
      .map(({ key, name }) => ({
        key,
        name: decodeHtmlEntities(name),
        isInProfile: inProfile.has(key),
      }));
    const likely = this.likely();
    return [
      ...likely.flatMap((key) => imported.filter((mod) => mod.key === key)),
      ...imported.filter((mod) => !likely.includes(mod.key)),
    ];
  });
  /** `null` while the player has to decide. What they have chosen always stays. */
  readonly choice = computed(() => this.picked() ?? (this.likely().length ? null : NEW_MOD));
  /** Why the player has to decide. */
  readonly reason = computed(() => {
    const names = (keys: readonly string[]) =>
      this.options()
        .filter((option) => keys.includes(option.key))
        .map((option) => option.name);
    const { sameName = [], samePage = [] } = this.inspection() ?? {};
    const named = names(sameName);
    const linked = names(samePage.filter((key) => !sameName.includes(key)));
    const sentences: string[] = [];
    if (named.length) {
      sentences.push(`You already have ${listNames(named)}.`);
    }
    if (linked.length) {
      const have = linked.length > 1 ? 'have' : 'has';
      sentences.push(`${listNames(linked)} ${have} the same page.`);
    }
    if (!sentences.length) {
      return '';
    }
    const it = named.length + linked.length > 1 ? 'one of them' : 'it';
    return `${sentences.join(' ')} Is this a new version of ${it}, or a different mod?`;
  });

  constructor(
    private readonly path: string,
    private readonly store: Pick<AppStateStore, 'state' | 'inspectImport' | 'importLocalMod'>,
  ) {}

  /** Also takes the first look at the file, with an empty page. */
  setPage(page: string): Promise<void> {
    this.page.set(page);
    this.isPageChecked.set(false);
    this.latest = this.inspect(page);
    return this.latest;
  }

  /** The player has finished the address, so it is time to say what is wrong with it. */
  checkPage(): void {
    this.isPageChecked.set(true);
  }

  choose(choice: string): void {
    this.picked.set(choice);
  }

  async submit(): Promise<ImportOutcome> {
    this.checkPage();
    await this.latest;
    if (!this.inspection()) {
      return 'failed';
    }
    if (this.pageError()) {
      return 'needsPage';
    }
    const choice = this.choice();
    if (!choice) {
      return 'needsChoice';
    }
    const replaces = choice === NEW_MOD ? null : choice;
    const isDone = await this.store.importLocalMod(this.path, replaces, this.page().trim());
    return isDone ? 'done' : 'failed';
  }

  private async inspect(page: string): Promise<void> {
    const inspection = await this.store.inspectImport(this.path, page);
    // An answer about an older address can arrive late.
    if (page === this.page()) {
      this.inspection.set(inspection);
    }
  }
}
