# OD-030 Encryption of browsing data on disk

Status: APPROVED 2026-12-29 (owner chat). The means below are the implementer's choice. Tasks: ENC-1..4.

## Owner request, quoted

"the data cookies of the private tab should be stored properly encrypted not just secret even all others should be stored encrypted
only oursite can decrypt it"

## What is encrypted

| Data | How | Who can open it |
|---|---|---|
| Private tabs | Nothing is written (InPrivate, OD-027) | - |
| Secret profile: every file of its engine folder | While locked, one sealed file (`vault.rs`): X25519 and ChaCha20-Poly1305. The private key is wrapped with Argon2id from the PIN, then by Windows (DPAPI) | Who knows the PIN, and only as this Windows user (short PINs: see Limits) |
| Secret profile: addresses and titles of its tabs in `flux.db` | Sealed to the same key | as above |
| `flux.db`: tabs, history, bookmarks, closed tabs, site zoom, settings | `crypt.rs`: ChaCha20-Poly1305, key wrapped by DPAPI | Programs of this Windows user |
| Cookie values of all other profiles | By WebView2 itself, key wrapped by DPAPI | Programs of this Windows user |
| Site storage, cache and history files of other profiles | **Not encrypted.** WebView2 writes them and offers no switch | Everyone who can read the folder |

## Limits

- "Only Flux can decrypt it" is not possible for data that opens without a password: every program of the same Windows user can ask
  Windows for the same key. The secret profile is different, because its key needs the PIN.
- A short PIN of digits holds off a person at the keyboard, not a program: one that runs as the same Windows user can copy the record and
  try all four-digit PINs in minutes, past the pauses Flux makes. In a portable copy anybody who has the drive can. A longer password
  is the protection against that.
- While Flux runs, addresses of locked tabs are in its memory.
- While the secret profile is unlocked, its files are in use and readable. After a crash they stay so until Flux starts again, which
  encrypts them before anything else.
- Deleted plain files may be recovered from the disk by special tools. BitLocker or device encryption covers that and the open rows above.
- A portable copy keeps `flux.db` plain, because a Windows key would not open it on the next computer. Its secret profile has the PIN only.
- An older Flux cannot read the encrypted `flux.db`. If Windows cannot open the key (another user, a reset account), the file is kept
  under a new name and Flux starts empty and says so.

## New dependency

`x25519-dalek` (RustCrypto family; its curve library was already in the build). Sealing works without the PIN, which is needed to
encrypt at a crash, at lock and at exit.
