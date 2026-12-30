//! Encryption of what Flux keeps about browsing (store.rs). One random key per database, itself
//! protected by Windows (DPAPI, current user): only this Windows account on this computer can unwrap
//! it. Errors and logs never carry a value.
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, Generate, KeyInit, Payload},
    ChaCha20Poly1305, Nonce,
};
use windows::Win32::{
    Foundation::{LocalFree, HLOCAL},
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

const PREFIX: &str = "enc1:";
const NONCE_LEN: usize = 12;
/// Keeps other programs' blind DPAPI calls from opening the key. Not a secret.
const ENTROPY: &[u8] = b"Flux Browser database key v1";

/// The database key. The cipher wipes its copy when dropped (`zeroize` feature).
pub struct Key(ChaCha20Poly1305);

impl Key {
    /// A new random key, and its DPAPI-protected form to keep in the database.
    pub fn generate() -> Result<(Self, String), String> {
        let mut raw = chacha20poly1305::Key::generate();
        let made = dpapi_protect(&raw).and_then(|w| Ok((Self::from_raw(&raw)?, B64.encode(w))));
        wipe(&mut raw);
        made
    }

    pub fn unwrap(wrapped: &str) -> Result<Self, String> {
        let blob = B64
            .decode(wrapped)
            .map_err(|_| "the stored key is damaged".to_string())?;
        let mut raw = dpapi_unprotect(&blob)?;
        let key = Self::from_raw(&raw);
        wipe(&mut raw);
        key
    }

    fn from_raw(raw: &[u8]) -> Result<Self, String> {
        ChaCha20Poly1305::new_from_slice(raw)
            .map(Self)
            .map_err(|_| "the stored key has the wrong length".into())
    }

    /// `enc1:` + base64(nonce || ciphertext). `aad` names the place the value belongs to.
    pub fn seal(&self, plain: &str, aad: &str) -> String {
        let nonce = Nonce::generate();
        let p = Payload {
            msg: plain.as_bytes(),
            aad: aad.as_bytes(),
        };
        // Fails only for inputs of hundreds of GB.
        let sealed = self.0.encrypt(&nonce, p).expect("value too large");
        let mut out = nonce.to_vec();
        out.extend(sealed);
        format!("{PREFIX}{}", B64.encode(out))
    }

    /// None: not sealed, sealed with another key, altered, or moved from another place.
    pub fn open(&self, stored: &str, aad: &str) -> Option<String> {
        let data = B64.decode(stored.strip_prefix(PREFIX)?).ok()?;
        let (nonce, sealed) = data.split_at_checked(NONCE_LEN)?;
        let p = Payload {
            msg: sealed,
            aad: aad.as_bytes(),
        };
        let plain = self.0.decrypt(&Nonce::try_from(nonce).ok()?, p).ok()?;
        String::from_utf8(plain).ok()
    }
}

/// Overwrite in a way the compiler does not leave out.
pub fn wipe(b: &mut [u8]) {
    b.fill(0);
    std::hint::black_box(b);
}

fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "value too large".to_string())?,
        // DPAPI only reads its input blobs, despite the mutable pointer in the signature.
        pbData: data.as_ptr().cast_mut(),
    })
}

/// Copies a DPAPI output and frees it, wiping it first.
///
/// # Safety
/// `out` must be a blob that a successful DPAPI call just filled, not yet freed.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: per the contract, pbData points to cbData initialised bytes that we own.
    let s = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
    let v = s.to_vec();
    wipe(s);
    // SAFETY: DPAPI allocates its output with LocalAlloc; freed once, and `s` is not used again.
    unsafe { LocalFree(Some(HLOCAL(out.pbData.cast()))) };
    v
}

pub fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let (input, entropy) = (blob(data)?, blob(ENTROPY)?);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input blobs describe slices that outlive the call; `out` is a valid place for the
    // result, which `take` frees only when the call succeeded.
    unsafe {
        CryptProtectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
        .map_err(|e| format!("Windows could not protect the key: {e}"))?;
        Ok(take(out))
    }
}

pub fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let (input, entropy) = (blob(data)?, blob(ENTROPY)?);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `dpapi_protect`.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
        .map_err(|e| format!("Windows could not open the key: {e}"))?;
        Ok(take(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_binds_value_to_its_place() {
        let (k, wrapped) = Key::generate().unwrap();
        let a = k.seal("https://a.example/", "tabs.url:1");
        assert!(a.starts_with(PREFIX) && !a.contains("example"));
        assert_ne!(a, k.seal("https://a.example/", "tabs.url:1"), "fresh nonce");
        let again = Key::unwrap(&wrapped).unwrap();
        assert_eq!(
            again.open(&a, "tabs.url:1").as_deref(),
            Some("https://a.example/")
        );
        assert_eq!(again.open(&a, "tabs.url:2"), None);
        assert_eq!(again.open("https://a.example/", "tabs.url:1"), None);
        assert_eq!(again.open("enc1:AAAA", "tabs.url:1"), None);
        assert_eq!(Key::generate().unwrap().0.open(&a, "tabs.url:1"), None);
        assert!(Key::unwrap("AAAA").is_err());
    }
}
