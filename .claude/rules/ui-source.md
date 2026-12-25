---
paths:
  - ui/src/**
  - ui/index.html
---

UI source is authored only by the main Opus session (subagents are blocked by a hook). Use tokens from
`ui/src/app.css` and patterns from docs/UI_DESIGN.md. Developer Mode UI must use `feat(key)` from
`ui/src/lib/edition.ts`. There is one UI build: run `npm run build` and verify in the running app before calling it done.
