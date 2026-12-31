import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink, RouterLinkActive } from '@angular/router';
import { AppStateStore } from './app-state.store';
import { capitalise } from './display-format';
import { GoingBackPanelComponent } from './going-back-panel.component';
import { describeInstallation } from './installations';
import { IconComponent, type IconName } from './icon.component';
import { RESHADE_PAGE, type LaunchReadiness } from './launch-readiness';
import { PromptDialogService } from './prompt-dialog.service';
import { SavesStore } from './saves.store';
import { SessionPanelComponent } from './session-panel.component';

interface NavigationItem {
  path: string;
  label: string;
  icon: IconName;
}

const NAVIGATION: NavigationItem[] = [
  { path: '/installed', label: 'Installed', icon: 'package' },
  { path: '/online', label: 'Online', icon: 'globe' },
  { path: '/profiles', label: 'Profiles', icon: 'layers' },
  { path: '/saves', label: 'Saves', icon: 'history' },
  { path: '/settings', label: 'Settings', icon: 'settings' },
  { path: '/logs', label: 'Logs', icon: 'fileText' },
  { path: '/help', label: 'Help', icon: 'help' },
];

@Component({
  selector: 'app-sidebar',
  imports: [
    GoingBackPanelComponent,
    IconComponent,
    RouterLink,
    RouterLinkActive,
    SessionPanelComponent,
  ],
  templateUrl: './app-sidebar.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AppSidebarComponent {
  private readonly prompts = inject(PromptDialogService);
  private readonly saves = inject(SavesStore);
  protected readonly store = inject(AppStateStore);
  protected readonly navigation = NAVIGATION;
  protected readonly profiles = computed(() => this.store.state()?.profiles ?? []);
  protected readonly activeProfileId = computed(() => this.store.state()?.activeProfileId ?? '');
  protected readonly describeInstallation = describeInstallation;
  protected readonly reshadePage = RESHADE_PAGE;
  /** With one installation in use there is nothing to choose, so its name is enough. */
  protected readonly onlyGame = computed(() =>
    this.store.installations().length === 1 ? this.store.activeInstallation() : null,
  );
  protected readonly isLaunching = computed(() => this.store.isPending('launch_game'));

  /** Steam installs the update before it starts the game, over the modded files. */
  protected readonly hasUpdate = computed(() => {
    const state = this.store.state();
    return !!state && state.gameUpdate !== 'none' && state.gameReady && !state.needsRestore;
  });

  /**
   * A game cannot be started while SnowMan changes its saves. With several games, nothing here says
   * which one that is, and a repair can be about one that is no longer in the list. Then the backend
   * refuses the wrong one.
   */
  protected readonly readiness = computed((): LaunchReadiness | null => {
    const readiness = this.store.launchReadiness();
    const goingBack = this.saves.goingBack();
    const isBlocked =
      goingBack &&
      !['waitingForGame', 'recovering'].includes(goingBack.phase) &&
      this.store.installations().length === 1;
    return isBlocked && readiness?.canStartVanilla
      ? {
          canStartModded: false,
          canStartVanilla: false,
          message: 'SnowMan is going back to a save. Wait until that is done.',
          needsSettings: false,
          needsReshade: false,
        }
      : readiness;
  });
  protected readonly needsAttention = computed(() => {
    const readiness = this.readiness();
    return this.hasUpdate() || !!readiness?.needsSettings || !!readiness?.needsReshade;
  });

  protected async selectProfile(select: HTMLSelectElement): Promise<void> {
    if (!(await this.store.selectProfile(select.value))) {
      select.value = this.activeProfileId();
    }
  }

  /** The arrow keys change a closed selector at once, so a refused choice must not stay in it. */
  protected async selectGame(select: HTMLSelectElement): Promise<void> {
    if (!(await this.store.selectInstallation(select.value))) {
      select.value = this.store.activeInstallation()?.id ?? '';
    }
  }

  protected async forgetSession(): Promise<void> {
    const game = this.store.sessionGame();
    const isOnlyModsFolder = !!this.store.state()?.onlyModsFolderLeft;
    const isConfirmed = await this.prompts.confirm({
      title: `Give up on restoring ${isOnlyModsFolder ? 'the Mods folder' : game}?`,
      message: isOnlyModsFolder
        ? `Only do this if restoring keeps failing. SnowMan removes what it still can and forgets the rest, so files of mods may stay in the Mods folder, which all your SnowRunner games use. ${capitalise(game)} itself is back to normal.`
        : `Only do this if restoring keeps failing, for example because the drive with the game is gone. SnowMan undoes what it still can and forgets the rest, so mods may stay in the game files. Afterwards, let the store verify the files of ${game}.`,
      confirmLabel: 'Give up on restoring',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.store.forgetSession();
    }
  }
}
