# Security policy

## Report a vulnerability

Please do not open a public issue. Use GitHub's private form:
[Report a vulnerability](https://github.com/rahee554/FluxBrowser/security/advisories/new).

Include the version, the steps to reproduce it and what an attacker could do. We aim to answer within 7 days and to fix it or
share a plan within 90 days. Please give us that time before you publish.

## Scope

In scope: leaks between sessions (cookies, storage, cache, proxy credentials), pages reaching the browser's own interface, the
local automation API (its token, listening only on this computer), and the MCP server.

Only the latest release is supported.

Threat model and design rules: [docs/SECURITY.md](docs/SECURITY.md).
