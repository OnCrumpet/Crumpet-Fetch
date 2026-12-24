use super::*;
use std::path::PathBuf;

/// One that `flatpak build-bundle` 1.14.6 made of an invented app.
const DRIFT: &[u8] = include_bytes!("../../../../fetch/data/drift.flatpak");

/// A file laid out as a bundle is, with these entries in its header (each a name and
/// a value with its type at the end) and next to nothing after it.
pub(in crate::install) fn made(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut file, mut ends) = (Vec::new(), Vec::new());
    for (name, value) in entries {
        file.resize(aligned(file.len() as u64) as usize, 0);
        let start = file.len();
        file.extend_from_slice(name.as_bytes());
        file.push(0);
        let name_end = file.len() - start;
        file.resize(aligned(file.len() as u64) as usize, 0);
        file.extend_from_slice(value);
        let wide = width_with((file.len() - start) as u64, 1) as usize;
        file.extend_from_slice(&name_end.to_le_bytes()[..wide]);
        ends.push(file.len());
    }
    let wide = width_with(file.len() as u64, ends.len() as u64) as usize;
    ends.iter().for_each(|end| file.extend_from_slice(&end.to_le_bytes()[..wide]));
    let header = file.len();
    file.resize(aligned(header as u64) as usize, 0);
    file.extend_from_slice(&[7; 8]);
    let mut parts = vec![header];
    for size in [0, 32, 40, 0, 32] {
        file.extend(std::iter::repeat_n(9, size));
        parts.push(file.len());
    }
    file.extend_from_slice(b"the last part");
    let wide = width_with(file.len() as u64, 6) as usize;
    parts.iter().rev().for_each(|end| file.extend_from_slice(&end.to_le_bytes()[..wide]));
    file
}

pub(in crate::install) fn line(text: &str) -> Vec<u8> {
    [text.as_bytes(), b"\0\0s"].concat()
}

fn folder(tag: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("bilby-clean-bundle-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn names(bundle: &Bundle) -> Vec<&str> {
    bundle.parts.iter().map(|part| part.name.as_str()).collect()
}

/// The part of a file after its header, and what its table says of it.
fn rest(bytes: &[u8], bundle: &Bundle) -> (Vec<u8>, Vec<u64>) {
    let start = aligned(bundle.header);
    let ends = bundle.ends.iter().map(|end| end - start).collect();
    (bytes[start as usize..bundle.table as usize].to_vec(), ends)
}

#[test]
fn a_real_bundle_is_read_and_its_copy_holds_the_same_app() {
    let folder = folder("real");
    let (file, clean) = (folder.join("a"), folder.join("b"));
    std::fs::write(&file, DRIFT).unwrap();
    let bundle = read(&file).unwrap();
    assert_eq!(bundle.reference, "app/org.driftnotes.Drift/x86_64/stable");
    assert_eq!((bundle.app(), bundle.runtime_repo.as_deref()), (Some("org.driftnotes.Drift"), None));
    write_clean(&bundle, &file, &clean, None).unwrap();
    let copy = read(&clean).unwrap();
    let kept: Vec<&str> = names(&bundle).into_iter().filter(|name| *name != "collection-id").collect();
    assert_eq!(names(&copy), kept);
    let copied = std::fs::read(&clean).unwrap();
    assert_eq!(rest(DRIFT, &bundle), rest(&copied, &copy));
    // Each entry byte for byte.
    for part in &copy.parts {
        let whole = bundle.parts.iter().find(|whole| whole.name == part.name).unwrap();
        let bytes = |file: &[u8], part: &Part| file[part.at as usize..(part.at + part.length) as usize].to_vec();
        assert_eq!(bytes(&copied, part), bytes(DRIFT, whole), "{}", part.name);
    }
    // With Flathub for its runtime: that one more entry, and nothing else.
    write_clean(&bundle, &file, &clean, Some("https://dl.flathub.org/repo/flathub.flatpakrepo")).unwrap();
    let with = read(&clean).unwrap();
    assert_eq!(with.runtime_repo.as_deref(), Some("https://dl.flathub.org/repo/flathub.flatpakrepo"));
    assert_eq!(rest(DRIFT, &bundle), rest(&std::fs::read(&clean).unwrap(), &with));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Wherever in the header something stands, and whatever stands before it, it is read
/// as what it is, and only what the app's files need is in the copy.
#[test]
fn nothing_else_in_a_header_comes_through() {
    let folder = folder("extra");
    let (file, clean) = (folder.join("a"), folder.join("b"));
    let text = b"runtime-repo\0https://dl.flathub.org/repo/flathub.flatpakrepo\0\0ay".to_vec();
    for before in [text, vec![b'x'; 300_000]] {
        let bytes = made(&[
            ("appdata", [before, b"\0ay".to_vec()].concat()),
            ("ref", line("app/org.example.Harbor/x86_64/stable")),
            ("runtime-repo", line("https://files.example/flathub.flatpakrepo")),
            ("origin", line("https://files.example/repo")),
            ("gpg-keys", b"key\0ay".to_vec()),
            ("something-new", line("?")),
            ("deltas/ab/cdef/0", b"files\0(yay)".to_vec()),
        ]);
        std::fs::write(&file, &bytes).unwrap();
        let bundle = read(&file).unwrap();
        assert_eq!(bundle.app(), Some("org.example.Harbor"));
        assert_eq!(bundle.runtime_repo.as_deref(), Some("https://files.example/flathub.flatpakrepo"));
        write_clean(&bundle, &file, &clean, None).unwrap();
        let copy = read(&clean).unwrap();
        assert_eq!(names(&copy), ["appdata", "ref", "deltas/ab/cdef/0"]);
        assert_eq!(rest(&bytes, &bundle), rest(&std::fs::read(&clean).unwrap(), &copy));
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn only_an_app_is_an_app() {
    let is = |reference: &str| Bundle { reference: reference.into(), ..Bundle::default() }.app().map(str::to_string);
    assert_eq!(is("app/org.example.Harbor/x86_64/stable").as_deref(), Some("org.example.Harbor"));
    for not in [
        "runtime/org.example.Platform/x86_64/1",
        "app/org.example.Harbor/x86_64",
        "app/org.example.Harbor/x86_64/stable/more",
        "app/../x86_64/stable",
        "app/-org.example/x86_64/stable",
        "org.example.Harbor",
    ] {
        assert_eq!(is(not), None, "{not}");
    }
}

/// A file cut short, changed or naming a thing twice is refused, never guessed at (and
/// never a crash).
#[test]
fn a_file_that_is_not_laid_out_as_a_bundle_is_refused() {
    let folder = folder("damaged");
    let file = folder.join("a");
    let refused = |bytes: &[u8]| {
        std::fs::write(&file, bytes).unwrap();
        read(&file).is_err()
    };
    assert!(refused(b"") && refused(b"not a bundle at all") && refused(&[0; 4000]) && refused(&[255; 4000]));
    let twice = made(&[
        ("ref", line("app/org.example.Harbor/x86_64/stable")),
        ("ref", line("app/org.example.Other/x86_64/stable")),
    ]);
    assert!(refused(&twice));
    assert!(refused(&made(&[("metadata", line("[Application]"))])), "no name");
    for length in 0..DRIFT.len() {
        let _ = refused(&DRIFT[..length]);
    }
    for at in 0..DRIFT.len() {
        let mut changed = DRIFT.to_vec();
        changed[at] ^= 0xff;
        let _ = refused(&changed);
    }
    let _ = std::fs::remove_dir_all(&folder);
}
