# Spec 17 — Splash screen

## Goal

SnowMan never shows a white window while it starts. The window has the app's background from its first
frame, with the logo in the middle and a small loading animation in the bottom right corner.

## Acceptance criteria

- **AC-01** The window is created with the background colour of the theme Windows uses, dark or light. The colours equal `base-100` of the app's themes.
- **AC-02** `index.html` holds the splash screen, so it is painted before any script has run.
- **AC-03** The splash screen goes as soon as the app has its state, or an error to show. It never
  delays the start.
- **AC-04** The animation stands still for people who asked Windows for less motion.

## Decisions

- The loading animation is SnowMan's own: a snowflake whose arms light up in turn. SnowRunner's
  animation is Saber's artwork, so it is not copied.
- The splash screen lives beside `app-root`, not in it. Angular empties `app-root` when it starts, which
  is before the state has arrived, and the animation would start again.

- The window is not hidden until the page is ready. The web engine can take seconds to load, and a
  coloured window at once is better than nothing.

## Tests

`app/src/app/splash-screen.spec.ts`, and a check of the real window during its start.
