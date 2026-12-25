---
paths:
  - apps/desktop/src/{ipc,webviews,platform,automation,cookie,net,assets}.rs
  - apps/desktop/src/app/{sessionio,cdp,netcmd,extcmd}.rs
  - apps/desktop/src/ext/**/*.rs
  - crates/flux-mcp/**/*.rs
---

Security-sensitive module. Before editing: only the chrome WebView (`flux://ui/`) gets IPC; keep
`deny_unknown_fields` and origin checks; no secrets in logs; automation/MCP stay off unless `Settings::effective().agent_control`;
`unsafe` needs a SAFETY comment. Any change needs a test and a `security-reviewer` pass
(skills: `ipc-security`, `session-isolation`, `network-and-privacy`, `automation-and-mcp`).
