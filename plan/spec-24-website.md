# Spec 24: Website

Status: **in progress**. Shares `firebase.json` with specs 25 (catalogue service) and 26 (analytics).

## Goal

A public website on Firebase Hosting (`snowrunner-mod-manager`): a landing page that lets a player judge in a minute
what SnowMan does and whether to trust it with their game, and the documentation.

## Design

- **Astro and Starlight**, in `website/`, separate from the app. One static project gives a landing page of our own, Markdown
  docs, search without an outside service, dark mode and a sitemap. Starlight is still 0.x, so versions are pinned exactly.
- **One source for the user guide:** it moves from `docs/external/user-guide.md` to `website/src/content/docs/docs/`, one page
  per subject. Starlight expects its pages there. A copy in `docs/` would drift.
- **`firebase.json` and `.firebaserc` are at the root of the repo**, because Hosting and the functions of 25 and 26 share them.
- **Real 404s.** There are no rewrites to `index.html`, so an unknown address gives `404.html` with status 404.
- **Installers stay on GitHub Releases.** Firebase blocks `.exe` files without billing, and transfer is limited.
- **No analytics and nothing from other servers.** Spec 26 adds analytics with its consent. The footer has a place for its
  privacy page and cookie settings.
- **The page weighs little.** Free transfer is 360 MB a day by one official page, and going over it takes the site offline.
- Everything that depends on an open question (address, first release) is one value in `website/src/site-details.mjs`.

## Acceptance criteria

- **AC-01** `npm ci && npm run build` in `website/` works and gives `dist/404.html`, `robots.txt` and a sitemap that robots names.
- **AC-02** Every internal link and image in the built site leads somewhere, anchors included.
- **AC-03** All of the old user guide is in the docs, and `docs/external/` holds no second copy.
- **AC-04** The built pages load nothing from other servers.
- **AC-05** The landing page weighs under 500 KB on a first visit, images included, and no single file is over 300 KB.
- **AC-06** Every page has a title, a description, one `h1` and a canonical link on the chosen address, with a trailing slash.
- **AC-07** The landing page says what SnowMan does, shows it, has a download link that suits the state of releases, explains how
  the game stays reversible, links to docs and GitHub, and says that SnowMan is not affiliated with the game's makers.
- **AC-08** On the site served by Firebase's emulator: an unknown address gives 404, an address without its trailing slash
  redirects once, and search finds a word from the guide.
- **AC-09** Light, dark and phone widths look right. The landing page works by keyboard and meets WCAG AA contrast.
- **AC-10** CI builds and tests the website on every pull request. Previews and the live deploy use no stored key.

## Tests

`website/tests/built-site.test.mjs` covers AC-01 to AC-07 on `dist/`, with Node's own test runner. AC-08 and AC-09 are checked in a browser.

## Open questions for the owner

1. The address: `snowrunner-mod-manager.web.app`, or a custom domain.
2. Whether the live site follows `develop` or `main`.
3. What the download button does until the first release.
4. The licence.
5. Leave for the deploy identity in the Google project, and for the first live deploy.
6. Ready-made profiles as downloads: in this iteration or the next one. See below.

## Follow-up: ready-made profiles

Six profiles that players can download and open in SnowMan (idea of the owner, prepared in `research/starter-profiles` of the planning
repo). Not part of this iteration's criteria: nobody has played them yet, and without a release nobody can open them.

- A page at `/profiles/`, built from the `.snowman` files themselves, so that the lists of mods cannot differ from the downloads.
- It shows the date they were made, which mods contain program code and stay off, and links to mod.io and the authors. It uses no pictures
  of mod authors.
- It goes live only after the owner has played them.
