import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink, RouterLinkActive } from '@angular/router';
import { AppStateStore } from './app-state.store';
import { IconComponent, type IconName } from './icon.component';
import { PromptDialogService } from './prompt-dialog.service';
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
  { path: '/settings', label: 'Settings', icon: 'settings' },
  { path: '/help', label: 'Help', icon: 'help' },
];

@Component({
  selector: 'app-sidebar',
  imports: [IconComponent, RouterLink, RouterLinkActive, SessionPanelComponent],
  templateUrl: './app-sidebar.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AppSidebarComponent {
  private readonly prompts = inject(PromptDialogService);
  protected readonly store = inject(AppStateStore);
  protected readonly navigation = NAVIGATION;
  protected readonly profiles = computed(() => this.store.state()?.profiles ?? []);
  protected readonly activeProfileId = computed(() => this.store.state()?.activeProfileId ?? '');
  protected readonly isLaunching = computed(() => this.store.isPending('launch_game'));

  /** Steam installs the update before it starts the game, over the modded files. */
  protected readonly hasUpdate = computed(() => {
    const state = this.store.state();
    return state?.gameUpdate === 'waiting' && state.gameReady && !state.needsRestore;
  });

  protected async startModded(): Promise<void> {
    if (this.hasUpdate()) {
      const answer = await this.prompts.choose({
        title: 'Update SnowRunner first?',
        message:
          'Steam has an update for the game, and usually installs it before the game starts. That replaces the files your mods are in. SnowMan would then take the mods out, and you would have to start again after the update.',
        confirmLabel: 'Open Steam downloads',
        alternativeLabel: 'Start anyway',
      });
      if (answer === 'confirm') {
        await this.store.openSteamDownloads();
      }
      if (answer !== 'alternative') {
        return;
      }
    }
    await this.store.launch(true);
  }

  protected async selectProfile(select: HTMLSelectElement): Promise<void> {
    if (!(await this.store.selectProfile(select.value))) {
      select.value = this.activeProfileId();
    }
  }

  protected async forgetSession(): Promise<void> {
    const isConfirmed = await this.prompts.confirm({
      title: 'Give up on restoring?',
      message:
        'Only do this if restoring keeps failing, for example because the drive with the game is gone. SnowMan undoes what it still can and forgets the rest, so mods may stay in the game files. Afterwards, let Steam verify the files of the game.',
      confirmLabel: 'Give up on restoring',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.store.forgetSession();
    }
  }
}
