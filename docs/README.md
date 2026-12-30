# Documentation Hub

This folder stores documentation updated after each iteration.

## Internal Docs
- [Architecture, session safety and development](internal/architecture.md)
- [Website: building, writing pages, deploying](internal/website.md)
- [Releasing: installer, portable version, website](internal/releasing.md)
- PR workflow and checklist template: `.github/pull_request_template.md`

## External Docs
The user guide is on the website, one page per subject: [`website/src/content/docs/docs`](../website/src/content/docs/docs).
There is no second copy here. A new page also needs a line in the `sidebar` of `website/astro.config.mjs`.

## Update Rule
After each completed iteration:
1. Update internal technical docs for implementation details.
2. Update external docs for user-visible changes.
3. Record migration or upgrade notes when applicable.

## Current Baseline
- Active baseline branch pattern: `feature/<iter>-<slug>` from `develop`
- Active spec: `plan/spec-27-update-shared-profiles.md`
