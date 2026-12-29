use super::*;
use crate::watch::shelf::Software;
use std::path::Path;

struct Fixed(fn(&str) -> Result<String>);

impl Http for Fixed {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_private(&self, url: &str) -> Result<String> {
        (self.0)(url)
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

fn server() -> Server {
    Server {
        software: Software::Subsonic,
        id: "navidrome-1".into(),
        name: "Navidrome".into(),
        address: "http://nas:4533".into(),
        user: "me".into(),
        who: "me".into(),
        token: proof("me", "sesame", "c19b2d"),
        device: "device".into(),
    }
}

#[test]
fn the_proof_is_the_one_of_the_protocols_own_example() {
    // [From https://www.subsonic.org/pages/api.jsp, "Authentication".]
    assert_eq!(proof("joe", "sesame", "c19b2d"), "u=joe&t=26719a1196d2a940705a59634eb18eab&s=c19b2d");
    assert!(proof("a&u=b", "x", "y").starts_with("u=a%26u%3Db&"));
    assert_eq!(key_proof("a&b"), "apiKey=a%26b");
    let asked = address("http://nas:4533", "ping", "", "");
    assert_eq!(asked, "http://nas:4533/rest/ping.view?v=1.13.0&c=Crumpet&f=json");
}

#[test]
fn a_refusal_that_comes_as_an_answer_is_one() {
    let fine = |_: &str| Ok(r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#.to_string());
    assert!(ask(&Fixed(fine), &server(), "ping", "").is_ok());
    let gone = |_: &str| {
        Ok(r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong username or password"}}}"#
            .to_string())
    };
    // (A key that was taken back on the server's page.)
    let taken = |_: &str| Ok(r#"{"subsonic-response":{"status":"failed","error":{"code":44}}}"#.to_string());
    for gone in [gone, taken] {
        let e = ask(&Fixed(gone), &server(), "ping", "").unwrap_err().to_string();
        assert!(e.starts_with("Navidrome no longer accepts your sign-in."), "{e}");
    }
    // (Signing in again would not help.)
    let barred = |_: &str| Ok(r#"{"subsonic-response":{"status":"failed","error":{"code":50}}}"#.to_string());
    let e = ask(&Fixed(barred), &server(), "ping", "").unwrap_err().to_string();
    assert!(e.starts_with("Navidrome doesn't let your account do this."), "{e}");
    let busy = |_: &str| Ok(r#"{"subsonic-response":{"status":"failed","error":{"code":0}}}"#.to_string());
    let page = |_: &str| Ok("<html>Welcome</html>".to_string());
    for odd in [busy, page] {
        let e = ask(&Fixed(odd), &server(), "ping", "").unwrap_err().to_string();
        assert_eq!(e, "Navidrome did not answer as it should.");
    }
}

#[test]
fn no_error_has_the_sign_in_in_it() {
    let fails: [fn(&str) -> Result<String>; 5] = [
        |url| Err(Error::Network(format!("{url} timed out"))),
        |url| Err(Error::Status { code: 502, url: url.into() }),
        |url| Err(Error::Status { code: 401, url: url.into() }),
        |url| Err(Error::NotFound(format!("nothing at {url}"))),
        |url| Err(Error::PlainHttp { url: url.into(), host: "nas".into() }),
    ];
    for fail in fails {
        let e = ask(&Fixed(fail), &server(), "getArtists", "").unwrap_err();
        let told = format!("{e} {e:?} {:?}", e.told("Music"));
        assert!(!told.contains("26719a11") && !told.contains("c19b2d"), "{told}");
        assert!(told.contains("Navidrome") || told.contains("nas"), "{told}");
    }
    assert!(!format!("{:?}", server()).contains("c19b2d"));
}
