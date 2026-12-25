# Session and cookie import/export

Move a logged-in session between machines or tools, or move cookies in from/out to Chrome and others.
**An export file is a bearer credential**: whoever holds it (and, if encrypted, the passphrase) can act as the
logged-in user. Treat it like a password manager export.

## `.flux-session` format (version 1)

JSON. Encrypted (default):

```json
{"flux_session":1,"encrypted":true,
 "kdf":{"alg":"argon2id","m_kib":65536,"t":3,"p":1,"salt":"<b64, 16 bytes>"},
 "cipher":{"alg":"xchacha20poly1305","nonce":"<b64, 24 bytes>"},
 "ciphertext":"<b64>"}
```

Plaintext (`plaintext:true` only): `{"flux_session":1,"encrypted":false,"payload":{...}}`.

Payload: `exported_at`, `app_version`, `session` `{name,color,user_agent,proxy}` (proxy never has credentials:
`valid_proxy` rejects them), `cookies` (same fields as the `Cookie` IPC type), `tabs` (http(s) URLs, max 200).
localStorage is not exported (`local_storage_origins` is rejected); cookies and tab URLs only.

## Crypto

- Key: Argon2id (64 MiB, 3 passes, 1 lane) over the passphrase and a random 16-byte salt -> 32 bytes.
- AEAD: XChaCha20-Poly1305 with a random 24-byte nonce. The associated data is
  `flux-session/1;argon2id;m=..;t=..;p=..;xchacha20poly1305`, so the header cannot be altered undetected.
- A wrong passphrase and a modified file give the same error. On import the KDF parameters are bounded
  (8-256 MiB, 1-10 passes) so a crafted file cannot demand unbounded work. Passphrase >= 8 characters.
- Salt and nonce come from the OS CSPRNG (new per export). Key bytes are overwritten after use (best effort).
- Passphrases, cookie values and keys are never logged. The IPC type redacts passphrases in `Debug`, the automation
  audit log records command name and tab id only, and rejected-message logging is suppressed for them.
  The Argon2 step runs on the UI thread (about 0.2 s).

## Behaviour

- Export reads cookies through CDP (`Network.getAllCookies`) from a live tab of the session; with none open, a blank
  helper tab is opened briefly. Import creates a **new** session (name de-duplicated with " (imported)"), applies
  color/UA/proxy (invalid ones are ignored and reported), sets the cookies and restores the tabs unloaded. With no
  tab to restore, a blank tab stays open: session cookies exist only while a view of the profile exists.
- `into_session_id` + `confirm:true` merges instead: cookies are set over matching ones, provided settings
  replace the current ones, tabs are added. Nothing is deleted.
- Files are written with create-new (never overwritten) to an absolute path with the expected extension, in an
  existing folder outside the WebView2 data folder (no `..`, no UNC/device paths). Default folder
  `<data root>/exports/` (inherits the user-profile ACL; there is no extra hardening).

## Cookie-only files

- `netscape`: cookies.txt, `domain<TAB>include_subdomains<TAB>path<TAB>secure<TAB>expiry<TAB>name<TAB>value`,
  HttpOnly cookies prefixed `#HttpOnly_`, expiry 0 = session. SameSite cannot be represented. Cookies with a
  tab/newline in a field are skipped (counted).
- `json`: EditThisCookie-compatible array (`domain, hostOnly, httpOnly, name, path, sameSite
  no_restriction|lax|strict|unspecified, secure, session, expirationDate, storeId, value`). Import accepts `expires` too.
- Host-only cookies are set by URL, so they stay host-only and `__Host-` cookies work. Rejected cookies are counted.

## Threat model

Protects against: a stolen or synced export file (encrypted mode), tampering, malformed/oversized files,
path tricks. Does not protect against: a weak passphrase, a plaintext export, malware or another process running as
the user (it can read the browser profile or drive an enabled automation API anyway), the passphrase being typed
into an untrusted automation client. Import from files you trust: a session file sets the session's cookies, UA and
proxy, and restores its tab URLs.
