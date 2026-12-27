import { bootstrapApplication } from '@angular/platform-browser';
import { AppComponent } from './app/app.component';
import { createAppConfig, type AppBridges } from './app/app.config';
import { tauriDialogs } from './app/dialog.bridge';
import { tauriBridge } from './app/tauri.bridge';

async function chooseBridges(): Promise<AppBridges> {
  // Production builds define ngDevMode as false, which removes this branch and the fake with it.
  if ((typeof ngDevMode === 'undefined' || ngDevMode) && !('__TAURI_INTERNALS__' in window)) {
    const { createFakeBridges } = await import('./app/backend.fake');
    return createFakeBridges(new URLSearchParams(location.search).get('fake') ?? '');
  }
  return { backend: tauriBridge, dialogs: tauriDialogs };
}

chooseBridges()
  .then((bridges) => bootstrapApplication(AppComponent, createAppConfig(bridges)))
  .catch((error: unknown) => console.error(error));
