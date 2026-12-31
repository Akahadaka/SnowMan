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

The site says that there is no release yet until GitHub has one: CI asks GitHub and sets `HAS_RELEASE` for the build. To see the
other state here, build with `HAS_RELEASE=true`. If the address changes, `SITE_URL` is the only place.

## Ready-made profiles

`src/content/docs/profiles.mdx` describes them, and the lists of mods come from the files in `public/profiles/`. When a file
gets another mod, add its author, page and size to `src/data/starter-profile-mods.json`, and `hasCode` if it has `.dll` or
`.asi` files. The build stops if one is missing. How the profiles were made is in `research/starter-profiles` of the planning repo.

Each file has a fixed `share_id`, so that SnowMan updates the profile of somebody who imports a newer version. Never change it. When
the mods of a profile change, set `shared_at` to that time, and put the time before it in front of `history`. `VERSIONS` in
`make-profiles.py` does both.

## Google Analytics

Off while `GOOGLE_TAG_ID` in `site-details.mjs` is empty. With it, every site asks for cookies, but only the one at `SITE_URL` loads
Google's tag. So previews and your own PC never count as visits.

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
and the live site from `main`. These repository variables turn it on, and all three are set:

| Variable | Value |
|---|---|
| `GCP_WORKLOAD_IDENTITY_PROVIDER` | `projects/846637249625/locations/global/workloadIdentityPools/github/providers/snowman` |
| `GCP_DEPLOY_ACCOUNT` | `website-deploy@snowrunner-mod-manager.iam.gserviceaccount.com` |
| `WEBSITE_LIVE_BRANCH` | `main`, so that the documentation matches the released version |

To deploy the live site without a change: **Actions** > **Website** > **Run workflow**, on `main`. To stop all deploys, delete
the variables.

GitHub proves to Google which repository a workflow runs in, so no key is stored. The account can only deploy Hosting. Google
has no role for previews alone, so a workflow on any branch of this repository could also deploy the live site.

This is how the identity was made, on 2026-12-29:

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
