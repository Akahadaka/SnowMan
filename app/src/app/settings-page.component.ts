import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { LaunchMode, Settings, StoreId } from './backend.types';
import { DIALOGS } from './dialog.bridge';
import { GameFinderComponent } from './game-finder.component';
import { IconComponent } from './icon.component';
import { ModioAccountPanelComponent } from './modio-account-panel.component';
import { NotificationStore } from './notification.store';
import { PathFieldComponent } from './path-field.component';
import { guessStore } from './store-guess';

@Component({
  selector: 'app-settings-page',
  imports: [GameFinderComponent, IconComponent, ModioAccountPanelComponent, PathFieldComponent],
  templateUrl: './settings-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SettingsPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);
  private readonly notifications = inject(NotificationStore);

  protected readonly settings = computed(() => this.store.state()?.settings);
  protected readonly gameProblem = computed(() => {
    const state = this.store.state();
    return state && !state.gameReady
      ? state.gameProblem || 'SnowRunner was not found in this folder.'
      : '';
  });

  protected setInstallPath(installPath: string): void {
    void this.save({ installPath, store: guessStore(installPath) });
  }

  protected async setStore(select: HTMLSelectElement): Promise<void> {
    if (!(await this.save({ store: select.value as StoreId }))) {
      select.value = this.settings()?.store ?? select.value;
    }
  }

  protected async setLaunchMode(launchMode: LaunchMode, choices: HTMLElement): Promise<void> {
    if (!(await this.save({ launchMode }))) {
      for (const radio of choices.querySelectorAll('input')) {
        radio.checked = radio.value === this.settings()?.launchMode;
      }
    }
  }

  /** The switch follows the store, so a refused change never leaves it showing the wrong state. */
  protected toggle(setting: 'smartMerge' | 'backupSaves', checkbox: HTMLInputElement): void {
    const isOn = checkbox.checked;
    checkbox.checked = !isOn;
    void this.save({ [setting]: isOn });
  }

  protected async browseInstallPath(): Promise<void> {
    const path = await this.dialogs.pickFolder(
      'Choose the SnowRunner folder',
      this.settings()?.installPath,
    );
    if (path) {
      this.setInstallPath(path);
    }
  }

  protected async browseModsPath(): Promise<void> {
    const modsPath = await this.dialogs.pickFolder(
      'Choose the folder for mod.io mods',
      this.settings()?.modsPath,
    );
    if (modsPath) {
      await this.save({ modsPath });
    }
  }

  protected async browseProfileConfig(): Promise<void> {
    const profileConfigPath = await this.dialogs.pickProfileConfig(
      this.settings()?.profileConfigPath,
    );
    if (profileConfigPath) {
      await this.save({ profileConfigPath });
    }
  }

  protected async save(patch: Partial<Settings>): Promise<boolean> {
    const isSaved = await this.store.updateSettings(patch);
    if (isSaved) {
      this.notifications.success('Settings saved.');
    }
    return isSaved;
  }
}
