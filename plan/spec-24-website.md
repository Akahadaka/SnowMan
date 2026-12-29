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
- The address is one value in `website/src/site-details.mjs`.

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
- **AC-11** `/profiles/` offers the six ready-made profiles. Its lists of mods come from the files that players download, with the
  author and mod.io page of each mod. Mods with program code are marked. It says that the profiles have not been played yet.
- **AC-12** An update of `main` puts the website live. If the app's version is new, it also releases an installer and a portable
  version, after which the website offers the download by itself.
- **AC-13** The repository has the licence, and the website names it.

## Tests

`website/tests/built-site.test.mjs` covers AC-01 to AC-07 and AC-13 on `dist/`, `starter-profiles.test.mjs` covers AC-11, with Node's own test runner. AC-08 and AC-09 are checked in a browser.

## Decisions of the owner (2026-12-29)

1. The address is `snowrunner-mod-manager.web.app`.
2. The live site follows `main`, so that it matches the actual releases.
3. Until the first release, the button says "See releases on GitHub".
4. The licence is GPL-3.0. UnRAR, which unpacks mods, has a restriction that the GPL does not allow, so the README adds a
   permission for it under section 7 of the GPL. **The owner still has to confirm that addition.**
5. The deploy identity may be set up. It was, on 2026-12-29.
6. The ready-made profiles go online before anybody played them. Corrections follow if something is wrong.
7. Updates of `main` also build the releases, installable and portable. macOS may follow later.
