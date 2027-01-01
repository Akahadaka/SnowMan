import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { LaunchMode, Settings, StoreId } from './backend.types';
import { DIALOGS } from './dialog.bridge';
import { GameFinderComponent } from './game-finder.component';
import { IconComponent } from './icon.component';
import { ModioAccountPanelComponent } from './modio-account-panel.component';
import { NotificationStore } from './notification.store';
import { PathFieldComponent } from './path-field.component';
import { SaveAutoStartComponent } from './save-auto-start.component';
import { UsageDataPanelComponent } from './usage-data-panel.component';
import { CrashReportPanelComponent } from './crash-report-panel.component';

@Component({
  selector: 'app-settings-page',
  imports: [
    GameFinderComponent,
    IconComponent,
    ModioAccountPanelComponent,
    PathFieldComponent,
    SaveAutoStartComponent,
    UsageDataPanelComponent,
    CrashReportPanelComponent,
  ],
  templateUrl: './settings-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SettingsPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);
  private readonly notifications = inject(NotificationStore);

  protected readonly settings = computed(() => this.store.state()?.settings);
  /** The store of a detected game is known. */
  /** Instead of reading SnowMan's own list. */
  protected readonly isAskingModio = computed(() => {
    const account = this.store.state()?.account;
    return !!account && (account.signedIn || account.hasApiKey);
  });
  protected readonly canChooseStore = computed(
    () => this.store.activeInstallation()?.isDetected === false,
  );
  /** Without one, SnowRunner.exe is run whatever the launch mode says. */
  protected readonly hasStore = computed(() => this.settings()?.store !== 'other');
  protected readonly lockReason = computed(() =>
    this.store.isLocked()
      ? 'These settings are locked until the game session ends.'
      : this.store.switchLock(),
  );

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
  protected toggle(
    setting: 'smartMerge' | 'backupSaves' | 'copySaves',
    checkbox: HTMLInputElement,
  ): void {
    const isOn = checkbox.checked;
    checkbox.checked = !isOn;
    void this.save({ [setting]: isOn });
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
