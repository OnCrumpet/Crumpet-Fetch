//! Decode so many seconds of an address, and say what came of it: to try a station or an
//! episode with no speakers.
//!
//!     cargo run -p crumpet-fetch-listen --example ear -- 20 <address> [live] [plain] [at=600] [wav=out.wav]

use crumpet_fetch_listen::{From, Reading, RATE};
use std::sync::Arc;
use std::time::Instant;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let want: f32 = args[0].parse().unwrap();
    let plain = args.iter().any(|a| a == "plain");
    let to: Option<f64> = args.iter().find_map(|a| a.strip_prefix("at=")).map(|a| a.parse().unwrap());
    let http: Arc<dyn crumpet_fetch::http::Http> = Arc::new(crumpet_fetch::http::NetHttp::new(None));
    let begun = Instant::now();
    let from = match args[1].contains("://") {
        true => From::address(http, args[1].clone(), plain),
        false => From::file(&args[1]),
    };
    let mut reading = match Reading::open(&from, args.iter().any(|a| a == "live")) {
        Ok(r) => r,
        Err(e) => {
            println!("NOT OPENED {e:?} {}", args[1]);
            return;
        }
    };
    let opened = begun.elapsed().as_secs_f32();
    if let Some(at) = to {
        if let Err(e) = reading.seek(at) {
            println!("NO SEEK {e:?} {}", args[1]);
            return;
        }
    }
    let mut out = Vec::new();
    let mut first = None;
    let mut end = "";
    while (out.len() as f32) < want * 2.0 * RATE as f32 {
        match reading.next(&mut out) {
            Ok(Some(at)) => {
                first.get_or_insert(at);
            }
            Ok(None) => {
                end = "ended";
                break;
            }
            Err(e) => {
                println!("BROKE {e:?} {}", args[1]);
                break;
            }
        }
    }
    let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len().max(1) as f32).sqrt();
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    // jumps larger than half the range between neighbours: clicks
    let clicks = out.windows(3).filter(|w| (w[2] - w[0]).abs() > 1.0).count();
    println!("ok {:.1}s heard, opened in {opened:.1}s, took {:.1}s, long {:?}, first at {:?}, rms {rms:.3} peak {peak:.2} jumps {clicks} {end} \"{}\" {}",
        out.len() as f32 / 2.0 / RATE as f32, begun.elapsed().as_secs_f32(), reading.seconds, first, reading.playing.lock().unwrap(), args[1]);
    if let Some(path) = args.iter().find_map(|a| a.strip_prefix("wav=")) {
        let mut w = Vec::new();
        let n = out.len() as u32 * 2;
        w.extend(b"RIFF");
        w.extend((36 + n).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(RATE.to_le_bytes());
        w.extend((RATE * 4).to_le_bytes());
        w.extend(4u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend(n.to_le_bytes());
        for s in &out {
            w.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(path, w).unwrap();
    }
}
