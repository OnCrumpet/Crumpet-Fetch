//! What installing fetches from the real places, asked for real. Run by hand, or every
//! day by the canary (`.github/workflows/canary.yml`) beside finding's own live tests.
//!
//!     cargo test -p crumpet-fetch-install --test live -- --ignored

use crumpet_fetch::http::{Http, NetHttp};
use std::sync::Arc;

fn net() -> Arc<dyn Http> {
    Arc::new(NetHttp::new(std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty())))
}

/// Cisco still publishes the OpenH264 Crumpet Market fetches for trailers, and it is still the
/// file whose checksum Crumpet Market knows.
#[test]
#[ignore]
fn live_cisco_openh264() {
    let folder = std::env::temp_dir().join(format!("bilby-live-openh264-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let kept = crumpet_fetch_install::openh264::fetch(net().as_ref(), &folder)
        .unwrap_or_else(|e| panic!("Cisco's OpenH264: {e}"));
    assert!(std::fs::metadata(&kept).unwrap().len() > 100_000);
    let _ = std::fs::remove_dir_all(&folder);
}
