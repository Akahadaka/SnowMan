import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { SharedModStatus, SharedProfilePreview } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { DIALOGS } from './dialog.bridge';
import { pluralise } from './display-format';
import { describePreparation } from './files-by-hand';
import { IconComponent } from './icon.component';
import { ModalDialogComponent } from './modal-dialog.component';
import { NexusLinkComponent } from './nexus-link.component';
import { suggestUnusedName } from './profile-names';
import {
  chooseWay,
  describeChange,
  describeKnown,
  describeOwnChange,
  explainOwnChange,
  keepsWay,
  listWays,
  type ImportWay,
} from './profile-update';

const STATUS_LABELS: Readonly<Record<SharedModStatus, string>> = {
  installed: 'Already installed',
  download: 'To download',
  byHand: 'To fetch by hand',
  samePage: 'Same page, maybe another file',
};
const STATUS_ORDER: SharedModStatus[] = ['download', 'installed', 'samePage', 'byHand'];

/** Shows what a shared profile holds, then downloads it into a new profile or the one it is of. `AppStateStore.openImport` opens it. */
@Component({
  selector: 'app-profile-import-dialog',
  imports: [DecodeEntitiesPipe, IconComponent, ModalDialogComponent, NexusLinkComponent],
  templateUrl: './profile-import-dialog.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfileImportDialogComponent {
  protected readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);
  /** After “Continue in the background” there is nobody left to tell. */
  private isDestroyed = false;
  /** A name that the user typed is not replaced by one from a code. */
  private isNameTyped = false;
  private wasFilling = false;

  protected readonly statusLabels = STATUS_LABELS;
  protected readonly code = signal('');
  protected readonly name = signal('');
  protected readonly preview = signal<SharedProfilePreview | null>(null);
  protected readonly problem = signal('');
  protected readonly isImporting = computed(
    () => this.store.isPending('import_profile') || this.store.isPending('update_profile'),
  );
  /** A profile that is being restored can be the one that this is about, and only has some of its mods. */
  protected readonly isRestoring = computed(() => this.store.isPending('restore_profile'));
  /** The profile here that it can update. */
  protected readonly known = computed(() => this.preview()?.known ?? null);
  protected readonly ways = computed(() => listWays(this.known()));
  /** Null while the player still has to choose. */
  protected readonly way = signal<ImportWay | null>(null);
  protected readonly relation = computed(() => {
    const preview = this.preview();
    return preview?.known ? describeKnown(preview.known, preview.sharedAt) : null;
  });
  /** The keys of own mods that a merge takes out. */
  protected readonly dropped = signal<ReadonlySet<string>>(new Set());
  /** An update waits until the comparison is right. */
  protected readonly isHeldUp = computed(() => this.isRestoring() && this.way() !== 'new');
  protected readonly describeChange = describeChange;
  protected readonly describeOwnChange = describeOwnChange;
  protected readonly explainOwnChange = explainOwnChange;
  protected readonly preparation = computed(() => {
    const isUpdate = this.way() === 'match' || this.way() === 'merge';
    const isOpen = this.known()?.id === this.store.state()?.activeProfileId;
    return describePreparation(this.preview()?.mods ?? [], isUpdate && isOpen);
  });
  protected readonly summary = computed(() => {
    const mods = this.preview()?.mods ?? [];
    const details = STATUS_ORDER.map((status) => ({
      count: mods.filter((mod) => mod.status === status).length,
      label: (status === 'samePage' ? 'from the same page' : STATUS_LABELS[status]).toLowerCase(),
    }))
      .filter(({ count }) => count > 0)
      .map(({ count, label }) => `${count} ${label}`)
      .join(', ');
    return [pluralise(mods.length, 'mod'), details].filter(Boolean).join(': ');
  });

  constructor() {
    inject(DestroyRef).onDestroy(() => (this.isDestroyed = true));
    // What was compared while mods were still arriving is out of date once they are here.
    effect(() => {
      const isFilling = this.isImporting() || this.isRestoring();
      if (this.wasFilling && !isFilling) {
        untracked(() => void this.inspectAgain());
      }
      this.wasFilling = isFilling;
    });
    // Another file can be opened from Explorer while this is on screen.
    effect(() => {
      const code = this.store.importRequest();
      if (code) {
        this.isNameTyped = false;
        untracked(() => void this.inspect(code));
      }
    });
  }

  protected typeName(name: string): void {
    this.isNameTyped = !!name.trim();
    this.name.set(name);
  }

  protected async inspect(code: string): Promise<void> {
    this.code.set(code);
    this.preview.set(null);
    this.problem.set('');
    if (!code.trim()) {
      return;
    }

    const answer = await this.store.inspectProfile(code.trim());
    if (code !== this.code()) {
      return;
    }
    if (typeof answer === 'string') {
      this.problem.set(answer);
      return;
    }
    this.preview.set(answer);
    this.way.set(chooseWay(answer.known));
    this.dropped.set(new Set());
    this.suggestName(answer.name);
  }

  /** Compares the same code again. What the player has chosen stays, as far as it is still offered. */
  private async inspectAgain(): Promise<void> {
    const code = this.code();
    const old = this.preview();
    if (!old) {
      return this.inspect(code);
    }
    const answer = await this.store.inspectProfile(code.trim());
    if (this.isDestroyed || code !== this.code() || typeof answer === 'string') {
      return;
    }
    this.preview.set(answer);
    if (!keepsWay(this.way(), old.known, answer.known)) {
      this.way.set(chooseWay(answer.known));
      this.dropped.set(new Set());
    }
    this.suggestName(answer.name);
  }

  private suggestName(shared: string): void {
    if (!this.isNameTyped) {
      const names = this.store.state()?.profiles.map((profile) => profile.name) ?? [];
      this.name.set(suggestUnusedName(shared, names));
    }
  }

  protected keep(key: string, isKept: boolean): void {
    this.dropped.update((keys) => {
      const next = new Set(keys);
      if (isKept) {
        next.delete(key);
      } else {
        next.add(key);
      }
      return next;
    });
  }

  protected async openFile(): Promise<void> {
    const path = await this.dialogs.pickSharedProfile();
    const code = path && (await this.store.readProfileFile(path));
    if (code) {
      await this.inspect(code);
    }
  }

  protected async submit(event: Event): Promise<void> {
    event.preventDefault();
    const code = this.code();
    const start = this.prepareImport(code.trim());
    if (!start || !this.preview() || this.isImporting() || this.isHeldUp()) {
      return;
    }
    const isDone = await start();
    // Another profile can have been opened in the meantime. It has to stay on screen.
    if (isDone && !this.isDestroyed && code === this.code()) {
      this.store.closeImport();
    }
  }

  /** Null if something is still missing. */
  private prepareImport(code: string): (() => Promise<boolean>) | null {
    const way = this.way();
    if (way === 'new') {
      const name = this.name().trim();
      return name ? () => this.store.importProfile(code, name) : null;
    }
    const known = this.known();
    return way && known
      ? () => this.store.updateProfile(code, known.id, way, [...this.dropped()])
      : null;
  }
}
