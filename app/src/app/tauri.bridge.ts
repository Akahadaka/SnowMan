import { invoke, type InvokeArgs } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { BackendBridge } from './backend.bridge';

/** The only file that talks to Tauri's IPC. Arguments are passed as given, with camelCase keys. */
export const tauriBridge: BackendBridge = {
  invokeCommand: (name, ...params) => invoke(name, params[0] as InvokeArgs | undefined),
  listenTo: (name, handler) => listen(name, (event) => handler(event.payload as never)),
};
