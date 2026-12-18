use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// Transport-level failure (DNS, TLS, timeout, ...).
    Network(String),
    /// The server answered with a non-success status.
    Status {
        code: u16,
        url: String,
    },
    /// GitHub (or another source) told us to slow down.
    RateLimited {
        source: &'static str,
        hint: String,
    },
    NotFound(String),
    Parse(String),
    Io(std::io::Error),
    /// Downloaded file does not match the digest published by the source.
    DigestMismatch {
        expected: String,
        actual: String,
    },
    Unsupported(String),
    /// The person stopped a download.
    Cancelled,
    /// The address, or one it led to, is plain http on the internet, which Crumpet Market does
    /// not use unless the person has said to for this address (see
    /// `http::allow_plain_http`). `url` is the address that was asked for.
    PlainHttp {
        url: String,
        host: String,
    },
    /// Something to tell the person, written as a line, the rest, and what would put
    /// it right (see `told`). New errors are made this way; the variants above that
    /// carry one ready-made sentence are being moved to it.
    Told(Box<crate::told::Told>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Network(m) => write!(f, "{m}"),
            // Said for what it means to the person, and whose doing it is.
            Error::Status { code, url } => {
                let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
                match code {
                    429 => write!(f, "{host} is busy and asked Crumpet Market to wait. Try again in a few minutes."),
                    500..=599 => write!(f, "{host} has a problem of its own (error {code}). Try again later."),
                    401 | 403 => write!(f, "{host} turned the request away (error {code})."),
                    _ => write!(f, "{host} answered with error {code}."),
                }
            }
            Error::RateLimited { source, hint } => {
                write!(f, "{source}'s request limit for this device is used up for now. {hint}")
            }
            Error::NotFound(what) => write!(f, "{what}"),
            // (What was read and what the system said are for "More info": see `told`.)
            // (Many say in a sentence whose answer could not be read: that is said.
            // A parser's own words, "expected value at line 1 column 1", are not.)
            Error::Parse(m) => match whole_sentence(m) {
                Some(said) => write!(f, "{said}"),
                None => write!(f, "The answer was not what Crumpet Market expected. Try again later."),
            },
            Error::Io(_) => write!(f, "A file could not be read or written."),
            Error::DigestMismatch { .. } => {
                write!(f, "The download didn't match its checksum, so it was deleted.")
            }
            Error::Unsupported(m) => write!(f, "{m}"),
            Error::Cancelled => write!(f, "Stopped."),
            Error::Told(told) => write!(f, "{}", told.plainly()),
            Error::PlainHttp { host, .. } => write!(
                f,
                "{host} sends this over plain http, without encryption, which Crumpet Market does not use for anything on the internet without asking you first."
            ),
        }
    }
}

impl std::error::Error for Error {}

/// A message that is already a sentence for a person: it starts with a capital and
/// has words in it. Given its full stop where it lacks one.
fn whole_sentence(text: &str) -> Option<String> {
    let text = text.trim();
    let reads = text.starts_with(char::is_uppercase) && text.split_whitespace().count() >= 3;
    reads.then(|| if text.ends_with(['.', '!', '?']) { text.to_string() } else { format!("{text}.") })
}

impl Error {
    /// What to tell the person: a line, the rest, and what would put it right.
    /// `about` is what it concerns as the person knows it (the app's name).
    pub fn told(&self, about: &str) -> crate::told::Told {
        use crate::told::{Account, Action, Told};
        let line = self.to_string();
        match self {
            Error::Told(told) => (**told).clone().about(about),
            Error::Network(_) => Told::new(line).action(Action::TryAgain),
            Error::Status { code, url } => {
                let again = matches!(code, 429 | 500..=599);
                Told::new(line)
                    .detail(format!("Error {code} from {url}"))
                    .action(if again { Action::TryAgain } else { Action::None })
            }
            Error::RateLimited { source, .. } => {
                let account = source.eq_ignore_ascii_case("github").then_some(Action::SignIn(Account::GitHub));
                Told::new(line).action(account.unwrap_or(Action::TryAgain))
            }
            Error::Parse(what) => {
                let rest = if whole_sentence(what).is_some() { String::new() } else { what.clone() };
                Told::new(line).detail(rest).action(Action::TryAgain)
            }
            Error::Io(what) => Told::new(line).detail(what.to_string()).action(Action::TryAgain),
            Error::DigestMismatch { expected, actual } => Told::new(line)
                .detail(format!(
                    "Expected checksum {expected}, got {actual}. The file may have been damaged on the way, or it isn't the file its source published."
                ))
                .action(Action::TryAgain),
            Error::PlainHttp { url, .. } => Told::new(line).detail(url.clone()),
            Error::NotFound(_) | Error::Unsupported(_) | Error::Cancelled => Told::new(line),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Parse(e.to_string())
    }
}
