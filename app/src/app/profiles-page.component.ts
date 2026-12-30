import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { Profile } from './backend.types';
import { pluralise } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { listVersionsLostWith } from './installed-mods';
import { ProfileCopiesDialogComponent } from './profile-copies-dialog.component';
import { suggestCopyName } from './profile-names';
import { ProfileShareDialogComponent } from './profile-share-dialog.component';
import { PromptDialogService } from './prompt-dialog.service';

@Component({
  selector: 'app-profiles-page',
  imports: [IconComponent, ProfileCopiesDialogComponent, ProfileShareDialogComponent],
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
  protected readonly isShowingCopies = signal(false);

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
    const state = this.store.state();
    const lost = state ? listVersionsLostWith(state, profile) : [];
    const warning = lost.length
      ? `\n\nThese versions are pinned here and used by no other profile, so they are deleted from your PC. If their authors have removed them from mod.io, you cannot get them back: ${lost
          .map((mod) => decodeHtmlEntities(`${mod.name} ${mod.version}`).trim())
          .join(', ')}.`
      : '';
    const isConfirmed = await this.prompts.confirm({
      title: `Delete “${profile.name}”?`,
      message: `${
        profile.mods.length
          ? 'SnowMan keeps a copy of its mod list, versions, load order and options. You can restore it with “Earlier copies”.'
          : 'It has no mods.'
      }${warning}`,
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
