---
name: git-workflow
description: Flux git rules - inspecting the tree before changes, focused commits when the owner asks, worktrees for parallel agents, what never gets committed. Use before any git write, before parallel implementation, or when preparing a commit or PR.
---

# Git workflow

**Purpose.** Preserve owner work and history; keep changes reviewable.

**When to use.** Before editing a dirty tree; when several implementers run at once; when the owner asks for a
commit or PR.

**Before changes.** `git status --short` and `git diff --stat`. Uncommitted owner changes are not yours: do not
reformat, revert, or stage them. Note them in the report.

**Parallel implementers.** Two agents may edit at once only if their file sets are disjoint. Otherwise use
`isolation: "worktree"` on the Agent call and integrate the diff after review.

**Commits (only when the owner asks).** One logical change per commit; message `area: imperative summary`
(e.g. `webviews: retry chrome ready handshake`), body says why and how it was verified. Branch off `main`
when on it. Never: force-push, rewrite shared history, delete branches, publish releases, `git clean`,
`git reset --hard`, without the owner asking.

**Never commit.** `.env*`, `target/`, `dist/`, `ui/dist/`, `node_modules/`, `*.db`, `*.log`, `automation.json`,
`.claude/settings.local.json`, signing material.

**Related.** CONTRIBUTING.md · CLAUDE.md "Git safety"
