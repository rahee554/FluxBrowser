//! CRX3 parsing + signature check and a zip-slip-safe unzip (docs/EXTENSIONS.md).
//! CRX3 = "Cr24" | u32 version=3 | u32 header_len | CrxFileHeader (protobuf) | zip.
//! Signed data = "CRX3 SignedData\0" | u32 len | signed_header_data | zip. We accept a CRX only if an
//! RSA-PKCS#1v1.5/SHA-256 proof verifies AND its key hashes to the crx_id. ECDSA proofs and CRX2 (SHA-1)
//! are refused.
use rsa::{
    pkcs1v15::{Signature, VerifyingKey},
    pkcs8::DecodePublicKey,
    signature::Verifier,
    PublicKey,
};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read, Write},
    path::Path,
};

#[derive(Debug)]
pub struct Crx<'a> {
    /// 32 chars a-p.
    pub id: String,
    /// SubjectPublicKeyInfo DER of the signing key (goes into manifest "key").
    pub key_der: Vec<u8>,
    pub zip: &'a [u8],
}

/// First 16 bytes of a SHA-256, each nibble mapped to a-p (Chromium extension id alphabet).
pub fn id_from_hash(h: &[u8]) -> String {
    h.iter()
        .take(16)
        .flat_map(|b| [b >> 4, b & 15])
        .map(|n| (b'a' + n) as char)
        .collect()
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let x = *b.get(*i)?;
        *i += 1;
        v |= ((x & 0x7f) as u64).checked_shl(shift)?;
        if x & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// Length-delimited fields of a protobuf message as (field number, bytes); other wire types are skipped.
fn fields(b: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    let (mut i, mut out) = (0, vec![]);
    while i < b.len() {
        let key = varint(b, &mut i)?;
        match key & 7 {
            0 => {
                varint(b, &mut i)?;
            }
            1 => i = i.checked_add(8)?,
            5 => i = i.checked_add(4)?,
            2 => {
                let n = varint(b, &mut i)? as usize;
                let end = i.checked_add(n)?;
                out.push((key >> 3, b.get(i..end)?));
                i = end;
            }
            _ => return None,
        }
    }
    (i == b.len()).then_some(out)
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Parse and verify a CRX3. `want` = the id the user asked for (store installs); a mismatch is rejected.
pub fn verify<'a>(data: &'a [u8], want: Option<&str>) -> Result<Crx<'a>, String> {
    if data.len() < 12 || &data[..4] != b"Cr24" {
        return Err("Not a CRX file".into());
    }
    match le32(&data[4..8]) {
        3 => {}
        2 => return Err("CRX2 packages (SHA-1 signed) are not supported".into()),
        v => return Err(format!("Unsupported CRX version {v}")),
    }
    let hlen = le32(&data[8..12]) as usize;
    if hlen > 1 << 20 {
        return Err("CRX header too large".into());
    }
    let header = data.get(12..12 + hlen).ok_or("Truncated CRX")?;
    let zip = &data[12 + hlen..];
    let bad = || "Malformed CRX header".to_string();
    let top = fields(header).ok_or_else(bad)?;
    let signed = top
        .iter()
        .find(|(n, _)| *n == 10000)
        .map(|(_, v)| *v)
        .ok_or_else(bad)?;
    let crx_id = fields(signed)
        .ok_or_else(bad)?
        .into_iter()
        .find(|(n, _)| *n == 1)
        .map(|(_, v)| v)
        .filter(|v| v.len() == 16)
        .ok_or_else(bad)?;
    let mut msg = b"CRX3 SignedData\0".to_vec();
    msg.extend((signed.len() as u32).to_le_bytes());
    msg.extend(signed);
    msg.extend(zip);
    for (_, proof) in top.iter().filter(|(n, _)| *n == 2) {
        let f = fields(proof).ok_or_else(bad)?;
        let get = |n| f.iter().find(|(k, _)| *k == n).map(|(_, v)| *v);
        let (Some(key), Some(sig)) = (get(1), get(2)) else {
            continue;
        };
        if Sha256::digest(key)[..16] != *crx_id {
            continue; // e.g. the Web Store publisher proof: not the developer key
        }
        let ok = PublicKey::from_public_key_der(key)
            .ok()
            .zip(Signature::try_from(sig).ok())
            .is_some_and(|(k, s)| VerifyingKey::<Sha256>::new(k).verify(&msg, &s).is_ok());
        if ok {
            let id = id_from_hash(crx_id);
            if want.is_some_and(|w| w != id) {
                return Err(format!(
                    "CRX id {id} does not match the requested extension"
                ));
            }
            return Ok(Crx {
                id,
                key_der: key.to_vec(),
                zip,
            });
        }
    }
    Err("CRX signature is invalid".into())
}

/// Zip entries. Icon-heavy packages are large (Wappalyzer: 13,888); bytes are capped by `MAX_TOTAL`.
const MAX_FILES: usize = 25_000;
pub const MAX_TOTAL: u64 = 200 << 20;

/// Extract `zip` into `dest` (created). Entries that escape `dest`, contain ':' (NTFS streams) or exceed
/// the caps abort the extraction. Never creates links.
pub fn unzip(zip: &[u8], dest: &Path) -> Result<(), String> {
    let mut a = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| format!("Bad zip: {e}"))?;
    if a.len() > MAX_FILES {
        return Err("Too many files in package".into());
    }
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for i in 0..a.len() {
        let mut f = a.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.into_owned();
        let rel = f
            .enclosed_name()
            .filter(|_| !name.contains(':'))
            .ok_or_else(|| format!("Unsafe path in package: {name}"))?;
        let out = dest.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        // Cap by what is actually inflated, not by the (forgeable) declared size.
        let n = std::io::copy(&mut f.by_ref().take(MAX_TOTAL - total + 1), &mut w)
            .map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())?;
        total += n;
        if total > MAX_TOTAL {
            return Err("Package is too large when unpacked".into());
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rsa::{
        pkcs1v15::SigningKey,
        pkcs8::EncodePublicKey,
        signature::{SignatureEncoding, Signer},
        PrivateKey,
    };

    fn pb(field: u64, v: &[u8]) -> Vec<u8> {
        let mut o = vec![];
        for mut x in [field << 3 | 2, v.len() as u64] {
            loop {
                let b = (x & 0x7f) as u8;
                x >>= 7;
                if x == 0 {
                    o.push(b);
                    break;
                }
                o.push(b | 0x80);
            }
        }
        // field key and length were pushed as two varints above, then the payload
        o.extend(v);
        o
    }

    pub fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, b) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// Build a CRX3 signed with a fresh 1024-bit key. Returns (crx bytes, extension id, key der).
    pub fn make_crx(zip: &[u8]) -> (Vec<u8>, String, Vec<u8>) {
        let sk = PrivateKey::new(&mut rand::rng(), 1024).unwrap();
        let der = sk.to_public_key().to_public_key_der().unwrap().to_vec();
        let hash = Sha256::digest(&der);
        let signed = pb(1, &hash[..16]);
        let mut msg = b"CRX3 SignedData\0".to_vec();
        msg.extend((signed.len() as u32).to_le_bytes());
        msg.extend(&signed);
        msg.extend(zip);
        let sig = SigningKey::<Sha256>::new(sk).sign(&msg).to_vec();
        let proof = [pb(1, &der), pb(2, &sig)].concat();
        let header = [pb(2, &proof), pb(10000, &signed)].concat();
        let mut out = b"Cr24".to_vec();
        out.extend(3u32.to_le_bytes());
        out.extend((header.len() as u32).to_le_bytes());
        out.extend(header);
        out.extend(zip);
        (out, id_from_hash(&hash), der)
    }

    #[test]
    fn crx3_verifies_and_rejects_tampering() {
        let z = zip_of(&[("manifest.json", b"{}")]);
        let (crx, id, _) = make_crx(&z);
        assert!(valid_id(&id));
        let c = verify(&crx, Some(&id)).unwrap();
        assert_eq!((c.id.as_str(), c.zip), (id.as_str(), &z[..]));
        // wrong requested id
        assert!(verify(&crx, Some(&"a".repeat(32))).is_err());
        // flipped payload byte
        let mut t = crx.clone();
        *t.last_mut().unwrap() ^= 1;
        assert!(verify(&t, None).is_err());
        // CRX2 and garbage
        let mut v2 = crx.clone();
        v2[4] = 2;
        assert!(verify(&v2, None).unwrap_err().contains("CRX2"));
        assert!(verify(b"PK\x03\x04", None).is_err());
        assert!(verify(&crx[..20], None).is_err());
    }

    #[test]
    fn unzip_caps_file_count() {
        let d = std::env::temp_dir().join(format!("dl-unzip-count-{}", std::process::id()));
        let names: Vec<String> = (0..=MAX_FILES).map(|i| i.to_string()).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
        let err = unzip(&zip_of(&files), &d).unwrap_err();
        assert!(err.contains("Too many files"), "{err}");
        assert!(!d.exists()); // refused before anything is written
    }

    #[test]
    fn unzip_blocks_slip_and_streams() {
        let d = std::env::temp_dir().join(format!("dl-unzip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let ok = zip_of(&[("manifest.json", b"{}"), ("sub/a.js", b"1")]);
        unzip(&ok, &d.join("ok")).unwrap();
        assert!(d.join("ok/sub/a.js").is_file());
        for evil in ["../evil.txt", "a/../../evil.txt", "C:/evil.txt", "x.txt:s"] {
            let z = zip_of(&[(evil, b"x")]);
            assert!(unzip(&z, &d.join("bad")).is_err(), "{evil}");
        }
        assert!(!d.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
