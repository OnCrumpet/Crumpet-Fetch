//! Is a list signed by who should have signed it? The makers of operating systems put an
//! OpenPGP signature (what GnuPG makes) beside the list of their images' checksums. This
//! reads just enough of that format to check such a signature against a key known here
//! beforehand: a detached one (version 4) over a file, made with an RSA key and SHA-256
//! or SHA-512. Anything else is not read, and then said to be no answer, never a yes.
//!
//! Crumpet OS signs another way ([`check_vouched`]): with an Ed25519 key that may be
//! replaced, which comes along in the signature, with the word of a main key for it. Only
//! that main key is known here. Where it gave its word for a while only, that while is kept to.
//!
//! Nothing here fetches a key or trusts one it was handed: the keys are in the program
//! (see `official`), each with the fingerprint its maker publishes.
//! [Of a key known here, its expiry and its being withdrawn are not looked at: one that is
//! replaced is replaced here too, by an update. That a main key took its word for another
//! back is not seen either. A signature says nothing about how old a list is.]

/// A key, as its maker publishes it.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    /// 40 hexadecimal digits, in capitals.
    pub fingerprint: &'static str,
    /// The public key itself: the body of its OpenPGP packet, in Base64.
    pub body: &'static str,
}

/// What a signature says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// Signed by this key, just as it is.
    Signed,
    /// It names this key, and is not its signature over this.
    Wrong,
    /// Nothing that could be read names this key.
    Nothing,
}

/// One signature, as far as it is read.
struct Signature<'a> {
    /// Over the text with its lines ended as Windows ends them.
    text: bool,
    sha512: bool,
    /// What of the signature itself is signed along with the file.
    head: &'a [u8],
    fingerprint: Option<&'a [u8]>,
    number: &'a [u8],
}

/// Is `armored` (the text of a `.sign`, `.gpg` or `.asc` file) a signature of `key` over `file`?
pub fn check(key: &Key, file: &[u8], armored: &str) -> Said {
    let Some(bytes) = unarmored(armored) else { return Said::Nothing };
    let mut said = Said::Nothing;
    let mut rest = bytes.as_slice();
    // (A list may be signed with an older key as well as a newer one.)
    while let Some((kind, body, after)) = packet(rest) {
        rest = after;
        let Some(signature) = (kind == 2).then(|| signature(body)).flatten() else { continue };
        if !signature.fingerprint.is_some_and(|by| hex(by) == key.fingerprint) {
            continue;
        }
        if holds(key, file, &signature) {
            return Said::Signed;
        }
        said = Said::Wrong;
    }
    said
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// The bytes between the BEGIN and END lines, without the headers before them and the
/// check digits after.
fn unarmored(text: &str) -> Option<Vec<u8>> {
    let mut lines = text.lines().map(str::trim);
    lines.find(|line| *line == "-----BEGIN PGP SIGNATURE-----")?; // (not shown)
    let mut body = String::new();
    let mut headers = true;
    for line in lines {
        if line.starts_with("-----END") {
            return crate::b64::decode(&body);
        }
        if headers {
            headers = !line.is_empty();
        } else if !line.starts_with('=') {
            body.push_str(line);
        }
    }
    None
}

/// The first packet: its kind, what is in it, and what comes after it.
fn packet(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    if tag & 0x80 == 0 {
        return None;
    }
    let (kind, (length, rest)) = match tag & 0x40 {
        0 => {
            let wide = match tag & 3 {
                0 => 1,
                1 => 2,
                2 => 4,
                _ => return None,
            };
            let (length, rest) = rest.split_at_checked(wide)?;
            ((tag >> 2) & 15, (length.iter().fold(0usize, |n, b| n << 8 | usize::from(*b)), rest))
        }
        _ => (tag & 63, length_of(rest)?),
    };
    let (body, after) = rest.split_at_checked(length)?;
    Some((kind, body, after))
}

/// A length as the newer packets and the parts of a signature have it, and what follows.
fn length_of(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let first = usize::from(*bytes.first()?);
    match first {
        0..=191 => Some((first, &bytes[1..])),
        192..=223 => Some((((first - 192) << 8) + usize::from(*bytes.get(1)?) + 192, &bytes[2..])),
        255 => {
            let (length, rest) = bytes[1..].split_at_checked(4)?;
            Some((length.iter().fold(0usize, |n, b| n << 8 | usize::from(*b)), rest))
        }
        // (In pieces, which a signature never is.)
        _ => None,
    }
}

/// Two bytes that say how many follow.
fn counted(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = bytes.split_at_checked(2)?;
    rest.split_at_checked(usize::from(length[0]) << 8 | usize::from(length[1]))
}

/// A number: how many bits it has, and its bytes.
fn number(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (bits, rest) = bytes.split_at_checked(2)?;
    rest.split_at_checked((usize::from(bits[0]) << 8 | usize::from(bits[1])).div_ceil(8))
}

fn signature(body: &[u8]) -> Option<Signature<'_>> {
    let Parts { kind: kind @ (0 | 1), way: 1, sha512, head, signed, numbers, .. } = parts(body)? else { return None };
    let (number, _) = number(numbers)?;
    Some(Signature { text: kind == 1, sha512, head, fingerprint: issuer(signed), number })
}

/// What a version 4 signature is made of.
struct Parts<'a> {
    kind: u8,
    /// How it was made: 1 is RSA, 22 is Ed25519.
    way: u8,
    sha512: bool,
    /// What of the signature itself is signed along with the rest.
    head: &'a [u8],
    /// What it says of itself, in the part that is signed and in the one that is not.
    signed: &'a [u8],
    beside: &'a [u8],
    numbers: &'a [u8],
}

fn parts(body: &[u8]) -> Option<Parts<'_>> {
    let [4, kind, way, hash @ (8 | 10), rest @ ..] = body else { return None };
    let (signed, rest) = counted(rest)?;
    let (beside, rest) = counted(rest)?;
    let head = &body[..6 + signed.len()];
    Some(Parts { kind: *kind, way: *way, sha512: *hash == 10, head, signed, beside, numbers: rest.get(2..)? })
}

/// Of what a signature says of itself, the part of this kind. (The top bit of a kind only
/// says that it matters.)
fn said_as(mut all: &[u8], kind: u8) -> Option<&[u8]> {
    while !all.is_empty() {
        let (length, rest) = length_of(all)?;
        let (part, after) = rest.split_at_checked(length)?;
        if let [this, what @ ..] = part {
            if this & 127 == kind {
                return Some(what);
            }
        }
        all = after;
    }
    None
}

/// Whose it says it is, in the part of it that is itself signed.
fn issuer(signed: &[u8]) -> Option<&[u8]> {
    // (33: the fingerprint of a version 4 key.)
    match said_as(signed, 33)? {
        [4, fingerprint @ ..] => Some(fingerprint),
        _ => None,
    }
}

/// Is `signature` (the bytes of a `.gpg` file) one over `file`, by a key that the main key
/// `main` vouches for? The key and that word for it come along in the signature, as
/// GnuPG's `--include-key-block` puts them there.
pub fn check_vouched(main: &Key, file: &[u8], signature: &[u8]) -> Said {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_secs());
    check_vouched_at(now, main, file, signature)
}

/// The same at a given time, in seconds since 1970.
fn check_vouched_at(now: u64, main: &Key, file: &[u8], signature: &[u8]) -> Said {
    let mut said = Said::Nothing;
    let mut rest = signature;
    while let Some((kind, body, after)) = packet(rest) {
        rest = after;
        // (38: a whole key. The first byte is nothing yet.)
        let Some(parts) = (kind == 2).then(|| parts(body)).flatten().filter(|parts| parts.kind == 0) else { continue };
        let Some(along) = said_as(parts.beside, 38).or_else(|| said_as(parts.signed, 38)) else { continue };
        let Some(by) = issuer(parts.signed) else { continue };
        let Some(signer) = vouched_for(now, main, along.get(1..).unwrap_or_default(), by) else { continue };
        if edwards(&signer, &[file], &parts) {
            return Said::Signed;
        }
        said = Said::Wrong;
    }
    said
}

/// The body of the key with the fingerprint `by`, out of the packets `along`, if `main` says
/// there that it may sign for it.
fn vouched_for(now: u64, main: &Key, mut along: &[u8], by: &[u8]) -> Option<Vec<u8>> {
    let known = crate::b64::decode(main.body).filter(|body| fingerprint(body).as_deref() == Some(main.fingerprint))?;
    let mut signer: Option<&[u8]> = None;
    while let Some((kind, body, after)) = packet(along) {
        along = after;
        match kind {
            14 => signer = Some(body).filter(|body| fingerprint(body).is_some_and(|print| print == hex(by))),
            2 => {
                let (Some(signer), Some(parts)) = (signer, parts(body)) else { continue };
                // (24: the word of a main key for one below it. 27: what that one is for, where
                // 2 is signing.)
                let to_sign = said_as(parts.signed, 27).and_then(|uses| uses.first()).is_some_and(|uses| uses & 2 != 0);
                let (one, other) = (as_signed(&known)?, as_signed(signer)?);
                if parts.kind == 24
                    && to_sign
                    && !over(now, signer, parts.signed)
                    && edwards(&known, &[&one, &other], &parts)
                {
                    return Some(signer.to_vec());
                }
            }
            _ => {}
        }
    }
    None
}

/// Has the word given for the key `of` run out? That word may hold for a while (3), and the
/// key as well (9), each in seconds from when it was made, where none or 0 is for good.
fn over(now: u64, of: &[u8], word: &[u8]) -> bool {
    let number = |bytes: &[u8]| bytes.iter().take(4).fold(0u64, |n, byte| n << 8 | u64::from(*byte));
    let ran_out = |made: u64, after: u8| match said_as(word, after).map(number) {
        None | Some(0) => false,
        Some(seconds) => now >= made + seconds,
    };
    ran_out(said_as(word, 2).map_or(0, number), 3) || ran_out(of.get(1..).map_or(0, number), 9)
}

/// A key as it goes into a signature over it, and into its fingerprint.
fn as_signed(body: &[u8]) -> Option<Vec<u8>> {
    let length = u16::try_from(body.len()).ok()?.to_be_bytes();
    Some([&[0x99][..], &length, body].concat())
}

fn fingerprint(body: &[u8]) -> Option<String> {
    use sha1::Digest;
    Some(hex(&sha1::Sha1::digest(as_signed(body)?)))
}

/// Did the Ed25519 key `key` (its packet's body) make this signature over `over`?
#[cfg(feature = "net")]
fn edwards(key: &[u8], over: &[&[u8]], parts: &Parts) -> bool {
    use sha2::Digest;
    // The curve's name, as the format writes it.
    const CURVE: [u8; 10] = [9, 0x2B, 6, 1, 4, 1, 0xDA, 0x47, 0x0F, 1];
    let point = match key {
        [4, _, _, _, _, 22, rest @ ..] => rest.strip_prefix(&CURVE).and_then(number),
        _ => None,
    };
    let Some(([0x40, point @ ..], _)) = point.filter(|_| parts.way == 22) else { return false };
    let Some((first, rest)) = number(parts.numbers) else { return false };
    let Some((second, _)) = number(rest) else { return false };
    // (Each is written without the noughts it begins with.)
    let mut signature = [0u8; 64];
    if first.len() > 32 || second.len() > 32 {
        return false;
    }
    signature[32 - first.len()..32].copy_from_slice(first);
    signature[64 - second.len()..].copy_from_slice(second);
    let length = (parts.head.len() as u32).to_be_bytes();
    let whole = over.iter().copied().chain([parts.head, &[4, 255], &length]);
    // What is signed is the checksum of it all.
    let sum = match parts.sha512 {
        true => whole.fold(sha2::Sha512::new(), |sum, part| sum.chain_update(part)).finalize().to_vec(),
        false => whole.fold(sha2::Sha256::new(), |sum, part| sum.chain_update(part)).finalize().to_vec(),
    };
    aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, point).verify(&sum, &signature).is_ok()
}

#[cfg(not(feature = "net"))]
fn edwards(_: &[u8], _: &[&[u8]], _: &Parts) -> bool {
    false
}

/// An RSA key's two numbers, from the body of its packet. None unless the body is the
/// one the fingerprint is of.
#[cfg(feature = "net")]
fn rsa(body: &[u8], fingerprint: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let [4, _, _, _, _, 1, rest @ ..] = body else { return None };
    let (modulus, rest) = number(rest)?;
    let (exponent, _) = number(rest)?;
    (self::fingerprint(body).as_deref() == Some(fingerprint)).then(|| (modulus.to_vec(), exponent.to_vec()))
}

#[cfg(feature = "net")]
fn holds(key: &Key, file: &[u8], signature: &Signature) -> bool {
    use aws_lc_rs::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_2048_8192_SHA512};
    let Some((n, e)) = crate::b64::decode(key.body).and_then(|body| rsa(&body, key.fingerprint)) else { return false };
    let mut signed = match signature.text {
        true => String::from_utf8_lossy(file).replace("\r\n", "\n").replace('\n', "\r\n").into_bytes(),
        false => file.to_vec(),
    };
    signed.extend_from_slice(signature.head);
    signed.extend_from_slice(&[4, 255]);
    signed.extend_from_slice(&(signature.head.len() as u32).to_be_bytes());
    // (Written without the noughts it begins with, which the check wants.)
    let mut number = vec![0; n.len().saturating_sub(signature.number.len())];
    number.extend_from_slice(signature.number);
    let how = if signature.sha512 { &RSA_PKCS1_2048_8192_SHA512 } else { &RSA_PKCS1_2048_8192_SHA256 };
    RsaPublicKeyComponents { n: &n, e: &e }.verify(how, &signed, &number).is_ok()
}

/// (Without the network no list is read, and there is nothing to check with.)
#[cfg(not(feature = "net"))]
fn holds(_: &Key, _: &[u8], _: &Signature) -> bool {
    false
}

#[cfg(all(test, feature = "net"))]
pub(crate) mod tests;
