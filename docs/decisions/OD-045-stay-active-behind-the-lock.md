# OD-045: "Stay active" tabs of the secret profile while it is locked

**Status:** PROPOSED. Security boundary (OD-028), so nothing changes before the owner says yes.
Owner chat, 2026-12-31: "we cliked stay active in the tab settings and lock the profile and came back unlock it and it still reloads why"

## Why it reloads

Locking closes every page of the secret profile (`lock_secret` in `browser.rs`), because its files can only be encrypted while no page
uses them. "Stay active" only speaks to the memory saver, so the lock ignores it, and nothing in Flux says so.

Today one switch keeps the pages: Settings, the profile, "Notifications while it is locked". It keeps **all** pages of the profile.

## Proposal

- A tab with "Stay active" stays loaded behind the lock. It is hidden and silent, and there is no reload after the PIN.
  Tabs without it are closed as today.
- Choosing "Stay active" in the secret profile says once what it costs.

## What it costs

All tabs of the profile share one folder, so a single running tab keeps **all** files of the profile (cookies, sign-ins) unencrypted
on the disk until that tab or Flux is closed. The PIN still protects the window. It does not protect against somebody who reads the
disk, or another program of the same Windows user.

## Question for the owner

May "Stay active" keep a tab running while the profile is locked, with that cost? Recommended: yes, because the user chooses it per
tab and is told.
