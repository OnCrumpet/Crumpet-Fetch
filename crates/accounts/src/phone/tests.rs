use super::*;
use std::io::{Read, Write};

fn ip(a: u8, b: u8, c: u8, d: u8) -> Ipv4Addr {
    Ipv4Addr::new(a, b, c, d)
}

fn get(address: &str) -> String {
    let rest = address.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// What came. The browser is thanked a moment before what it sent is handed on, so this
/// asks for a while, as Crumpet Market does.
fn taken(waiting: &FromPhone) -> Option<Sent> {
    (0..250).find_map(|_| {
        waiting.take().or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            None
        })
    })
}

#[test]
fn a_typed_code_holds_the_address_and_only_a_home_one() {
    let last = PORTS + 1023;
    let homes = [ip(192, 168, 1, 20), ip(172, 16, 0, 1), ip(172, 31, 255, 254), ip(10, 0, 0, 5), ip(10, 255, 255, 255)];
    for home in homes {
        for port in [PORTS, 49_200, last] {
            let typed = Typed::new(What::Epic, home, port, u64::MAX).unwrap();
            let code = typed.shown();
            assert_eq!(code.len(), 19, "{code}");
            let onward = as_the_page_would(&code, "words").unwrap();
            let place = crumpet_fetch::http::hex(&typed.made_of().1);
            assert!(onward.starts_with(&format!("http://{home}:{port}/{place}?d=")), "{onward}");
        }
    }
    for not in [
        ip(8, 8, 8, 8),
        ip(127, 0, 0, 1),
        ip(169, 254, 1, 2),
        ip(100, 100, 1, 1),
        ip(172, 32, 0, 1),
        ip(192, 169, 0, 1),
    ] {
        assert_eq!(Typed::new(What::Gog, not, PORTS, 1), None, "{not}");
    }
    for port in [PORTS - 1, last + 1, 80] {
        assert_eq!(Typed::new(What::Gog, homes[0], port, 1), None, "{port}");
    }
}

#[test]
fn a_slip_of_the_finger_is_noticed_nearly_always() {
    let code = Typed::new(What::Gog, ip(192, 168, 1, 20), 49_200, 0x123_4567_89ab).unwrap().shown();
    let mut taken = 0;
    for place in (0..code.len()).filter(|at| at % 5 != 4) {
        for letter in LETTERS {
            let mut other = code.clone().into_bytes();
            if other[place] != *letter {
                other[place] = *letter;
                let other: Vec<u8> = other.into_iter().filter(|b| *b != b'-').collect();
                let value =
                    other.iter().fold(0u128, |v, b| v << 5 | LETTERS.iter().position(|l| l == b).unwrap() as u128);
                taken += u32::from(check(value >> 5) == (value & 31) as u8);
            }
        }
    }
    assert!(taken < 40, "of 496, {taken} went through: one in 32 is to be expected");
    for not in ["", "7K3M", "hello", "!!!!-!!!!-!!!!-!!!!", &"0".repeat(17)] {
        assert_eq!(as_the_page_would(not, "words"), None, "{not}");
    }
}

/// What the page's own script works out of a code (`site/signin/seal.js` of Crumpet Market)
/// is what is worked out here: `signin-typed.json` is a copy of its `typed.json`.
#[test]
fn the_page_and_the_tv_work_out_the_same() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signin-typed.json");
    let said: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let typed = Typed::new(What::Amazon, ip(192, 168, 1, 20), 49_200, 0x123_4567_89ab).unwrap();
    let (key, place) = typed.made_of();
    let (serial, verifier) = amazon(&key);
    let made = serde_json::json!({
        "code": typed.shown(),
        "to": format!("192.168.1.20:49200/{}", crumpet_fetch::http::hex(&place)),
        "key": crumpet_fetch::http::hex(&key),
        "serial": serial,
        "verifier": verifier,
    });
    for name in ["code", "to", "key", "serial", "verifier"] {
        assert_eq!(said[name], made[name], "{made}");
    }
    assert_eq!(said["steam"], steams_code("https://s.team/q/1/1234567890123456789").unwrap());
}

#[test]
fn a_store_is_signed_in_to_by_scanning_or_by_typing() {
    let here = IpAddr::from([127, 0, 0, 1]);
    for (what, words, answer) in [
        (What::Gog, "one-time-code_1", "one-time-code_1".to_string()),
        (What::Epic, "0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdef".into()),
        (What::Streaming, " abcdEFGH0123456789abcdEFGH0123456789 ", "abcdEFGH0123456789abcdEFGH0123456789".into()),
        (
            What::Server,
            r#"{"address":" nas:8096 ","name":"ana","password":" kept as it is "}"#,
            r#"{"address":"nas:8096","name":"ana","password":" kept as it is "}"#.into(),
        ),
    ] {
        let waiting = FromPhone::start_on(here, what, "en", "Look at your TV", "Sent.").unwrap();
        assert_eq!(waiting.code(), None, "this is no address of a home network, and the page would refuse it");
        assert_eq!(waiting.take(), None);
        // Made up by somebody who saw the address go by, then no answer of that store's, then the real one.
        let real = crate::sealed::as_the_page_would(waiting.address(), words).unwrap();
        let made_up = format!("{}?d={}", real.split_once('?').unwrap().0, "A".repeat(60));
        let odd = crate::sealed::as_the_page_would(waiting.address(), "no code; at all").unwrap();
        for (sent, came) in [(made_up, Sent::MadeUp), (odd, Sent::MadeUp), (real, Sent::Answer(answer))] {
            assert!(get(&sent).contains("Sent."));
            assert_eq!(taken(&waiting), Some(came));
        }
    }
}

/// What stays good for long is taken only as it was asked for: sealed to this TV's public key,
/// for this kind. And a store's code never that way, for the released TVs know only the key.
#[test]
fn what_was_sealed_another_way_is_passed_over() {
    let here = IpAddr::from([127, 0, 0, 1]);
    let server = r#"{"address":"nas:8096","name":"ana","password":"made up"}"#;
    let (key, code) = ("abcdEFGH0123456789abcdEFGH0123456789", "one-time-code_1");
    for (what, words) in [(What::Streaming, key), (What::Server, server), (What::Gog, code)] {
        let waiting = FromPhone::start_on(here, what, "en", "Look at your TV", "Sent.").unwrap();
        let shown = waiting.address();
        assert_eq!((shown.contains("&p="), shown.contains("&k=")), (what.lasts(), !what.lasts()), "{shown}");
        // The same place, but a key or a public key of somebody who has not seen the code.
        let other = if what.lasts() { Seal::new() } else { Seal::lasting(what.name()) }.unwrap();
        let to = shown.split_once("#to=").unwrap().1.split_once('&').unwrap().0;
        let mut others = vec![other.address(to, what.name(), "en")];
        if what.lasts() {
            // Or sealed for the other kind.
            let kind = if what == What::Server { "&s=streaming" } else { "&s=server" };
            others.push(shown.replace(&format!("&s={}", what.name()), kind));
        }
        for address in others {
            assert!(get(&crate::sealed::as_the_page_would(&address, words).unwrap()).contains("Sent."));
            assert_eq!(taken(&waiting), Some(Sent::MadeUp), "{address}");
        }
        assert!(get(&crate::sealed::as_the_page_would(shown, words).unwrap()).contains("Sent."));
        assert_eq!(taken(&waiting), Some(Sent::Answer(words.into())));
    }
}

/// Where the page would refuse this device's address, no code is offered at all.
#[test]
fn an_address_no_home_network_has_offers_no_codes() {
    for not in [[100, 64, 1, 2], [169, 254, 1, 2], [8, 8, 8, 8]] {
        for what in [What::Gog, What::Epic, What::Amazon] {
            assert!(FromPhone::start_on(IpAddr::from(not), what, "en", "", "").is_err(), "{not:?}");
        }
        assert!(!reached_by_the_page(IpAddr::from(not)));
    }
    for (home, yes) in
        [("192.168.1.2", true), ("172.31.0.1", true), ("10.0.0.1", true), ("fd12::1", true), ("fe80::1", false)]
    {
        assert_eq!(reached_by_the_page(home.parse().unwrap()), yes, "{home}");
    }
}

/// Which sign-in a typed code is for is in its first letter: a new one must not be read as
/// Steam's, whose letters are an address to go to at once.
#[test]
fn every_kind_has_a_number_of_its_own() {
    // The numbers and names are written out: a TV and a page of different ages must agree on them,
    // so none may ever change. (The page is held to the same by `signin-typed.json`.)
    let all = [
        (What::Gog, 0, "gog", false),
        (What::Epic, 1, "epic", false),
        (What::Amazon, 2, "amazon", false),
        (What::Streaming, 4, "streaming", true),
        (What::Server, 5, "server", true),
    ];
    assert_eq!(STEAM, 3);
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signin-typed.json");
    let said: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let mut kinds = vec![serde_json::json!({ "s": "steam", "number": 3, "lasts": false, "code": said["steam"] })];
    for (what, number, name, lasts) in all {
        assert_eq!((what.number(), what.name(), what.lasts()), (number, name, lasts));
        let code = Typed::new(what, ip(192, 168, 1, 20), 49_200, 0x123_4567_89ab).unwrap().shown();
        kinds.push(serde_json::json!({ "s": name, "number": number, "lasts": lasts, "code": code }));
    }
    kinds.sort_by_key(|kind| kind["number"].as_u64());
    assert_eq!(said["kinds"], serde_json::json!(kinds));
    for (what, ..) in all {
        let code = Typed::new(what, ip(10, 0, 0, 5), 49_200, 7).unwrap().shown();
        assert!(as_the_page_would(&code, "words").unwrap().starts_with("http://10.0.0.5:49200/"), "{what:?}");
    }
}

#[test]
fn what_is_said_of_a_server_is_an_address_at_least_and_the_password_is_in_no_log() {
    let said = OwnServer::of(r#"{"address":"nas"}"#).unwrap();
    assert_eq!((said.address.as_str(), said.name.as_str(), said.password.as_str()), ("nas", "", ""));
    for not in ["nas", "{}", r#"{"address":"  "}"#, r#"{"address":"a\nb"}"#] {
        assert_eq!(OwnServer::of(not), None, "{not}");
    }
    assert_eq!(OwnServer::of(&format!(r#"{{"address":"{}"}}"#, "a".repeat(301))), None);
    let whole = OwnServer::of(r#"{"address":"nas","name":"ana","password":"hush"}"#).unwrap();
    assert!(!format!("{whole:?}").contains("hush"));
}

/// Amazon's page has to be opened with what the TV will hand on with the code.
#[test]
fn amazons_answer_comes_with_what_the_page_opened_it_with() {
    let seal = Seal::new().unwrap();
    let line = What::Amazon.answer(&seal, "ABCDEFGHIJ").unwrap();
    let said = crate::amazon_account::signed_in(&line).unwrap();
    assert_eq!((said.code.as_str(), said.serial.len(), said.verifier.len()), ("ABCDEFGHIJ", 32, 64));
    assert_eq!((said.serial, said.verifier), amazon(seal.key().unwrap()));
    assert_eq!(What::Amazon.answer(&seal, "-x --help"), None);
}

/// The typed way, over a real connection, where this machine is on a home network.
#[test]
fn a_typed_code_reaches_the_tv() {
    let Some(IpAddr::V4(here)) = handoff::own_address() else { return };
    if Typed::new(What::Gog, here, PORTS, 1).is_none() {
        return;
    }
    let waiting = FromPhone::start(What::Gog, "en", "Look at your TV", "Sent.").unwrap();
    let onward = as_the_page_would(waiting.code().unwrap(), "one-time-code_1").unwrap();
    assert!(get(&onward).contains("Sent."));
    assert_eq!(taken(&waiting), Some(Sent::Answer("one-time-code_1".into())));
}

/// Steam's letters are its address, worked out again without anybody being asked.
#[test]
fn steams_code_is_its_own_address() {
    for to in
        ["https://s.team/q/1/1234567890123456789", "https://s.team/q/1/0", "https://s.team/q/15/18446744073709551615"]
    {
        let code = steams_code(to).unwrap();
        assert_eq!((code.len(), as_the_page_would(&code, "").as_deref()), (19, Some(to)));
    }
    for not in [
        "https://s.team/q/16/1",
        "https://s.team/q/1/18446744073709551616",
        "https://s.team/q/1/01",
        "https://s.team/q/+1/1",
        "https://s.team/q/1/1/2",
        "https://s.team/q/1/1?x",
        "https://s.team.example.org/q/1/1",
        "http://s.team/q/1/1",
        "https://s.team/p/1/1",
        "",
    ] {
        assert_eq!(steams_code(not), None, "{not}");
    }
}
