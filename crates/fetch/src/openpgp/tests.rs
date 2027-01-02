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

// Crumpet OS's way: a small list that its own `tools/release.sh` signed, with a key made for
// this. `OTHER` is a second such key, main one and signing one.
macro_rules! os {
    ($name:literal) => {
        include_bytes!(concat!("../../tests/fixtures/crumpet-os/", $name))
    };
}
pub(crate) const CRUMPET_OS_TEST_KEY: Key = Key {
    fingerprint: "BEC6C40C38A73DF624C7E1B6A03E83E892094A33",
    body: "BGs4pTsWCSsGAQQB2kcPAQEHQEAo4p2fZ5BX3R6dBdQHz2YZVzgkbluFk4bdiLqCHwDR",
};
const LIST: &[u8] = os!("SHA256SUMS");
const ITS: &[u8] = os!("SHA256SUMS.gpg");
const OWN: &[u8] = os!("test-key.pgp");
const OTHER: &[u8] = os!("other-key.pgp");

#[test]
fn a_key_that_the_main_key_vouches_for_signs() {
    assert_eq!(check_vouched(&CRUMPET_OS_TEST_KEY, LIST, ITS), Said::Signed);
    let changed = [LIST, b"\n"].concat();
    assert_eq!(check_vouched(&CRUMPET_OS_TEST_KEY, &changed, ITS), Said::Wrong);
    // Another main key has said nothing of it.
    assert_eq!(check_vouched(&crate::crumpet_os::KEY, LIST, ITS), Said::Nothing);
    for end in 0..ITS.len() {
        assert_ne!(check_vouched(&CRUMPET_OS_TEST_KEY, LIST, &ITS[..end]), Said::Signed, "{end}");
    }
}

fn pieces(mut key: &[u8]) -> Vec<(u8, &[u8], &[u8])> {
    let mut found = Vec::new();
    while let Some((kind, body, after)) = packet(key) {
        found.push((kind, body, &key[..key.len() - after.len()]));
        key = after;
    }
    found
}

/// Somebody can put the real main key beside a signing key of their own, and that one's
/// signatures: the main key did not make them.
#[test]
fn a_key_that_only_lies_beside_the_main_key_does_not_sign() {
    let (own, other) = (pieces(OWN), pieces(OTHER));
    let signer = |key: &[(u8, &[u8], &[u8])]| {
        let (_, body, _) = key.iter().find(|(kind, ..)| *kind == 14).copied().unwrap();
        (0..20)
            .map(|n| u8::from_str_radix(&fingerprint(body).unwrap()[2 * n..2 * n + 2], 16).unwrap())
            .collect::<Vec<u8>>()
    };
    assert!(vouched_for(0, &CRUMPET_OS_TEST_KEY, OWN, &signer(&own)).is_some());
    assert!(vouched_for(0, &CRUMPET_OS_TEST_KEY, OTHER, &signer(&other)).is_none());
    let main = own[0].2;
    let theirs = other.iter().skip_while(|(kind, ..)| *kind != 14).flat_map(|(_, _, whole)| whole.to_vec());
    let mixed = [main.to_vec(), theirs.collect()].concat();
    assert!(vouched_for(0, &CRUMPET_OS_TEST_KEY, &mixed, &signer(&other)).is_none());
    // Nor is a word for one key taken for another's.
    let word = own.iter().rposition(|(kind, ..)| *kind == 2).unwrap();
    let their_key = other.iter().find(|(kind, ..)| *kind == 14).unwrap().2;
    let swapped = [main, their_key, own[word].2].concat();
    assert!(vouched_for(0, &CRUMPET_OS_TEST_KEY, &swapped, &signer(&other)).is_none());
}

/// A main key can give its word for a year. This one did on 2027-01-01.
#[test]
fn a_word_for_a_while_holds_no_longer() {
    const MAIN: Key = Key {
        fingerprint: "3AFBFA46362328E7BF7CC3305A6BAD195EDF2CDB",
        body: "BGs27IAWCSsGAQQB2kcPAQEHQC1uQpxXtsPnBegjxflIrF7sfu+o3y6sag0TNE+J86Oh",
    };
    const ONE: &[u8] = os!("runs-out.gpg");
    let (given, year) = (1_798_761_600, 365 * 24 * 60 * 60);
    assert_eq!(check_vouched_at(given + year - 1, &MAIN, LIST, ONE), Said::Signed);
    assert_eq!(check_vouched_at(given + year, &MAIN, LIST, ONE), Said::Nothing);
    // (Made at 10, and good for 5 from then on: the word itself, without its key.)
    let word = [5, 2, 0, 0, 0, 10, 5, 3, 0, 0, 0, 5];
    assert!(!over(14, &[4, 0, 0, 0, 0], &word) && over(15, &[4, 0, 0, 0, 0], &word));
}

/// The key that is in the program is the one in Crumpet OS's repository.
#[test]
fn crumpet_os_key_is_held_to_its_fingerprint() {
    let body = crate::b64::decode(crate::crumpet_os::KEY.body).unwrap();
    assert_eq!(fingerprint(&body).as_deref(), Some(crate::crumpet_os::KEY.fingerprint));
}
