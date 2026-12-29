# Website

The code is in `website/` (Astro and Starlight), the reasons are in [spec 24](../../plan/spec-24-website.md).

| Where | What |
|---|---|
| `src/site-details.mjs` | The address, the GitHub links, and whether there is a release yet |
| `src/pages/index.astro` | The landing page |
| `src/content/docs/docs/` | The user guide, one page per subject. The order is in `astro.config.mjs` |
| `src/components/shared-head.astro`, `site-footer.astro` | In every page, landing page and docs alike |
| `src/styles/theme.css` | The colours of the app, for both |
| `tests/built-site.test.mjs` | Checks `dist/`: links, weight, nothing from other servers, and more |

```sh
cd website
npm ci
npm start                                      # while writing; without search
npm run check && npm run build && npm test     # what CI does
npx firebase-tools@16.0.1 emulators:start --only hosting --project demo-snowman   # from the root: 404s, redirects and search
```

After the first release, set `HAS_RELEASE` to `true`. If the address changes, `SITE_URL` is the only place.

## Pictures

`src/assets/app-*.webp` are screenshots of the app with its pretend backend (`npm start` in `app/`), wide and narrow, light and dark.
`public/social-preview.png` is what other sites show with a link. The scripts that make them are in the planning repo, in
`feature/24-website` (`shoot.mjs`, `social.mjs`). Take them again when the app changes visibly.

## Things to know

- Astro drops a line break beside an element. Where a space belongs there, write `{' '}`. A test finds words that are glued together.
- Starlight is 0.x: a minor version can break things. Versions are exact, so update on purpose and run the tests.
- `npm audit` reports `css-what` and `domutils`. They come with Astro's SVG optimiser, run only while building, and only see
  our own files.
- Free transfer is limited to about 360 MB a day, and going over it takes the site offline. Keep pictures small. The tests have limits.
- Firebase blocks `.exe` files without billing. Installers belong on GitHub Releases.
- Files in `/_astro/` have names that change with their content, yet are cached for a day only. Firebase sends the same header
  with a 404 in that folder, so a longer time would keep a page broken for somebody who asked for a file between two deploys.
- A deploy replaces the whole site. Data that something else publishes cannot be on the same Hosting site.

## Deploying

`.github/workflows/website.yml` builds and tests every pull request. It also deploys a preview for pull requests from this repository
and the live site from one branch, once these repository variables exist:

| Variable | Value |
|---|---|
| `GCP_WORKLOAD_IDENTITY_PROVIDER` | `projects/846637249625/locations/global/workloadIdentityPools/github/providers/snowman` |
| `GCP_DEPLOY_ACCOUNT` | `website-deploy@snowrunner-mod-manager.iam.gserviceaccount.com` |
| `WEBSITE_LIVE_BRANCH` | `develop` or `main` |

Setting the variables deploys nothing by itself. Choose **Re-run all jobs** on the latest Website run of the live branch, or push a
change of the website.

GitHub proves to Google which repository a workflow runs in, so no key is stored. The account can only deploy Hosting. Google
has no role for previews alone, so a workflow on any branch of this repository could also deploy the live site.

This is how the identity is made. **It has not been done yet.**

```powershell
$env:CLOUDSDK_ACTIVE_CONFIG_NAME = 'nashwalt'
$project = 'snowrunner-mod-manager'
$account = "website-deploy@$project.iam.gserviceaccount.com"
gcloud services enable iam.googleapis.com iamcredentials.googleapis.com sts.googleapis.com --project $project
gcloud iam workload-identity-pools create github --location global --project $project
gcloud iam workload-identity-pools providers create-oidc snowman --location global --project $project `
  --workload-identity-pool github --issuer-uri 'https://token.actions.githubusercontent.com' `
  --attribute-mapping 'google.subject=assertion.sub,attribute.repository_id=assertion.repository_id' `
  --attribute-condition "assertion.repository_id == '1217798100'"
gcloud iam service-accounts create website-deploy --project $project
Start-Sleep 60  # A new account is not known everywhere at once.
foreach ($role in 'firebasehosting.admin', 'serviceusage.serviceUsageConsumer', 'serviceusage.apiKeysViewer') {
  gcloud projects add-iam-policy-binding $project --member "serviceAccount:$account" --role "roles/$role" --condition None
}
gcloud iam service-accounts add-iam-policy-binding $account --project $project --role roles/iam.workloadIdentityUser `
  --member 'principalSet://iam.googleapis.com/projects/846637249625/locations/global/workloadIdentityPools/github/attribute.repository_id/1217798100'
```
