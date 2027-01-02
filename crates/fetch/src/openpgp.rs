//! Is a list signed by who should have signed it? The makers of operating systems put an
//! OpenPGP signature (what GnuPG makes) beside the list of their images' checksums. This
//! reads just enough of that format to check such a signature against a key known here
//! beforehand: a detached one (version 4) over a file, made with an RSA key and SHA-256
//! or SHA-512. Anything else is not read, and then said to be no answer, never a yes.
//!
//! Nothing here fetches a key or trusts one it was handed: the keys are in the program
//! (see `official`), each with the fingerprint its maker publishes.
//! [A key's expiry and its being withdrawn are not looked at: a key that is replaced is
//! replaced here too, by an update. A signature says nothing about how old a list is.]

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
    let [4, kind @ (0 | 1), 1, hash @ (8 | 10), rest @ ..] = body else { return None };
    let (signed, rest) = counted(rest)?;
    let (_, rest) = counted(rest)?;
    let (number, _) = number(rest.get(2..)?)?;
    Some(Signature {
        text: *kind == 1,
        sha512: *hash == 10,
        head: &body[..6 + signed.len()],
        fingerprint: issuer(signed),
        number,
    })
}

/// Whose it says it is, in the part of it that is itself signed.
fn issuer(mut parts: &[u8]) -> Option<&[u8]> {
    while !parts.is_empty() {
        let (length, rest) = length_of(parts)?;
        let (part, after) = rest.split_at_checked(length)?;
        // (33: the fingerprint of a version 4 key. The top bit only says that it matters.)
        if let [kind, 4, fingerprint @ ..] = part {
            if kind & 127 == 33 {
                return Some(fingerprint);
            }
        }
        parts = after;
    }
    None
}

/// An RSA key's two numbers, from the body of its packet. None unless the body is the
/// one the fingerprint is of.
#[cfg(feature = "net")]
fn rsa(body: &[u8], fingerprint: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    use sha1::Digest;
    let mut whole = sha1::Sha1::new();
    whole.update([0x99]);
    whole.update(u16::try_from(body.len()).ok()?.to_be_bytes());
    whole.update(body);
    let [4, _, _, _, _, 1, rest @ ..] = body else { return None };
    let (modulus, rest) = number(rest)?;
    let (exponent, _) = number(rest)?;
    (hex(&whole.finalize()) == fingerprint).then(|| (modulus.to_vec(), exponent.to_vec()))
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
mod tests;
