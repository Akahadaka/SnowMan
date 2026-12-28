import {
  ApplicationConfig,
  provideBrowserGlobalErrorListeners,
  provideZoneChangeDetection,
} from '@angular/core';
import { provideRouter } from '@angular/router';
import { BACKEND, type BackendBridge } from './backend.bridge';
import { routes } from './app.routes';
import { DIALOGS, type DialogBridge } from './dialog.bridge';

export interface AppBridges {
  backend: BackendBridge;
  dialogs: DialogBridge;
}

export function createAppConfig(bridges: AppBridges): ApplicationConfig {
  return {
    providers: [
      provideBrowserGlobalErrorListeners(),
      provideZoneChangeDetection({ eventCoalescing: true }),
      provideRouter(routes),
      { provide: BACKEND, useValue: bridges.backend },
      { provide: DIALOGS, useValue: bridges.dialogs },
    ],
  };
}
