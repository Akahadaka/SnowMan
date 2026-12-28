import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { Profile } from './backend.types';
import { pluralise } from './display-format';
import { IconComponent } from './icon.component';
import { suggestCopyName } from './profile-names';
import { ProfileShareDialogComponent } from './profile-share-dialog.component';
import { PromptDialogService } from './prompt-dialog.service';

@Component({
  selector: 'app-profiles-page',
  imports: [IconComponent, ProfileShareDialogComponent],
  templateUrl: './profiles-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfilesPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);

  protected readonly profiles = computed(() => this.store.state()?.profiles ?? []);
  protected readonly activeProfileId = computed(() => this.store.state()?.activeProfileId);
  /** The profile whose share dialog is open. */
  protected readonly shared = signal<Profile | null>(null);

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
      message:
        'Its mod list, load order and options are lost. To keep a copy, share it first and save the file.',
      confirmLabel: 'Delete',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.store.deleteProfile(profile.id);
    }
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
