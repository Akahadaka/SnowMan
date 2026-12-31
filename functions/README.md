# Functions

Cloud Functions for Firebase, second generation, project `snowrunner-mod-manager`. Deploying needs billing, and the owner's yes.

- One file per function in `src/`, and one line in `src/index.ts` that re-exports it. Add its name in `tests/index.test.ts`.
- Each function sets `region: REGION` and binds only its own secrets with `defineSecret`. Secrets never go into the repo.
- Keep the logic in plain functions that tests can call without Firebase.

```sh
npm ci
npm run check && npm test && npm run build
```
