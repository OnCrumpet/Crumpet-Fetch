//! A sign-in to Amazon Games that an earlier version of Crumpet kept (up to 0.13), as it is
//! in the keyring: read only to end it.
//!
//! To Amazon this device is one of the account's own then ("Amazon Games" on a list of
//! devices in the account). Signing out takes it off that list, and Nile, the program that
//! signed in, is what can do that: see `crumpet-fetch-install`'s `nile`.
//!
//! [Nile 1.2.0's own source was read for this, and that version run here with a made-up
//! account, on 2026-12-24: it takes over what [`for_nile`] writes.]

use serde_json::{json, Value};

/// The names the parts of a kept sign-in go by.
const PARTS: [&str; 4] = ["key", "serial", "user", "name"]; // (not shown)

/// A kept sign-in as Nile takes it over, in a file called `user.json`. The key of an hour is
/// left empty and long past, so that Nile asks for one.
pub fn for_nile(kept: &str) -> Option<String> {
    let said: Value = serde_json::from_str(kept).ok()?;
    let part = |name: &str| said.get(name).and_then(Value::as_str);
    let [key, serial, user, name] = PARTS.map(part);
    Some(
        json!({
            "tokens": { "bearer": { "access_token": "", "refresh_token": key?, "expires_in": "1" } },
            "extensions": {
                "device_info": { "device_serial_number": serial? },
                "customer_info": { "given_name": name?, "user_id": user? },
            },
            "NILE": { "token_obtain_time": 1 },
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_written_as_nile_reads_it() {
        let kept = r#"{"key":"Atnr|made-up","name":"","serial":"0A1B","user":"amzn1.account.MADEUP"}"#;
        let said: Value = serde_json::from_str(&for_nile(kept).unwrap()).unwrap();
        assert_eq!(said["tokens"]["bearer"]["refresh_token"], "Atnr|made-up");
        assert_eq!(said["extensions"]["device_info"]["device_serial_number"], "0A1B");
        // Without a key, or no sign-in at all.
        for not in [r#"{"name":"Ada","serial":"0A1B","user":"u"}"#, "", "[]"] {
            assert_eq!(for_nile(not), None, "{not}");
        }
    }
}
