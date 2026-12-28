import { InjectionToken } from '@angular/core';
import { open, save } from '@tauri-apps/plugin-dialog';

/** Native file pickers. Each resolves to `null` when the user cancels. */
export interface DialogBridge {
  pickFolder(title: string, startIn?: string): Promise<string | null>;
  pickModArchive(): Promise<string | null>;
  pickProfileConfig(startIn?: string): Promise<string | null>;
  pickSharedProfile(): Promise<string | null>;
  saveSharedProfile(fileName: string): Promise<string | null>;
}

export const DIALOGS = new InjectionToken<DialogBridge>('DIALOGS');

const SHARED_PROFILES = [{ name: 'SnowMan profile', extensions: ['snowman'] }];

export const tauriDialogs: DialogBridge = {
  pickFolder: (title, startIn) =>
    open({ directory: true, multiple: false, title, defaultPath: startIn || undefined }),

  pickModArchive: () =>
    open({
      multiple: false,
      title: 'Choose a mod file',
      filters: [{ name: 'Mod files', extensions: ['zip', 'rar', '7z', 'pak'] }],
    }),

  pickProfileConfig: (startIn) =>
    open({
      multiple: false,
      title: 'Choose user_profile.cfg or user_profile.dat',
      defaultPath: startIn || undefined,
      filters: [{ name: 'SnowRunner profile', extensions: ['cfg', 'dat'] }],
    }),

  pickSharedProfile: () =>
    open({ multiple: false, title: 'Choose a shared profile', filters: SHARED_PROFILES }),

  saveSharedProfile: (defaultPath) =>
    save({ title: 'Save the profile to share', defaultPath, filters: SHARED_PROFILES }),
};
