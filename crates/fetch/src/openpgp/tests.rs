use super::*;
use crate::official::{DEBIAN_KEY, KALI_KEY, UBUNTU_KEY};

// The makers' own lists and signatures, as they were on 2027-01-01.
macro_rules! copy {
    ($name:literal) => {
        include_str!(concat!("../../tests/fixtures/official/", $name))
    };
}
const ALL: [(&Key, &str, &str); 3] = [
    (&DEBIAN_KEY, copy!("debian-bt-cd-SHA256SUMS"), copy!("debian-bt-cd-SHA256SUMS.sign")),
    (&UBUNTU_KEY, copy!("ubuntu-2604-SHA256SUMS"), copy!("ubuntu-2604-SHA256SUMS.gpg")),
    (&KALI_KEY, copy!("kali-2026.4-SHA256SUMS"), copy!("kali-2026.4-SHA256SUMS.gpg")),
];

#[test]
fn the_makers_own_signatures_hold_and_a_changed_list_does_not() {
    for (key, list, signature) in ALL {
        assert_eq!(check(key, list.as_bytes(), signature), Said::Signed, "{}", key.fingerprint);
        // One digit of one checksum, and a line added at the end.
        let first = if list.starts_with('0') { "1" } else { "0" };
        let changed = format!("{first}{}", &list[1..]);
        assert_eq!(check(key, changed.as_bytes(), signature), Said::Wrong);
        let longer = format!("{list}{}  more.iso\n", "a".repeat(64));
        assert_eq!(check(key, longer.as_bytes(), signature), Said::Wrong);
    }
}

#[test]
fn another_makers_signature_is_no_answer() {
    let (_, list, signature) = ALL[0];
    assert_eq!(check(&UBUNTU_KEY, list.as_bytes(), signature), Said::Nothing);
}

/// A key that is not the one its fingerprint names checks nothing.
#[test]
fn a_key_is_held_to_its_fingerprint() {
    let (_, list, signature) = ALL[0];
    let swapped = Key { fingerprint: DEBIAN_KEY.fingerprint, body: UBUNTU_KEY.body };
    assert_eq!(check(&swapped, list.as_bytes(), signature), Said::Wrong);
    // And a signature of the other's list does not pass as Debian's by its name alone.
    let (_, list, signature) = ALL[1];
    assert_ne!(check(&swapped, list.as_bytes(), signature), Said::Signed);
}

/// Whatever a server sends instead of a signature is read without a fault.
#[test]
fn what_is_broken_is_no_signature() {
    let (key, list, signature) = ALL[0];
    for text in ["", "<html>", "-----BEGIN PGP SIGNATURE-----", "-----BEGIN PGP SIGNATURE-----\n\n!!\n-----END PGP"] {
        assert_eq!(check(key, list.as_bytes(), text), Said::Nothing, "{text}");
    }
    let whole = unarmored(signature).unwrap();
    for end in 0..whole.len() {
        let cut = format!(
            "-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----",
            crate::b64::encode(&whole[..end])
        );
        assert_ne!(check(key, list.as_bytes(), &cut), Said::Signed, "{end}");
    }
    for at in 0..whole.len() {
        let mut other = whole.clone();
        other[at] ^= 255;
        let armored =
            format!("-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----", crate::b64::encode(&other));
        // (What is not signed may change: which key it also names, the two check bytes.)
        let said = check(key, list.as_bytes(), &armored);
        // The signature's own number is its last 512 bytes, for a key of 4096 bits; and
        // what it is made with and when are among the first.
        if at + 500 > whole.len() || (3..20).contains(&at) {
            assert_ne!(said, Said::Signed, "{at}");
        }
    }
}
