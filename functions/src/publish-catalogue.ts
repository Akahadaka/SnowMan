import { getApps, initializeApp } from 'firebase-admin/app';
import { getStorage } from 'firebase-admin/storage';
import { logger } from 'firebase-functions';
import { defineSecret } from 'firebase-functions/params';
import { onSchedule } from 'firebase-functions/scheduler';
import { publishCatalogue as publish, type Store } from './catalogue-publisher.js';
import { ModioApi } from './modio-api.js';
import { REGION } from './region.js';

/** Also named in the app's `published_catalog.rs`. */
const BUCKET = 'snowrunner-mod-manager-catalogue';
const LONGEST_RUN_SECONDS = 1800;
/** Leaves time to publish what was looked up. */
const LOOK_UP_SECONDS = 1500;
const LAST_WAIT_SECONDS = 1650;

const modioApiKey = defineSecret('MODIO_API_KEY');

/** Publishes the list of SnowRunner mods, so that players need no mod.io key of their own. */
export const publishCatalogue = onSchedule(
  {
    schedule: 'every 60 minutes',
    region: REGION,
    secrets: [modioApiKey],
    timeoutSeconds: LONGEST_RUN_SECONDS,
    maxInstances: 1,
    memory: '1GiB',
    // It mostly waits for mod.io, so it gets a share of a processor instead of a whole one.
    cpu: 'gcf_gen1',
    // The next run repairs a failed one.
    retryCount: 0,
  },
  async () => {
    if (getApps().length === 0) {
      initializeApp();
    }
    const startedAt = Date.now();
    await publish({
      api: new ModioApi(modioApiKey.value().trim(), startedAt + LAST_WAIT_SECONDS * 1000),
      store: bucketStore(),
      now: Date.now,
      deadline: startedAt + LOOK_UP_SECONDS * 1000,
      log: (message) => logger.info(message),
    });
  },
);

function bucketStore(): Store {
  const bucket = getStorage().bucket(BUCKET);
  return {
    async read(name) {
      const file = bucket.file(name);
      const [exists] = await file.exists();
      return exists ? (await file.download())[0] : undefined;
    },
    async write(name, content) {
      await bucket.file(name).save(content, {
        resumable: false,
        contentType: 'application/gzip',
        // Short, so that a mod which was removed from mod.io does not stay in caches.
        metadata: { cacheControl: 'public, max-age=300' },
      });
    },
    async remove(name) {
      await bucket.file(name).delete({ ignoreNotFound: true });
    },
    async list(prefix) {
      const [files] = await bucket.getFiles({ prefix });
      return files.map((file) => file.name);
    },
  };
}
