import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { Strategy } from './backend.types';
import { STRATEGY_LABELS, capitalise } from './display-format';
import { IconComponent } from './icon.component';
import { NotificationStore } from './notification.store';
import { PromptDialogService } from './prompt-dialog.service';

const STRATEGY_HELP: { strategy: Strategy; text: string }[] = [
  {
    strategy: 'pakOverlay',
    text: 'The mod changes files inside the game’s own packages, such as initial.pak. SnowMan adds the changed files for the session and takes them out again afterwards.',
  },
  {
    strategy: 'modioPak',
    text: 'A complete mod in the game’s own format, usually a truck or a map. SnowMan puts it in the game’s Mods folder and switches it on.',
  },
  {
    strategy: 'wholePak',
    text: 'The mod ships a whole replacement game package. Only the files that differ are used. It starts switched off, because such packages often come from an older version of the game.',
  },
  {
    strategy: 'gameDir',
    text: 'Files that sit beside SnowRunner.exe, such as ReShade and its presets. They are copied in before the game starts and removed when it ends.',
  },
  {
    strategy: 'unsupported',
    text: 'Programs, saved games, 3D sources and empty downloads. SnowMan never installs these. Open the mod’s details to see why.',
  },
];

@Component({
  selector: 'app-help-page',
  imports: [IconComponent],
  templateUrl: './help-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class HelpPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);
  private readonly notifications = inject(NotificationStore);

  protected readonly strategies = STRATEGY_HELP;
  protected readonly labels = STRATEGY_LABELS;
  protected readonly log = signal<string | null>(null);
  protected readonly isLoadingLog = computed(() => this.store.isPending('read_log'));
  /** SnowMan is at work on the files in these phases, or restores them as soon as it can. */
  protected readonly canRestore = computed(
    () =>
      !this.store.isPending('restore_game') &&
      !['deploying', 'restoring', 'waiting'].includes(this.store.sessionPhase()),
  );

  protected async restore(): Promise<void> {
    const game = this.store.sessionGame();
    const isOnlyModsFolder = !!this.store.state()?.onlyModsFolderLeft;
    const what = isOnlyModsFolder ? 'the Mods folder' : `the files of ${game}`;
    const isConfirmed = await this.prompts.confirm({
      title: `Restore ${what}?`,
      message: `This takes out everything SnowMan put into ${isOnlyModsFolder ? 'the Mods folder. Quit SnowRunner' : `${game}. Quit it`} first. Your profiles and installed mods stay as they are.`,
      confirmLabel: 'Restore game files',
    });
    // A session that is still open says by itself how it ends.
    if (isConfirmed && (await this.store.restoreGame()) && !this.store.isLocked()) {
      this.notifications.success(
        `${capitalise(what)} ${isOnlyModsFolder ? 'is' : 'are'} as before modding.`,
      );
    }
  }

  protected async loadLog(): Promise<void> {
    const log = await this.store.readLog();
    if (log !== null) {
      this.log.set(log);
    }
  }

  protected async copyLog(text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      this.notifications.success('Log copied.');
    } catch {
      this.notifications.error('The clipboard is not available. Select the text and copy it.');
    }
  }
}
