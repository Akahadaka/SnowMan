import { InjectionToken } from '@angular/core';
import { open } from '@tauri-apps/plugin-dialog';

/** Native file pickers. Each resolves to `null` when the user cancels. */
export interface DialogBridge {
  pickFolder(title: string, startIn?: string): Promise<string | null>;
  pickModArchive(): Promise<string | null>;
  pickProfileConfig(startIn?: string): Promise<string | null>;
}

export const DIALOGS = new InjectionToken<DialogBridge>('DIALOGS');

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
};
