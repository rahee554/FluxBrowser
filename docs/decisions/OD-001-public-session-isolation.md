# OD-001 Per-tab session isolation in the public browser

Status: DECIDED 2026-12-30, option B, see OD-035 · Date: 2026-12-05 · Raised by: foundation audit (main session) · Blocks: P2-4, P2-5, P3-5

## Problem
The 2026-12 master brief calls independent per-tab sessions (multiple accounts on one site) "a major
differentiating feature" for all users. CLAUDE.md's confirmed product rule says: public has "No tab-isolated
sessions"; isolated tab accounts are Developer Mode only. Both cannot be true.

## Current approach
Code supports isolated sessions as named WebView2 profiles in one environment (`webviews.rs`, `browser.rs`).
Public UI still shows account menus and defaults new tabs to isolated (defects D-06, D-10), which is what the
backlog planned to remove (P2-4).

## Options
| Option | Pros | Cons |
|---|---|---|
| A. Keep rule (Developer Mode only) | Simplest public UI; less memory per window; matches prior decision | Loses the brief's differentiator for ordinary users |
| B. Public "containers": user-created named sessions, tab default stays shared | Differentiator kept; tabs only isolate when the user asks | Each container = 1 profile (memory cost unmeasured); more UI; isolation tests become public-critical |
| C. Full per-tab isolation by default | Maximum separation | Highest memory; breaks expected "logged in everywhere" behaviour; contradicts speed-first rule |

Security: B and C put the isolation invariant on the public critical path (already tested in e2e, dev only).
Performance: per-profile memory not measured yet (research: docs/research/ENGINE_EXTENSIONS_AUTOMATION.md §5).

## Recommendation
A now, B later: finish P2-4 (clean public default), ship private window (P3-5), measure per-profile memory,
then decide B with numbers. Do not do C.

## Owner decision
Option B, asked for in chat on 2026-12-30: [OD-035](OD-035-isolated-tabs-in-normal-use.md).
