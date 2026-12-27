import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { ImportResult, Profile } from './backend.types';
import { pluralise } from './display-format';
import { IconComponent } from './icon.component';
import { ImportResultDialogComponent } from './import-result-dialog.component';
import { ModalDialogComponent } from './modal-dialog.component';
import { NotificationStore } from './notification.store';
import { ProfileImportDialogComponent } from './profile-import-dialog.component';
import { suggestCopyName } from './profile-names';
import { PromptDialogService } from './prompt-dialog.service';

@Component({
  selector: 'app-profiles-page',
  imports: [
    IconComponent,
    ImportResultDialogComponent,
    ModalDialogComponent,
    ProfileImportDialogComponent,
  ],
  templateUrl: './profiles-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfilesPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);
  private readonly notifications = inject(NotificationStore);

  protected readonly profiles = computed(() => this.store.state()?.profiles ?? []);
  protected readonly activeProfileId = computed(() => this.store.state()?.activeProfileId);
  protected readonly isImportOpen = signal(false);
  protected readonly importResult = signal<ImportResult | null>(null);
  /** Shown for copying by hand when the clipboard is not available. */
  protected readonly exportedCode = signal('');

  protected describe(profile: Profile): string {
    const enabled = profile.mods.filter((mod) => mod.enabled).length;
    return `${pluralise(profile.mods.length, 'mod')}, ${enabled} enabled`;
  }

  protected async create(): Promise<void> {
    const name = await this.askName('New profile', 'Create', '');
    if (name) {
      await this.store.createProfile(name);
    }
  }

  protected async rename(profile: Profile): Promise<void> {
    const name = await this.askName('Rename profile', 'Rename', profile.name);
    if (name && name !== profile.name) {
      await this.store.renameProfile(profile.id, name);
    }
  }

  protected async duplicate(profile: Profile): Promise<void> {
    const suggestion = suggestCopyName(
      profile.name,
      this.profiles().map((other) => other.name),
    );
    const name = await this.askName('Duplicate profile', 'Duplicate', suggestion);
    if (name) {
      await this.store.duplicateProfile(profile.id, name);
    }
  }

  protected async remove(profile: Profile): Promise<void> {
    const isConfirmed = await this.prompts.confirm({
      title: `Delete “${profile.name}”?`,
      message: 'Its mod list, load order and options are lost. Export it first to keep a copy.',
      confirmLabel: 'Delete',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.store.deleteProfile(profile.id);
    }
  }

  protected async export(profile: Profile): Promise<void> {
    const code = await this.store.exportProfile(profile.id);
    if (!code) {
      return;
    }
    try {
      await navigator.clipboard.writeText(code);
      this.notifications.success(`The code for “${profile.name}” is on your clipboard.`);
    } catch {
      this.exportedCode.set(code);
    }
  }

  protected showImportResult(result: ImportResult): void {
    this.isImportOpen.set(false);
    this.importResult.set(result);
  }

  private askName(title: string, confirmLabel: string, value: string): Promise<string | null> {
    return this.prompts.askText({
      title,
      confirmLabel,
      value,
      message: '',
      inputLabel: 'Profile name',
    });
  }
}
