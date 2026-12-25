---
name: ui-development
description: Flux browser chrome UI (Svelte 5 + TypeScript in ui/src) - design tokens, component patterns, edition gating, overlays, build and live verification. Main Opus session only. Use for any UI change or UI review.
---

# UI development (Opus only)

**Purpose.** A consistent, fast, minimal browser chrome.

**When to use.** Any change in `ui/src/**` or `ui/index.html`. Subagents may use it to review and report, never
to edit (a PreToolUse hook blocks subagent UI edits).

**Required context.** docs/UI_DESIGN.md; tokens in `ui/src/app.css` (`--text`, `--text-muted`, `--danger`,
`--scheme-secure`, `--scheme-insecure`, `light-dark()`); store `ui/src/lib/store.svelte.ts`; IPC
`ui/src/lib/ipc.svelte.ts`; types `ui/src/lib/types.ts`.

**Workflow.**
1. Rust owns state; components render `app.s` and `send()` commands. No browser state in the UI.
2. Developer features: gate on the runtime setting with `feat(key)` from `edition.ts`; list a
   new switch in `FEATURES` there.
3. Popups/menus: use `useOverlay`; avoid chained close/open (causes page snapshot swaps).
4. Never rename local classes to names that exist globally in `app.css` (`.field` caused the two-box address bar).
5. Theme both light and dark; respect `prefers-reduced-motion`; keep text contrast ≥ 4.5:1.
6. Page-derived strings render as text only; keep the CSP in `ui/index.html` strict.

**Constraints.** Smallest diff; no new UI dependency; keep keyboard access and aria labels.

**Verification.** `cd ui && npm run check && npm run build` (there is one UI build). Then run `scripts\dev.ps1` and look at it (screenshot-verification in testing skill). A UI
change is not done until seen in the running app.

**Related.** docs/UI_DESIGN.md · docs/TAB_MANAGEMENT.md · docs/EDITIONS.md
