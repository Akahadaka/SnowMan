import { Routes } from '@angular/router';

export const routes: Routes = [
  { path: '', redirectTo: 'installed', pathMatch: 'full' },
  {
    path: 'installed',
    title: 'Installed mods – SnowMan',
    loadComponent: () =>
      import('./installed-mods-page.component').then((m) => m.InstalledModsPageComponent),
  },
  {
    path: 'online',
    title: 'Online mods – SnowMan',
    loadComponent: () =>
      import('./online-mods-page.component').then((m) => m.OnlineModsPageComponent),
  },
  {
    path: 'profiles',
    title: 'Profiles – SnowMan',
    loadComponent: () => import('./profiles-page.component').then((m) => m.ProfilesPageComponent),
  },
  {
    path: 'saves',
    title: 'Saves – SnowMan',
    loadComponent: () => import('./saves-page.component').then((m) => m.SavesPageComponent),
  },
  {
    path: 'settings',
    title: 'Settings – SnowMan',
    loadComponent: () => import('./settings-page.component').then((m) => m.SettingsPageComponent),
  },
  {
    path: 'logs',
    title: 'Logs – SnowMan',
    loadComponent: () => import('./logs-page.component').then((m) => m.LogsPageComponent),
  },
  {
    path: 'help',
    title: 'Help – SnowMan',
    loadComponent: () => import('./help-page.component').then((m) => m.HelpPageComponent),
  },
  { path: '**', redirectTo: 'installed' },
];
