use super::*;

#[test]
fn an_address_is_https_or_on_the_persons_own_network() {
    assert_eq!(address(" https://copies.example.com/ ").as_deref(), Some("https://copies.example.com"));
    assert_eq!(address("copies.example.com").as_deref(), Some("https://copies.example.com"));
    assert_eq!(address("nas:8787").as_deref(), Some("http://nas:8787"));
    assert_eq!(address("http://192.168.1.4:8787").as_deref(), Some("http://192.168.1.4:8787"));
    for not in [
        "",
        "http://copies.example.com",
        "ftp://nas",
        "https://",
        "https://a b.example.com",
        "https://x.example.com/?a=",
        "https://me@x.example.com",
    ] {
        assert_eq!(address(not), None, "{not}");
    }
    // Nobody is asked until there is somebody to ask.
    assert_eq!(chosen(""), (!ADDRESS.is_empty()).then(|| ADDRESS.to_string()));
    assert_eq!(chosen("ftp://nas"), None);
    assert_eq!(chosen("nas:8787").as_deref(), Some("http://nas:8787"));
}
