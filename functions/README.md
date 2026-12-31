# Functions

Cloud Functions for Firebase, second generation, project `snowrunner-mod-manager`. Deploying needs billing, and the owner's yes.

- One file per function in `src/`, and one line in `src/index.ts` that re-exports it. Add its name in `tests/index.test.ts`.
- Each function sets `region: REGION` and binds only its own secrets with `defineSecret`. Secrets never go into the repo.
  `usage` has a region of its own, next to Google's address in the EU.
- Keep the logic in plain functions that tests can call without Firebase.

```sh
npm ci
npm run check && npm test && npm run build
```

## Before any deploy

The `firebase` command is not part of this folder. `npx` gets it, in the version that `website.yml` uses too. In PowerShell, from the
main folder of the repo:

```powershell
npm --prefix functions ci
npx firebase-tools@16.0.1 login        # opens the browser
npx firebase-tools@16.0.1 login:list   # is it the right account?
npx firebase-tools@16.0.1 projects:list # has to show snowrunner-mod-manager
```

**This has to work before the first deploy**, because the emergency stop of `usage` needs the same tool and sign-in. It
does not use the gcloud configuration.

- Deploy one function by its name, never `--only functions`, which deploys all of them.
- Any deploy still asks for the settings and secrets of **all** functions, if they are missing: `MODIO_API_KEY` for
  `publishCatalogue`, and `GA_API_SECRET`, `GA_MEASUREMENT_ID` and `USAGE_ENABLED` for `usage`. They share the file
  `functions/.env.snowrunner-mod-manager`, see step 4 below.
- If the other function is not wanted yet, type `none` for its secret, and set the real one before its own deploy. If `usage` is
  the one that waits, write both lines of the file first, with `USAGE_ENABLED=false`.

## `publishCatalogue`, the list of mods

`src/publish-catalogue.ts` starts it every hour, `src/catalogue-publisher.ts` does the work. Nobody can call it from outside. The rules
are in [spec 25](../plan/spec-25-modio-catalogue-service.md), and the steps for its bucket, key and deploy in
[architecture.md](../docs/internal/architecture.md#setting-the-service-up).

## `usage`, the relay for usage data

`src/usage.ts` checks an event from SnowMan and passes it on to Google Analytics. The rules are in
[spec 26](../plan/spec-26-usage-analytics.md). `tests/events.json` is shared with the tests of the app.

| Answer        | Reason                                                                   |
| ------------- | ------------------------------------------------------------------------ |
| 204           | Google has accepted the request                                          |
| 400           | a field, a value or the event is not as expected, or the body is no JSON |
| 405, 415, 413 | not `POST`, not `application/json`, more than 1 KB                       |
| 429           | 5,000 events were sent today (UTC), or the platform is busy              |
| 502           | Google did not answer within 3 seconds, or answered with an error        |
| 503           | `USAGE_ENABLED` is not `true`, or the platform has a problem             |

### Try it with the real app, on this PC

```sh
node tests/local-relay.mjs
```

It listens on `http://127.0.0.1:5055/usage`, prints what Google would receive, and sends nothing. Start SnowMan with
`SNOWMAN_USAGE_URL` set to that address, and with `SNOWMAN_DATA_DIR` set to an empty folder, so that your own data stays out of it.

### The owner's steps for the first deploy

First do what is [above](#before-any-deploy). Then in this order, in PowerShell, from the main folder of the repo. The Google
Analytics property comes first; see the spec. The region and the name of the function do not change after the first release, because
released apps know its address.

Every `gcloud` line has to use the gcloud configuration `nashwalt`, and sets it itself.

1. **Link billing and set the spend cap.** Firebase console, Usage and billing: change to the Blaze plan, then Service-level spend
   caps, Cloud Functions. The cap covers all functions of the project, so `publishCatalogue` too. It can react some minutes late, and
   stops them for the rest of the month.

2. **Exclude the logs.** The platform logs each request with its IP address, and prints a body that is no JSON. One exclusion drops
   both. It keeps the entries of our own code (`source` is `relay`) and the platform's messages about the service. Anything else that
   Node prints is dropped as well. It does not work backwards, so it has to exist before the deploy.

   ```powershell
   # With the gcloud configuration "nashwalt"
   $env:CLOUDSDK_ACTIVE_CONFIG_NAME='nashwalt'; gcloud logging sinks update _Default --project=snowrunner-mod-manager '--add-exclusion=name=usage-relay,filter=resource.type=cloud_run_revision AND resource.labels.service_name=usage AND NOT jsonPayload.source=relay AND NOT logName:varlog'
   ```

   Look at the result. It has to list `usage-relay` once, with the whole filter:

   ```powershell
   # With the gcloud configuration "nashwalt"
   $env:CLOUDSDK_ACTIVE_CONFIG_NAME='nashwalt'; gcloud logging sinks describe _Default --project=snowrunner-mod-manager
   ```

3. **Set the secret.** It is in Google Analytics under Admin, Data streams, the stream of the app, Measurement Protocol API secrets.
   The command asks for the value, so it does not end up in the history of the shell:

   ```powershell
   npx firebase-tools@16.0.1 functions:secrets:set GA_API_SECRET
   ```

4. **Write the settings** into `functions/.env.snowrunner-mod-manager`. Git ignores this file, because with the measurement id others
   could send false data to Google without the relay. Anything but `true` is off.

   ```
   GA_MEASUREMENT_ID=G-XXXXXXXXXX
   USAGE_ENABLED=true
   ```

5. **Deploy only this function.** If it offers to clean up old images, accept.

   ```powershell
   npx firebase-tools@16.0.1 deploy --only functions:usage
   ```

   A changed setting or secret counts only after the same command. The address is
   `https://europe-west1-snowrunner-mod-manager.cloudfunctions.net/usage`.

6. **Check it by hand**, as below. Only when that is done, set the repository variable `SNOWMAN_USAGE_URL` to the address, just before
   the merge into `main` that makes the next version. The privacy page has to be online before that version is: see "What the
   owner has to do" in [spec 26](../plan/spec-26-usage-analytics.md).

### Check by hand after the first deploy (AC-09)

1. Google's validation server gets the example that the tests compare with. The answer has to have empty `validationMessages`. Events
   sent there do not show in reports, and it checks neither the measurement id nor the secret, so leave the real secret out.

   ```powershell
   $message = Get-Content functions/tests/google-message.json -Raw | ConvertFrom-Json
   $message | Add-Member validation_behavior ENFORCE_RECOMMENDATIONS
   Invoke-RestMethod -Method Post 'https://region1.google-analytics.com/debug/mp/collect?measurement_id=G-XXXXXXXXXX&api_secret=none' -ContentType application/json -Body ($message | ConvertTo-Json -Depth 5) | ConvertTo-Json -Depth 5
   ```

2. Send two events through the relay, the second from another client and without a country. Both answers have to be 204.

   ```powershell
   $relay = 'https://europe-west1-snowrunner-mod-manager.cloudfunctions.net/usage'
   $first = '{"format":1,"client":"1111111111.1","session":1111,"elapsed_ms":5300,"version":"0.0.1","windows":"11","country":"CA","event":{"name":"game_started","store":"steam","mods":"with","outcome":"ok"}}'
   $second = $first.Replace('1111111111.1', '1111111111.2').Replace('"country":"CA",', '')
   (Invoke-WebRequest -UseBasicParsing -Method Post $relay -ContentType application/json -Body $first).StatusCode
   (Invoke-WebRequest -UseBasicParsing -Method Post $relay -ContentType application/json -Body $second).StatusCode
   ```

3. Send a body that is no JSON. The answer has to be 400, which PowerShell shows as an error.

   ```powershell
   Invoke-WebRequest -UseBasicParsing -Method Post $relay -ContentType application/json -Body '{"check-by-hand" oops}'
   ```

4. After a few minutes, look in Logs Explorer for `resource.type="cloud_run_revision" resource.labels.service_name="usage"`. There
   must be no request, no IP address and no `check-by-hand`. If there is, delete the function, and correct the exclusion first.

5. After two days, a report in Google Analytics has to show two users, one in Canada and one without a country, Windows 11,
   `app_version` 0.0.1 and `store` steam. Google also answers with success if it throws an event away, so only this shows that
   it works. Then delete the two users by their client ids.

### Stop it

- Not urgent: set `USAGE_ENABLED=false` and deploy again. Requests are still answered, and still cost.
- **At once: delete the function.** SnowMan works as before without it. The next deploy brings it back at the same address.

  ```powershell
  npx firebase-tools@16.0.1 functions:delete usage --region europe-west1
  ```
