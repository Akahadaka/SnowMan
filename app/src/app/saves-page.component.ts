import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  Injector,
  OnDestroy,
  OnInit,
  computed,
  inject,
  linkedSignal,
  signal,
  viewChild,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { SaveCopy, SaveList } from './backend.types';
import { rescueFocus } from './focus-rescue';
import { askGoingBack, describeBlocked } from './going-back-question';
import { IconComponent } from './icon.component';
import { NotificationStore } from './notification.store';
import { PromptDialogService } from './prompt-dialog.service';
import { SaveAutoStartComponent } from './save-auto-start.component';
import {
  describeCopy,
  formatMoment,
  groupByDay,
  labelSlot,
  sharesMinute,
  startOfDay,
  suggestName,
} from './save-copies';
import { SaveCopyRowComponent } from './save-copy-row.component';
import { SavesStore } from './saves.store';

const CLOCK_MS = 10_000;
/** More rows than this at once would make the page slow. */
const COPIES_PER_STEP = 100;

const unixNow = () => Date.now() / 1000;

/** Lists the copies of every slot, and goes back to one of them. */
@Component({
  selector: 'app-saves-page',
  imports: [IconComponent, SaveAutoStartComponent, SaveCopyRowComponent],
  templateUrl: './saves-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SavesPageComponent implements OnInit, OnDestroy {
  protected readonly saves = inject(SavesStore);
  private readonly app = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);
  private readonly notifications = inject(NotificationStore);
  private readonly injector = inject(Injector);
  private readonly panel = viewChild<ElementRef<HTMLElement>>('panel');

  protected readonly labelSlot = labelSlot;

  protected readonly now = signal(unixNow());
  private readonly today = computed(() => startOfDay(this.now()));
  private clock: ReturnType<typeof setInterval> | undefined;

  protected readonly slots = computed(() => this.saves.list()?.slots ?? []);
  /** Opens on the slot played last, and stays with it when the game saves in another one. */
  private readonly slotNumber = linkedSignal<SaveList | null, number>({
    source: this.saves.list,
    computation: (list, previous) => {
      const slots = list?.slots.map((entry) => entry.slot) ?? [];
      const isSameGame = previous?.source?.folderId === list?.folderId;
      const wanted = [isSameGame ? previous?.value : undefined, list?.lastSlot];
      return wanted.find((slot) => slot !== undefined && slots.includes(slot)) ?? slots.at(0) ?? 0;
    },
  });
  protected readonly slot = computed(
    () => this.slots().find((entry) => entry.slot === this.slotNumber()) ?? null,
  );
  protected readonly copies = computed(
    () => this.saves.list()?.copies.filter((copy) => copy.slot === this.slotNumber()) ?? [],
  );
  private readonly limit = linkedSignal({
    source: () => `${this.saves.list()?.folderId}/${this.slotNumber()}`,
    computation: () => COPIES_PER_STEP,
  });
  protected readonly days = computed(() => groupByDay(this.copies(), this.today(), this.limit()));
  protected readonly hiddenCount = computed(() => Math.max(0, this.copies().length - this.limit()));

  private readonly hasSeveralGames = computed(() => this.app.installations().length > 1);
  /** With several games the page names the one it shows, which may not be the active one. */
  protected readonly onlyFolder = computed(() => {
    const folders = this.saves.list()?.folders ?? [];
    return this.hasSeveralGames() && folders.length === 1 ? folders[0] : null;
  });

  protected readonly blockedReason = computed(() => {
    const goingBack = this.saves.goingBack();
    return goingBack ? describeBlocked(goingBack, this.now()) : '';
  });
  protected readonly isCopying = computed(() => !!this.app.state()?.settings.copySaves);
  protected readonly copyingText = computed(() => {
    if (!this.isCopying()) {
      return 'Copying is off, so you cannot go back to saves that the game makes from now on.';
    }
    const lastCopyAt = this.saves.list()?.lastCopyAt;
    if (lastCopyAt === undefined) {
      return 'Copying is on.';
    }
    return lastCopyAt
      ? `Copying is on. Last copy: ${formatMoment(lastCopyAt, this.now())}.`
      : 'Copying is on. There are no copies yet.';
  });
  protected readonly emptyText = computed(() =>
    this.isCopying()
      ? 'There are no saves yet. SnowMan copies them as soon as the game makes one.'
      : 'There are no saves yet. Switch copying on, so that SnowMan copies them.',
  );
  /** Why copying cannot be switched on now, or empty. */
  protected readonly copyingLock = computed(() => {
    if (this.app.isLocked()) {
      return 'You can switch it on when the game session has ended.';
    }
    return this.app.state()?.needsRestore
      ? 'Restore the game files first. Then you can switch it on.'
      : '';
  });

  /** SnowMan waits until the game has finished its save, which can take seconds. */
  protected readonly isKeeping = computed(() => this.saves.isPending('copy_last_save'));
  private isClosed = false;

  ngOnInit(): void {
    this.clock = setInterval(() => this.now.set(unixNow()), CLOCK_MS);
    void this.saves.open();
  }

  ngOnDestroy(): void {
    this.isClosed = true;
    clearInterval(this.clock);
    this.saves.close();
  }

  /** The arrow keys change a closed selector at once, so a refused choice must not stay in it. */
  protected async selectFolder(select: HTMLSelectElement): Promise<void> {
    await this.saves.chooseFolder(select.value);
    select.value = this.saves.list()?.folderId ?? '';
  }

  protected selectSlot(slot: number): void {
    this.slotNumber.set(slot);
  }

  /** Arrow keys, Home and End move between the tabs. */
  protected moveTab(event: KeyboardEvent, tabs: HTMLElement): void {
    const slots = this.slots().map((entry) => entry.slot);
    const at = slots.indexOf(this.slotNumber());
    const targets: Partial<Record<string, number>> = {
      ArrowLeft: (at + slots.length - 1) % slots.length,
      ArrowRight: (at + 1) % slots.length,
      Home: 0,
      End: slots.length - 1,
    };
    const target = targets[event.key];
    if (target !== undefined) {
      event.preventDefault();
      this.selectSlot(slots[target]);
      tabs.querySelectorAll('button')[target]?.focus();
    }
  }

  protected showOlder(): void {
    this.limit.update((limit) => limit + COPIES_PER_STEP);
    this.keepFocus();
  }

  protected async switchCopyingOn(): Promise<void> {
    if (await this.app.updateSettings({ copySaves: true })) {
      this.notifications.success('SnowMan copies your saves again.');
    }
    this.keepFocus();
  }

  protected async keepLast(): Promise<void> {
    const folderId = this.saves.list()?.folderId;
    if (!folderId || this.isKeeping()) {
      return;
    }
    // Another game or slot can be shown by the time the player answers.
    const slot = this.slotNumber();
    if (!this.isCopying() && !this.copies().some((copy) => copy.isInFolder)) {
      this.notifications.info(
        `SnowMan has no copy of the last save, because copying is off. ${this.copyingLock() || 'Switch it on first.'}`,
      );
      return;
    }
    // The game can save again while the player types, so the copy comes before the question.
    const id = await this.saves.copyLast(folderId, slot);
    if (!id) {
      return;
    }
    // A late question must not close another one, or stand on another page.
    const isElsewhere = this.isClosed || this.saves.list()?.folderId !== folderId;
    if (isElsewhere || this.prompts.request()) {
      this.notifications.info(
        `SnowMan has a copy of the last save of slot ${slot}. You can name it on the Saves page.`,
      );
      return;
    }
    const last = this.saves.list()?.copies.find((copy) => copy.id === id);
    const name = await this.prompts.askText({
      title: `Keep the last save of slot ${slot}`,
      message: 'SnowMan never deletes a save with a name by itself.',
      inputLabel: 'Name',
      value: last?.name || suggestName(last, slot),
      confirmLabel: 'Keep',
    });
    if (name && (await this.saves.nameCopy(id, name))) {
      this.notifications.success(`Kept as “${name}”.`);
    }
  }

  /** Asks with a fresh list: the game may have saved, started or closed since it was loaded. */
  protected async goBack({ id }: SaveCopy): Promise<void> {
    if (this.saves.goingBack() || this.saves.isPending('go_back_to_save')) {
      return;
    }
    if (!(await this.saves.refresh()) || this.saves.goingBack()) {
      return;
    }
    const list = this.saves.list();
    const copy = list?.copies.find((candidate) => candidate.id === id);
    if (!list || !copy) {
      this.notifications.info('This save is no longer in the list.');
      return;
    }
    const question = askGoingBack(copy, list, unixNow(), this.hasSeveralGames());
    if (await this.prompts.confirm(question)) {
      await this.saves.goBack(id);
    }
  }

  protected async nameCopy(copy: SaveCopy): Promise<void> {
    const name = await this.prompts.askText({
      title: `Name the save of ${this.nameMoment(copy)}`,
      message: 'SnowMan never deletes a save with a name by itself.',
      inputLabel: 'Name',
      value: copy.name || suggestName(copy, copy.slot),
      confirmLabel: 'Name and keep',
    });
    if (name) {
      await this.saves.nameCopy(copy.id, name);
    }
  }

  protected async removeName(copy: SaveCopy): Promise<void> {
    if (await this.saves.nameCopy(copy.id, '')) {
      this.notifications.info('SnowMan can now delete this save when it is old.');
    }
  }

  protected async deleteCopy(copy: SaveCopy): Promise<void> {
    const name = copy.name ? `“${copy.name}”. ` : '';
    const isConfirmed = await this.prompts.confirm({
      title: `Delete the save of ${this.nameMoment(copy)}?`,
      message: `${name}Slot ${copy.slot}. ${describeCopy(copy)}.\n\nThis deletes SnowMan’s copy, and you cannot get it back. What is in the game’s folder stays as it is.`,
      confirmLabel: 'Delete',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.saves.deleteCopy(copy.id);
      this.keepFocus();
    }
  }

  private nameMoment(copy: SaveCopy): string {
    return formatMoment(copy.madeAt, unixNow(), sharesMinute(copy, this.copies()));
  }

  private keepFocus(): void {
    rescueFocus(this.injector, () => this.panel()?.nativeElement);
  }
}
