//! `entry.jar`: the small signed file at the top of an F-Droid-format repository.
//!
//! A JAR is a zip. This one holds `entry.json` (see `index`) and a signature over it
//! made the way Java signs a JAR:
//!
//! * `META-INF/MANIFEST.MF` names `entry.json` with its digest;
//! * `META-INF/<NAME>.SF` carries the digest of the manifest (and of each of its
//!   sections);
//! * `META-INF/<NAME>.RSA` is a PKCS #7 `SignedData` whose one signer signed the
//!   `.SF` file, and which carries that signer's certificate.
//!
//! The SHA-256 of that certificate is the repository's fingerprint: the thing a
//! person is shown, a link carries, and Crumpet keeps for each repository it knows.
//! So the chain is: fingerprint → certificate → signature → `.SF` → manifest →
//! `entry.json` → (by the sha256 it names) the index and its lists of changes.
//!
//! What is held to, as F-Droid's own client holds to it (`JarIndexVerifier.kt`,
//! `EntryVerifier.kt`): one signer, one certificate, no MD5 or SHA-1 digests. The
//! certificate's dates are not looked at, as there: these are self-signed keys kept
//! for decades, and the fingerprint is what vouches for them.
//!
//! References:
//! * JAR signing: <https://docs.oracle.com/en/java/javase/21/docs/specs/jar/jar.html#signed-jar-file>
//! * PKCS #7 `SignedData`: RFC 2315, section 9
//! * F-Droid's client: <https://gitlab.com/fdroid/fdroidclient/-/blob/master/libs/index/src/androidMain/kotlin/org/fdroid/index/JarIndexVerifier.kt>
//!
//! [Checked against the real `entry.jar` of f-droid.org, guardianproject.info,
//! molly.im, threema.ch and cdn.kde.org on 2026-12-18: all RSA, 2048 to 4196 bits,
//! SHA-256, no signed attributes. The path with signed attributes is what Java's
//! `jarsigner` writes, and is covered by a fixture made with it. Keys other than RSA
//! are refused: none of the repositories looked at uses one.]

use sha2::{Digest, Sha256, Sha384, Sha512};
use std::io::Read;

/// The most an `entry.jar` may weigh. F-Droid's own is under 3 KB.
pub const JAR_AT_MOST: u64 = 1 << 20;
/// The most one file inside it may unpack to.
const FILE_AT_MOST: u64 = 4 << 20;

/// What a signed `entry.jar` turned out to hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// `entry.json`, as signed.
    pub entry: Vec<u8>,
    /// The SHA-256 of the signer's certificate, as 64 lower-case hex digits.
    pub fingerprint: String,
}

/// Why an `entry.jar` was not believed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Not a zip, or without the files a signed JAR has.
    NotSigned(&'static str),
    /// The digests or the signature do not add up.
    BadSignature(&'static str),
    /// Signed properly, by a key other than the one expected.
    WrongSigner { expected: String, found: String },
    /// Signed in a way that is not checked here.
    CannotCheck(&'static str),
}

/// A fingerprint as people write it ("43:23:8D:…", "43238d…", with spaces) as 64
/// lower-case hex digits. `None` for anything else.
pub fn fingerprint(said: &str) -> Option<String> {
    let hex: String = said.chars().filter(|c| !matches!(c, ':' | ' ' | '-')).collect::<String>().to_ascii_lowercase();
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

/// Check an `entry.jar` and hand back the `entry.json` its signer signed. With a
/// fingerprint in `expected`, anything signed by another key is refused; without
/// one, the fingerprint found is the caller's to show and to keep.
pub fn verify(jar: &[u8], expected: Option<&str>) -> Result<Signed, Refused> {
    let files = unzip(jar).ok_or(Refused::NotSigned("it is not a zip file that can be read"))?;
    let file = |wanted: &dyn Fn(&str) -> bool| {
        let mut found = files.iter().filter(|(name, _)| wanted(name));
        match (found.next(), found.next()) {
            (Some((name, bytes)), None) => Some((name.as_str(), bytes.as_slice())),
            _ => None,
        }
    };
    let (_, entry) = file(&|name| name == "entry.json").ok_or(Refused::NotSigned("it has no entry.json"))?;
    let (_, manifest) = file(&|name| name == "META-INF/MANIFEST.MF").ok_or(Refused::NotSigned("it has no manifest"))?;
    let in_meta = |name: &str, end: &str| {
        name.strip_prefix("META-INF/")
            .is_some_and(|rest| !rest.contains('/') && rest.to_ascii_uppercase().ends_with(end))
    };
    // One signer, as F-Droid's client asks.
    let (sf_name, sf) =
        file(&|name| in_meta(name, ".SF")).ok_or(Refused::NotSigned("it does not have exactly one signature file"))?;
    let (block_name, block) = file(&|name| in_meta(name, ".RSA") || in_meta(name, ".EC") || in_meta(name, ".DSA"))
        .ok_or(Refused::NotSigned("it does not have exactly one signature block"))?;
    let stem = |name: &str| name.rsplit_once('.').map(|(stem, _)| stem.to_ascii_uppercase()).unwrap_or_default();
    if stem(sf_name) != stem(block_name) {
        return Err(Refused::NotSigned("its signature file and signature block do not belong together"));
    }
    if !block_name.to_ascii_uppercase().ends_with(".RSA") {
        return Err(Refused::CannotCheck("it is signed with a key that is not RSA"));
    }

    // 1. The signature block: who signed, and that they signed this `.SF`.
    let block = SignedData::read(block).ok_or(Refused::BadSignature("its signature block cannot be read"))?;
    let hash = block.hash.ok_or(Refused::CannotCheck("its signature uses a digest other than SHA-256, 384 or 512"))?;
    if !block.rsa {
        return Err(Refused::CannotCheck("its signature is not an RSA one"));
    }
    if block.key_bits < 2048 {
        return Err(Refused::CannotCheck("its key is shorter than 2048 bits"));
    }
    let signed: std::borrow::Cow<[u8]> = match block.attributes {
        // With signed attributes, the signature is over them, and they name the
        // digest of the `.SF`. They are signed as a SET, though they travel under
        // another tag (RFC 2315, 9.3).
        Some(attributes) => {
            if block.message_digest != Some(hash.of(sf).as_slice()) {
                return Err(Refused::BadSignature("its signature is for another signature file"));
            }
            let mut as_set = attributes.to_vec();
            as_set[0] = 0x31;
            as_set.into()
        }
        None => sf.into(),
    };
    check_rsa(block.key, hash, &signed, block.signature)?;

    // 2. The `.SF` vouches for the manifest: whole, or the one section that matters.
    let sf_sections = sections(sf);
    let main = sf_sections.first().ok_or(Refused::BadSignature("its signature file is empty"))?;
    let whole = Hash::ALL.iter().rev().find_map(|hash| {
        let said = main.get(&format!("{}-Digest-Manifest", hash.name()))?;
        Some(said == base64(&hash.of(manifest)))
    });
    let manifest_sections = sections(manifest);
    let named =
        |all: &[Section], name: &str| all.iter().skip(1).position(|s| s.get("Name") == Some(name)).map(|at| at + 1);
    let at = named(&manifest_sections, "entry.json")
        .ok_or(Refused::BadSignature("its manifest does not name entry.json"))?;
    let in_manifest = &manifest_sections[at];
    if whole != Some(true) {
        // Java falls back to the digest of the entry's own section of the manifest.
        let section = named(&sf_sections, "entry.json").map(|at| &sf_sections[at]);
        let by_section = section.and_then(|section| {
            Hash::ALL.iter().rev().find_map(|hash| {
                let said = section.get(&format!("{}-Digest", hash.name()))?;
                Some(said == base64(&hash.of(in_manifest.raw)))
            })
        });
        if by_section != Some(true) {
            return Err(Refused::BadSignature("its signature file does not match its manifest"));
        }
    }

    // 3. The manifest vouches for `entry.json`.
    if in_manifest.attributes.iter().any(|(key, _)| key.starts_with("MD5-Digest") || key.starts_with("SHA1-Digest")) {
        return Err(Refused::CannotCheck("it uses MD5 or SHA-1, which are not safe to rely on"));
    }
    let matches = Hash::ALL.iter().rev().find_map(|hash| {
        let said = in_manifest.get(&format!("{}-Digest", hash.name()))?;
        Some(said == base64(&hash.of(entry)))
    });
    match matches {
        Some(true) => {}
        Some(false) => return Err(Refused::BadSignature("entry.json is not the one that was signed")),
        None => return Err(Refused::CannotCheck("its manifest has no SHA-256, 384 or 512 digest")),
    }

    // 4. And the signer is who was expected.
    let found = crate::http::hex(&Sha256::digest(block.certificate));
    if let Some(expected) = expected {
        let expected = fingerprint(expected).unwrap_or_else(|| expected.to_ascii_lowercase());
        if expected != found {
            return Err(Refused::WrongSigner { expected, found });
        }
    }
    Ok(Signed { entry: entry.to_vec(), fingerprint: found })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    /// Weakest first.
    const ALL: [Hash; 3] = [Hash::Sha256, Hash::Sha384, Hash::Sha512];

    fn name(self) -> &'static str {
        match self {
            Hash::Sha256 => "SHA-256", // (not shown)
            Hash::Sha384 => "SHA-384", // (not shown)
            Hash::Sha512 => "SHA-512", // (not shown)
        }
    }

    fn of(self, bytes: &[u8]) -> Vec<u8> {
        match self {
            Hash::Sha256 => Sha256::digest(bytes).to_vec(),
            Hash::Sha384 => Sha384::digest(bytes).to_vec(),
            Hash::Sha512 => Sha512::digest(bytes).to_vec(),
        }
    }
}

/// The signature itself. Only where the network is built in: the same library that
/// checks a server's certificate checks this, and a build without it reads no
/// repository anyway.
#[cfg(feature = "net")]
fn check_rsa(key: &[u8], hash: Hash, message: &[u8], signature: &[u8]) -> Result<(), Refused> {
    use aws_lc_rs::signature::{
        UnparsedPublicKey, RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_2048_8192_SHA384, RSA_PKCS1_2048_8192_SHA512,
    };
    let how = match hash {
        Hash::Sha256 => &RSA_PKCS1_2048_8192_SHA256,
        Hash::Sha384 => &RSA_PKCS1_2048_8192_SHA384,
        Hash::Sha512 => &RSA_PKCS1_2048_8192_SHA512,
    };
    UnparsedPublicKey::new(how, key)
        .verify(message, signature)
        .map_err(|_| Refused::BadSignature("its signature is not its signer's"))
}

#[cfg(not(feature = "net"))]
fn check_rsa(_: &[u8], _: Hash, _: &[u8], _: &[u8]) -> Result<(), Refused> {
    Err(Refused::CannotCheck("this build of Crumpet Fetch has no signature checking in it"))
}

/// The files of a small zip, by name. `None` for anything that is not one, is too
/// big, or names a file twice. (What is read here is then checked against the
/// signature byte for byte, so a zip made to be read two ways gains nothing.)
fn unzip(zip: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(zip.get(at..at + 2)?.try_into().ok()?) as usize);
    let u32_at = |at: usize| Some(u32::from_le_bytes(zip.get(at..at + 4)?.try_into().ok()?) as usize);
    if zip.len() as u64 > JAR_AT_MOST || zip.len() < 22 {
        return None;
    }
    // The end record is at the very end, before a comment of at most 64 KB.
    let end =
        (zip.len().saturating_sub(22 + 65_535)..=zip.len() - 22).rev().find(|at| u32_at(*at) == Some(0x0605_4b50))?;
    let (count, mut at) = (u16_at(end + 10)?, u32_at(end + 16)?);
    if count > 32 {
        return None;
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for _ in 0..count {
        if u32_at(at)? != 0x0201_4b50 {
            return None;
        }
        let (method, packed, size) = (u16_at(at + 10)?, u32_at(at + 20)?, u32_at(at + 24)?);
        let (name_len, extra_len, comment_len, local) =
            (u16_at(at + 28)?, u16_at(at + 30)?, u16_at(at + 32)?, u32_at(at + 42)?);
        let name = std::str::from_utf8(zip.get(at + 46..at + 46 + name_len)?).ok()?.to_string();
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue;
        }
        if size as u64 > FILE_AT_MOST || files.iter().any(|(seen, _)| *seen == name) {
            return None;
        }
        if u32_at(local)? != 0x0403_4b50 {
            return None;
        }
        let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let data = zip.get(start..start.checked_add(packed)?)?;
        let bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(data).take(FILE_AT_MOST + 1).read_to_end(&mut out).ok()?;
                out
            }
            _ => return None,
        };
        if bytes.len() != size {
            return None;
        }
        files.push((name, bytes));
    }
    Some(files)
}

/// One block of a manifest or a signature file: its lines as written, and as names
/// and values.
struct Section<'a> {
    /// With the blank line that ends it: what its digest is taken over.
    raw: &'a [u8],
    attributes: Vec<(String, String)>,
}

impl Section<'_> {
    fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

/// A manifest's blocks: the main one first, then one for each file. Lines end in
/// `\r\n`, `\n` or `\r`; a line that starts with a space carries on the one before.
fn sections(text: &[u8]) -> Vec<Section<'_>> {
    let mut found = Vec::new();
    let (mut start, mut at) = (0, 0);
    let mut attributes: Vec<(String, String)> = Vec::new();
    while at < text.len() {
        let line_end = text[at..].iter().position(|b| matches!(b, b'\r' | b'\n')).map_or(text.len(), |n| at + n);
        let next = match text.get(line_end..line_end + 2) {
            Some(b"\r\n") => line_end + 2,
            _ => (line_end + 1).min(text.len()),
        };
        let line = String::from_utf8_lossy(&text[at..line_end]);
        if line.is_empty() {
            if !attributes.is_empty() {
                found.push(Section { raw: &text[start..next], attributes: std::mem::take(&mut attributes) });
            }
            start = next;
        } else if let Some(more) = line.strip_prefix(' ') {
            if let Some((_, value)) = attributes.last_mut() {
                value.push_str(more);
            }
        } else if let Some((key, value)) = line.split_once(": ") {
            attributes.push((key.to_string(), value.to_string()));
        }
        at = next;
    }
    if !attributes.is_empty() {
        found.push(Section { raw: &text[start..], attributes });
    }
    found
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> shift) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One piece of DER: its tag, what is inside it, and the whole of it.
#[derive(Clone, Copy)]
struct Der<'a> {
    tag: u8,
    body: &'a [u8],
    whole: &'a [u8],
}

impl<'a> Der<'a> {
    /// The first piece of `input`, and what follows it.
    fn first(input: &'a [u8]) -> Option<(Der<'a>, &'a [u8])> {
        let (tag, first) = (*input.first()?, *input.get(1)?);
        let (len, head) = match first {
            0..=0x7f => (first as usize, 2),
            0x81..=0x84 => {
                let n = (first & 0x7f) as usize;
                let len = input.get(2..2 + n)?.iter().fold(0usize, |len, b| len << 8 | *b as usize);
                (len, 2 + n)
            }
            // A length left open, or one too long to be meant.
            _ => return None,
        };
        let end = head.checked_add(len)?;
        Some((Der { tag, body: input.get(head..end)?, whole: &input[..end] }, &input[end..]))
    }

    /// The pieces inside this one.
    fn inside(&self) -> Option<Vec<Der<'a>>> {
        let mut rest = self.body;
        let mut found = Vec::new();
        while !rest.is_empty() {
            let (piece, after) = Der::first(rest)?;
            found.push(piece);
            rest = after;
        }
        Some(found)
    }
}

const SET: u8 = 0x31;
const OID_SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];
const OID_MESSAGE_DIGEST: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x04];
/// `rsaEncryption`, and `sha256/384/512WithRSAEncryption`, which some signers name
/// in its place.
const OID_RSA: [&[u8]; 4] = [
    &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01],
    &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b],
    &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0c],
    &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0d],
];
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
const OID_SHA384: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02];
const OID_SHA512: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03];

/// What a signature block says, as far as checking it needs.
struct SignedData<'a> {
    /// The one certificate in it, whole.
    certificate: &'a [u8],
    /// Its public key, as RSA keys are written (`RSAPublicKey`).
    key: &'a [u8],
    key_bits: usize,
    hash: Option<Hash>,
    rsa: bool,
    /// The signed attributes, whole, where there are any.
    attributes: Option<&'a [u8]>,
    /// The digest those attributes name.
    message_digest: Option<&'a [u8]>,
    signature: &'a [u8],
}

impl<'a> SignedData<'a> {
    fn read(block: &'a [u8]) -> Option<SignedData<'a>> {
        // ContentInfo { signedData, [0] { SignedData } }
        let (top, _) = Der::first(block)?;
        let top = top.inside()?;
        if top.len() != 2 || top[0].body != OID_SIGNED_DATA || top[1].tag != 0xa0 {
            return None;
        }
        let (signed, _) = Der::first(top[1].body)?;
        let parts = signed.inside()?;
        // SignedData { version, digestAlgorithms, contentInfo, [0] certificates,
        // [1] crls, signerInfos }
        let certificates = parts.iter().find(|part| part.tag == 0xa0)?.inside()?;
        let signers = parts.iter().rev().find(|part| part.tag == SET)?.inside()?;
        let ([certificate], [signer]) = (certificates.as_slice(), signers.as_slice()) else { return None };

        // Certificate { tbs { [0] version, serial, algorithm, issuer, validity,
        // subject, subjectPublicKeyInfo { algorithm, key }, … }, … }
        let tbs = certificate.inside()?.first()?.inside()?;
        let tbs = if tbs.first()?.tag == 0xa0 { &tbs[1..] } else { &tbs[..] };
        let (serial, issuer, key_info) = (tbs.first()?, tbs.get(2)?, tbs.get(5)?.inside()?);
        let key_is_rsa = key_info.first()?.inside()?.first()?.body == OID_RSA[0];
        // A BIT STRING: its first byte says how many bits of the last are unused.
        let key = key_info.get(1).filter(|key| key.tag == 0x03 && key.body.first() == Some(&0))?.body.get(1..)?;
        let key_bits = match Der::first(key).and_then(|(numbers, _)| numbers.inside()) {
            Some(numbers) if key_is_rsa => {
                let modulus = numbers.first()?.body;
                modulus.iter().skip_while(|b| **b == 0).count() * 8
            }
            _ => 0,
        };

        // SignerInfo { version, issuerAndSerialNumber, digestAlgorithm,
        // [0] authenticatedAttributes, digestEncryptionAlgorithm, encryptedDigest, … }
        let info = signer.inside()?;
        let whose = info.get(1)?.inside()?;
        if whose.first()?.whole != issuer.whole || whose.get(1)?.whole != serial.whole {
            return None;
        }
        let digest = info.get(2)?.inside()?.first()?.body;
        let hash = match digest {
            OID_SHA256 => Some(Hash::Sha256),
            OID_SHA384 => Some(Hash::Sha384),
            OID_SHA512 => Some(Hash::Sha512),
            _ => None,
        };
        let attributes = info.get(3).filter(|part| part.tag == 0xa0);
        let after = if attributes.is_some() { 4 } else { 3 };
        let how = info.get(after)?.inside()?.first()?.body;
        let signature = info.get(after + 1).filter(|part| part.tag == 0x04)?.body;
        // Attribute { type, SET { value } }
        let message_digest = attributes.and_then(|attributes| {
            attributes.inside()?.into_iter().find_map(|attribute| {
                let parts = attribute.inside()?;
                (parts.first()?.body == OID_MESSAGE_DIGEST).then_some(())?;
                Some(parts.get(1)?.inside()?.first().filter(|value| value.tag == 0x04)?.body)
            })
        });
        Some(SignedData {
            certificate: certificate.whole,
            key,
            key_bits,
            hash,
            rsa: key_is_rsa && OID_RSA.contains(&how),
            attributes: attributes.map(|attributes| attributes.whole),
            message_digest,
            signature,
        })
    }
}
