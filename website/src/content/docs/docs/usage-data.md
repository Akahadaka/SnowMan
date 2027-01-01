---
title: Usage data and crash reports
description: What the notice about usage data and crash reports means, and how to turn them off.
---

SnowMan sends usage data to Google Analytics. It shows which parts of SnowMan are used and what fails, so that we know
what to improve. When its own program fails, it sends a crash report to Sentry, so that we can repair it. **Both are on unless
you turn them off.**

## The notice

SnowMan tells you about them in a notice at the bottom of the window:

- **Turn off**: nothing more is sent of what the notice names.
- **Keep on**: it stays on, and the notice goes away.
- **If you do nothing, it stays on.** Nothing is sent while you see the notice for the first time. SnowMan starts sending
  the next time it runs, and shows the notice again until you answer.

The notice also comes back if SnowMan is to send something new. If you turned usage data off, it stays off,
and crash reports start switched off too.

## Change your mind

The switches are under **Settings** > **Usage data** and **Settings** > **Crash reports**. They also work while you play.
Below each is a complete list of what is sent. Paths, names, saves and which mods you have are never part of it.

If you see neither the notice nor the switches, your copy of SnowMan sends neither. That is so if you built it
yourself from the source code.

## Have old data deleted

Crash reports do not say whose they are, so we cannot find yours. Sentry deletes them by itself after at most 90 days.

Usage data that was already sent is stored under a random id. **Settings** > **Usage data** shows it, once there is one.

1. Copy the id first. When you turn usage data off, SnowMan deletes it, and shows the old one only until you close
   SnowMan or switch usage data on again.
2. Send it to the email address on the [privacy page](/privacy/). Do not put it in a GitHub issue, where everybody can
   read it.

If you switch usage data on again, SnowMan makes a new id.

The [privacy page](/privacy/) says who receives the data and how long it is kept.
