//! Another computer at home, reached over SSH: the same [`Machine`] as this one, so that
//! everything done to an app there is what is done here.
//!
//! The person gives its address, their name there and their password once. With those this
//! device puts a key of its own there (`authorized_keys`), and comes back with the key from
//! then on. The password is not written down anywhere: it stays in memory while the store
//! runs, for what that computer's administrator has to allow (installing Podman, its
//! firewall). The computer's own key is remembered from that first time, and another
//! computer that answers at its address later is turned away.
//!
//! The client is a library (`russh`) and not the system's `ssh`: a TV and a phone have none.

use super::Machine;
use crate::os::Output;
use aws_lc_rs::aead::{Aad, Nonce, RandomizedNonceKey, AES_256_GCM, NONCE_LEN};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told, NAME};
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::ChannelMsg;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// How long a computer has to answer, and how often it is asked whether it is still there.
const ANSWER: Duration = Duration::from_secs(10);
const STILL_THERE: Duration = Duration::from_secs(15);

/// A computer the person added. (Nothing in it is secret.)
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Known {
    /// Its name, as it calls itself.
    pub name: String,
    /// Where it is: `192.168.1.20`, `cellar.local`, with a port where that is not SSH's own.
    pub address: String,
    /// The person's name there.
    pub user: String,
    /// Its own key, as it showed it the first time: SSH's, or the sum of the certificate of a
    /// TrueNAS.
    pub key: String,
    /// The key a TrueNAS made for this device, sealed with this device's own
    /// ([`Key::seal`]). Only a TrueNAS has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sealed: String,
}

/// This device's key, made from 32 bytes that are kept as a secret. Beside it, what it seals
/// with.
pub struct Key(PrivateKey, [u8; 32]);

impl Key {
    /// A new one, and what to keep of it.
    pub fn make() -> Result<(Key, String)> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| Error::Unsupported(e.to_string()))?;
        Ok((Key::of(&seed), crumpet_fetch::http::hex(&seed)))
    }

    /// The one that was kept.
    pub fn from_kept(kept: &str) -> Option<Key> {
        let digits = kept.trim();
        if digits.len() != 64 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let mut seed = [0u8; 32];
        for (at, byte) in seed.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digits[at * 2..at * 2 + 2], 16).ok()?;
        }
        Some(Key::of(&seed))
    }

    fn of(seed: &[u8; 32]) -> Key {
        let own = PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(seed));
        let seal = Sha256::new().chain_update(b"crumpet-market seal").chain_update(seed).finalize(); // (not shown)
        Key(own, seal.into())
    }

    /// Something another computer gave this device, so that it can be kept among what is not
    /// secret: only who has this key can open it.
    pub fn seal(&self, what: &str) -> Result<String> {
        let broken = |_| Error::Unsupported("it could not be sealed".into()); // (not shown)
        let mut sealed = what.as_bytes().to_vec();
        let with = RandomizedNonceKey::new(&AES_256_GCM, &self.1).map_err(broken)?;
        let once = with.seal_in_place_append_tag(Aad::empty(), &mut sealed).map_err(broken)?;
        Ok(crumpet_fetch::http::hex(&[once.as_ref().as_slice(), &sealed].concat()))
    }

    /// What was sealed, where it was with this key.
    pub fn unseal(&self, sealed: &str) -> Option<String> {
        let digits = sealed.as_bytes().chunks(2).map(|two| std::str::from_utf8(two).ok());
        let mut bytes: Vec<u8> = digits.map(|two| u8::from_str_radix(two?, 16).ok()).collect::<Option<_>>()?;
        let mut rest = bytes.split_off(NONCE_LEN.min(bytes.len()));
        let once = Nonce::try_assume_unique_for_key(&bytes).ok()?;
        let with = RandomizedNonceKey::new(&AES_256_GCM, &self.1).ok()?;
        let plain = with.open_in_place(once, Aad::empty(), &mut rest).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }

    /// The line for `authorized_keys`: it may run commands and reach what listens on that
    /// computer itself, and nothing beyond it.
    fn line(&self) -> Result<String> {
        let key = self.0.public_key().to_openssh().map_err(|e| Error::Unsupported(e.to_string()))?;
        let key = key.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        Ok(format!("restrict,port-forwarding,permitopen=\"127.0.0.1:*\" {key} crumpet-market"))
        // (not shown)
    }
}

/// Everything here waits on one thread of its own.
fn wait<T>(what: impl Future<Output = T>) -> T {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| {
        let mut runtime = tokio::runtime::Builder::new_multi_thread();
        runtime.worker_threads(1).enable_all().build().expect("a thread to wait on")
    });
    runtime.block_on(what)
}

/// What the other end shows of itself: noted, and held to what it showed before.
struct Seen {
    before: Option<PublicKey>,
    now: Arc<Mutex<Option<PublicKey>>>,
}

impl client::Handler for Seen {
    type Error = russh::Error;

    async fn check_server_key(&mut self, shown: &PublicKeyOrCertificate) -> std::result::Result<bool, russh::Error> {
        let shown = match shown {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(one) => PublicKey::from(one.public_key().clone()),
        };
        let same = self.before.as_ref().is_none_or(|before| before.key_data() == shown.key_data());
        *hold(&self.now) = Some(shown);
        Ok(same)
    }
}

fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn no_answer(why: String) -> Error {
    Told::new("That computer doesn't answer.")
        .detail(format!("Is it on, and on the same network as this device? {why}"))
        .action(Action::TryAgain)
        .into()
}

fn broke_off(e: russh::Error) -> Error {
    Error::Network(format!("The connection to the other computer broke off: {e}"))
}

/// `cellar.local:2222` as the host and the port.
fn place(address: &str) -> (String, u16) {
    let address = address.trim();
    let whole = |address: &str| (address.trim_matches(['[', ']']).to_string(), 22);
    match address.rsplit_once(':') {
        // (More than one of them: an address of the newer kind, whose port is behind its bracket.)
        Some((host, _)) if host.contains(':') && !host.ends_with(']') => whole(address),
        Some((host, port)) => match port.parse() {
            Ok(port) => (host.trim_matches(['[', ']']).to_string(), port),
            Err(_) => whole(address),
        },
        None => whole(address),
    }
}

/// Reach the computer at `address`, which has to be the one with the key `before`.
async fn reach(address: &str, before: Option<PublicKey>) -> Result<(Handle<Seen>, PublicKey)> {
    let mut config = client::Config::default();
    config.keepalive_interval = Some(STILL_THERE);
    config.keepalive_max = 3;
    config.nodelay = true;
    let now = Arc::new(Mutex::new(None));
    let known = before.is_some();
    let seen = Seen { before, now: now.clone() };
    let reached = tokio::time::timeout(ANSWER, client::connect(Arc::new(config), place(address), seen)).await;
    let handle = match reached {
        Err(_) => return Err(no_answer(String::new())),
        Ok(Err(russh::Error::UnknownKey)) if known => return Err(Told::new(
            "Another computer answers at that address.",
        )
        .detail(
            "Its key is not the one from when you added it. If it was set up anew, remove it here and add it again.",
        )
        .into()),
        Ok(Err(russh::Error::IO(e))) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            return Err(Told::new("That computer doesn't take connections yet.")
                .detail("It is on, but SSH, which this goes through, is switched off there.")
                .action(Action::TryAgain)
                .into())
        }
        Ok(Err(e)) => return Err(no_answer(e.to_string())),
        Ok(Ok(handle)) => handle,
    };
    let shown = hold(&now).take().ok_or_else(|| Error::Parse("no key was shown".into()))?; // (not shown)
    Ok((handle, shown))
}

fn turned_away() -> Error {
    Told::new("That name or password isn't right.")
        .detail("They are the ones you sign in to that computer with.")
        .into()
}

/// Sign in with the password: as such, or as the answer to the question for it, which is all
/// some systems take.
async fn with_password(handle: &mut Handle<Seen>, user: &str, password: &str) -> Result<()> {
    if handle.authenticate_password(user, password).await.map_err(broke_off)?.success() {
        return Ok(());
    }
    let mut said = handle.authenticate_keyboard_interactive_start(user, None).await.map_err(broke_off)?;
    for _ in 0..4 {
        said = match said {
            KeyboardInteractiveAuthResponse::Success => return Ok(()),
            KeyboardInteractiveAuthResponse::Failure { .. } => break,
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let answers = prompts.iter().map(|_| password.to_string()).collect();
                handle.authenticate_keyboard_interactive_respond(answers).await.map_err(broke_off)?
            }
        };
    }
    Err(turned_away())
}

async fn with_key(handle: &mut Handle<Seen>, user: &str, key: &Key) -> Result<()> {
    let key = PrivateKeyWithHashAlg::new(Arc::new(key.0.clone()), None);
    let said: AuthResult = handle.authenticate_publickey(user, key).await.map_err(broke_off)?;
    match said.success() {
        true => Ok(()),
        false => Err(Told::new("That computer doesn't let this device in any more.")
            .detail("Remove it here and add it again, with your password there.")
            .into()),
    }
}

/// Put a key at the end of the list of those that are let in, once.
const LET_IN: &str = r#"set -e
umask 077
mkdir -p "$HOME/.ssh"
list="$HOME/.ssh/authorized_keys"
touch "$list"
if ! grep -qF "$2" "$list"; then
  if [ -s "$list" ] && [ -n "$(tail -c 1 "$list")" ]; then echo >> "$list"; fi
  printf '%s\n' "$1" >> "$list"
  sync "$list"
fi"#; // (not shown)

/// Take it off the list again. The others on it are how the person gets into that computer:
/// the new list takes the old one's place only once it is whole. (`grep` says 1 where nothing
/// is left, and more than that where it could not write.)
const LET_OUT: &str = r#"set -e
list="$HOME/.ssh/authorized_keys"
[ -f "$list" ] || exit 0
list=$(readlink -f "$list")
umask 077
grep -vF "$1" "$list" > "$list.new" || [ $? = 1 ] || { rm -f "$list.new"; exit 1; }
sync "$list.new"
mv -f "$list.new" "$list""#; // (not shown)

/// The part of a line in `authorized_keys` that is the key itself.
fn bare(line: &str) -> &str {
    line.split_whitespace().find(|word| word.starts_with("AAAA")).unwrap_or(line)
}

/// The way to a computer: the connection, made again where it broke off.
struct Way {
    address: String,
    user: String,
    /// The key it showed when it was added.
    shown: String,
    key: Key,
    session: Mutex<Option<Arc<Handle<Seen>>>>,
}

impl Way {
    fn session(&self) -> Result<Arc<Handle<Seen>>> {
        let mut session = hold(&self.session);
        if let Some(there) = session.as_ref().filter(|there| !there.is_closed()) {
            return Ok(there.clone());
        }
        let before = PublicKey::from_openssh(&self.shown).map_err(|e| Error::Parse(e.to_string()))?;
        let handle = wait(async {
            let (mut handle, _) = reach(&self.address, Some(before)).await?;
            with_key(&mut handle, &self.user, &self.key).await?;
            Ok::<_, Error>(handle)
        })?;
        let handle = Arc::new(handle);
        *session = Some(handle.clone());
        Ok(handle)
    }
}

/// One of the person's other computers.
pub struct Remote {
    known: Known,
    way: Arc<Way>,
    /// Their password there, while the store runs.
    password: Mutex<Option<String>>,
    /// The ports of that computer that can be opened from here, and where.
    ways: Mutex<BTreeMap<u16, u16>>,
}

impl Remote {
    /// One that was added before. Nothing is asked of it yet.
    pub fn new(known: Known, key: Key) -> Remote {
        let (address, user, shown) = (known.address.clone(), known.user.clone(), known.key.clone());
        let way = Arc::new(Way { address, user, shown, key, session: Mutex::default() });
        Remote { known, way, password: Mutex::default(), ways: Mutex::default() }
    }

    /// Add the computer at `address`: sign in once, and have this device's key let in there.
    pub fn add(address: &str, user: &str, password: &str, key: Key) -> Result<Remote> {
        let (address, user) = (address.trim(), user.trim());
        if address.is_empty() || user.is_empty() || password.is_empty() {
            return Err(Error::Unsupported("Fill in its address, your name there and your password there.".into()));
        }
        let (handle, shown) = wait(async {
            let (mut handle, shown) = reach(address, None).await?;
            with_password(&mut handle, user, password).await?;
            Ok::<_, Error>((handle, shown))
        })?;
        let shown = shown.to_openssh().map_err(|e| Error::Parse(e.to_string()))?;
        let known =
            Known { name: String::new(), address: address.into(), user: user.into(), key: shown, ..Known::default() };
        let mut remote = Remote::new(known, key);
        *hold(&remote.way.session) = Some(Arc::new(handle));
        let machine: &dyn Machine = &remote;
        let system =
            machine.script("uname -s; uname -n; command -v midclt >/dev/null && cat /etc/version || true", &[])?; // (not shown)
        let mut lines = system.lines();
        if lines.next() != Some("Linux") {
            return Err(Told::new("That computer can't run home server apps.")
                .detail("They run on Linux. On it, any computer will do, also an old one.")
                .into());
        }
        let name = lines.next().unwrap_or(address).split('.').next().unwrap_or(address).to_string();
        // (A TrueNAS that is new enough was found by its own interface before this.)
        if let Some(version) = lines.next() {
            return Err(super::truenas::not_found(version));
        }
        let line = remote.way.key.line()?;
        machine.script(LET_IN, &[&line, bare(&line)])?;
        remote.known.name = name;
        // The key has to work before the password is let go.
        *hold(&remote.way.session) = None;
        remote.way.session()?;
        remote.remember(password);
        Ok(remote)
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    /// Run what `line` says there. The first thing said on its error output is its number,
    /// by which it can be stopped.
    fn line(&self, line: &str, input: &str, going: &dyn Fn() -> bool) -> Result<Output> {
        let session = self.way.session()?;
        let mut number = String::new();
        let ended = wait(async {
            let channel = session.channel_open_session().await.map_err(broke_off)?;
            channel.exec(true, line).await.map_err(broke_off)?;
            let (mut out, mut wrong, mut code) = (Vec::new(), Vec::new(), None);
            let (mut hear, say) = channel.split();
            let give = async {
                // (One that ends without reading it all is no fault.)
                let _ = say.data(input.as_bytes()).await;
                let _ = say.eof().await;
                std::future::pending::<()>().await
            };
            tokio::pin!(give);
            let mut no = 0;
            loop {
                let heard = tokio::select! {
                    heard = hear.wait() => heard,
                    () = &mut give => None,
                    () = tokio::time::sleep(Duration::from_millis(200)) => {
                        if going() { continue }
                        // (It says its number first of all. Called off before that is here, it
                        // is waited for a moment: without it the program would run on.)
                        no += 1;
                        let Some(its) = number_of(&wrong) else {
                            if no < 15 { continue }
                            return Err(Error::Cancelled);
                        };
                        number = its.to_string();
                        return Err(Error::Cancelled);
                    }
                };
                match heard {
                    Some(ChannelMsg::Data { data }) => out.extend_from_slice(&data),
                    Some(ChannelMsg::ExtendedData { data, .. }) => wrong.extend_from_slice(&data),
                    Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
                    // (Stopped by a signal, as here a program that is killed is.)
                    Some(ChannelMsg::ExitSignal { .. }) => code = Some(255),
                    Some(ChannelMsg::Failure) => break,
                    Some(_) => {}
                    None => break,
                }
            }
            let Some(code) = code else {
                return Err(Error::Network("The connection to the other computer broke off.".into()));
            };
            let own = number_of(&wrong).map_or(0, |number| NUMBER.len() + number.len() + 1);
            Ok(Output {
                code: i32::try_from(code).unwrap_or(-1),
                stdout: String::from_utf8_lossy(&out).into_owned(),
                stderr: String::from_utf8_lossy(&wrong[own..]).into_owned(),
            })
        });
        if !number.is_empty() {
            // (Over there it knows nothing of nobody waiting for it any more.)
            let _ = self.run(&["sh", "-c", "kill -TERM -- \"-$1\" || kill -TERM \"$1\"", "sh", &number], "", &|| true);
            // (not shown)
        }
        ended
    }
}

const NUMBER: &str = "crumpet-number "; // (not shown)

fn number_of(wrong: &[u8]) -> Option<&str> {
    let line = wrong.strip_prefix(NUMBER.as_bytes())?;
    let end = line.iter().position(|byte| *byte == b'\n')?;
    std::str::from_utf8(&line[..end]).ok().filter(|number| number.bytes().all(|digit| digit.is_ascii_digit()))
}

/// `words` as one line that every login shell reads the same way: what they say is packed in
/// letters and digits, and unpacked by the `sh` over there. (`fish` and `csh` do not agree with it
/// on what a quote is.)
fn packed(words: &[&str], before: &str) -> String {
    let quoted: Vec<String> = words.iter().map(|word| format!("'{}'", word.replace('\'', r"'\''"))).collect();
    let script = format!(
        "echo \"{NUMBER}$$\" >&2\nexport LC_ALL=C\n[ -n \"$XDG_RUNTIME_DIR\" ] || export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"\n{before}exec {}", // (not shown)
        quoted.join(" ")
    );
    format!("exec sh -c 'eval \"$(printf %s {} | base64 -d)\"'", base64(script.as_bytes()))
    // (not shown)
}

pub(super) fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"; // (not shown)
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let bits = three.iter().enumerate().fold(0u32, |bits, (at, byte)| bits | u32::from(*byte) << (16 - 8 * at));
        for at in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * at) & 63) as usize];
            text.push(if at <= three.len() { char::from(letter) } else { '=' });
        }
    }
    text
}

impl Machine for Remote {
    fn run(&self, words: &[&str], input: &str, going: &dyn Fn() -> bool) -> Result<Output> {
        self.line(&packed(words, ""), input, going)
    }

    /// As root where the person is root there, and else through `sudo` with their password.
    fn as_administrator(&self, words: &[&str]) -> Result<Output> {
        let machine: &dyn Machine = self;
        if machine.ask(&["id", "-u"])?.stdout.trim() == "0" {
            return machine.ask(words);
        }
        let not_one = || {
            Told::new(format!("{NAME} couldn't be set up: that takes an administrator of the other computer."))
                .plain("That takes an administrator of the other computer.")
        };
        let password = hold(&self.password).clone();
        let mut all = vec!["sudo", "-S", "-p", "", "--"]; // (not shown)
        all.extend(words);
        // (Asked nothing where they may do it without one.)
        match machine.ask(&["sudo", "-n", "true"])?.code {
            0 => return machine.ask(&all),
            // (There is no `sudo`: only its root may, who has a password of their own.)
            127 => return Err(not_one().detail("Your account there isn't one.").into()),
            _ => {}
        }
        let Some(password) = password else {
            return Err(Told::new(format!("Your password on {} is needed for this.", self.known.name))
                .plain("Your password on that computer is needed for this.")
                .action(Action::Password)
                .into());
        };
        let said = self.run(&all, &format!("{password}\n"), &|| true)?;
        if said.code == 1 && said.stderr.contains("sudo:") {
            *hold(&self.password) = None;
            return Err(not_one()
                .detail("Your account there isn't one, or the password wasn't taken.")
                .action(Action::Password)
                .into());
        }
        Ok(said)
    }

    /// A door on this device alone that leads to the port over there, open while the store
    /// runs. What goes through it is sealed on its way.
    fn web(&self, port: u16) -> Result<String> {
        self.way.session()?;
        let mut ways = hold(&self.ways);
        if let Some(here) = ways.get(&port) {
            return Ok(format!("http://127.0.0.1:{here}")); // (not shown)
        }
        let door = wait(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
        let here = door.local_addr()?.port();
        let way = self.way.clone();
        wait(async {
            tokio::spawn(async move {
                while let Ok((mut from, _)) = door.accept().await {
                    let way = way.clone();
                    tokio::spawn(async move {
                        // (The connection there is now: the one from before may have broken off.)
                        let Ok(Ok(session)) = tokio::task::spawn_blocking(move || way.session()).await else { return };
                        let way = session.channel_open_direct_tcpip("127.0.0.1", port.into(), "127.0.0.1", 0).await;
                        if let Ok(way) = way {
                            let _ = tokio::io::copy_bidirectional(&mut from, &mut way.into_stream()).await;
                        }
                    });
                }
            });
        });
        ways.insert(port, here);
        Ok(format!("http://127.0.0.1:{here}")) // (not shown)
    }

    fn address(&self) -> Option<String> {
        let (host, _) = place(&self.known.address);
        Some(if host.contains(':') { format!("[{host}]") } else { host })
    }

    fn remember(&self, password: &str) {
        *hold(&self.password) = Some(password.to_string());
    }

    /// Leave no key there.
    fn let_go(&self) -> Result<()> {
        let line = self.way.key.line()?;
        (self as &dyn Machine).script(LET_OUT, &[bare(&line)]).map(drop)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_program::a_program;
    use russh::server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
    use russh::{Channel, ChannelId};
    use std::os::fd::AsFd;
    use std::path::PathBuf;

    #[test]
    fn what_is_sealed_is_opened_with_the_same_key_alone() {
        let (key, kept) = Key::make().unwrap();
        let sealed = key.seal("7-secret").unwrap();
        assert!(!sealed.contains(&crumpet_fetch::http::hex(b"secret")), "{sealed}");
        assert_ne!(sealed, key.seal("7-secret").unwrap());
        assert_eq!(Key::from_kept(&kept).unwrap().unseal(&sealed).as_deref(), Some("7-secret"));
        assert_eq!(Key::make().unwrap().0.unseal(&sealed), None);
        let changed = sealed.replacen(&sealed[..2], if sealed.starts_with("00") { "01" } else { "00" }, 1);
        for broken in [changed.as_str(), "", "ab", "not hex at all", &sealed[2..]] {
            assert_eq!(key.unseal(broken), None, "{broken}");
        }
    }

    /// A computer with an SSH of its own, on this one: it lets in who has the password, or a
    /// key on its list, and runs what it is told in its own home folder. It says that it is a
    /// Linux, whatever the tests run on: everything on this side of the connection is tried on a
    /// Mac too, and what is done on the other side to get in and out works there as well.
    struct Cellar {
        home: PathBuf,
        address: String,
        door: tokio::task::JoinHandle<()>,
        inside: Arc<Mutex<Vec<std::net::TcpStream>>>,
    }

    impl Cellar {
        /// Every connection breaks off, and it can be reached again.
        fn breaks_off(&self) {
            hold(&self.inside).drain(..).for_each(|one| drop(one.shutdown(std::net::Shutdown::Both)));
        }
    }

    /// Until it is so, with a limit.
    fn until(what: &str, so: impl Fn() -> bool) {
        for _ in 0..500 {
            if so() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("never: {what}");
    }

    #[derive(Clone)]
    struct Guard {
        home: PathBuf,
        only_asks: bool,
        given: Arc<Mutex<BTreeMap<ChannelId, Given>>>,
    }

    /// Where what comes in for a program goes; nothing more, at its end.
    type Given = tokio::sync::mpsc::UnboundedSender<Option<Vec<u8>>>;

    impl server::Handler for Guard {
        type Error = russh::Error;

        async fn auth_password(&mut self, user: &str, password: &str) -> std::result::Result<Auth, russh::Error> {
            let well = !self.only_asks && user == "ada" && password == "correct horse";
            Ok(if well { Auth::Accept } else { Auth::reject() })
        }

        async fn auth_keyboard_interactive<'a>(
            &'a mut self,
            _: &str,
            _: &str,
            answer: Option<server::Response<'a>>,
        ) -> std::result::Result<Auth, russh::Error> {
            Ok(match answer.and_then(|mut said| said.next()) {
                _ if !self.only_asks => Auth::reject(),
                Some(said) if said.as_ref() == b"correct horse" => Auth::Accept,
                Some(_) => Auth::reject(),
                None => Auth::Partial {
                    name: "".into(),
                    instructions: "".into(),
                    prompts: vec![("Password: ".into(), false)].into(),
                },
            })
        }

        async fn auth_publickey(
            &mut self,
            _: &str,
            key: VerifiedPublicKey<'_>,
        ) -> std::result::Result<Auth, russh::Error> {
            let list = std::fs::read_to_string(self.home.join(".ssh/authorized_keys")).unwrap_or_default();
            let key = key.public_key.to_openssh().unwrap();
            let on_it = list.contains(bare(&key));
            Ok(if on_it { Auth::Accept } else { Auth::reject() })
        }

        async fn channel_open_session(
            &mut self,
            _: Channel<Msg>,
            reply: ChannelOpenHandle,
            _: &mut Session,
        ) -> std::result::Result<(), russh::Error> {
            reply.accept().await;
            Ok(())
        }

        async fn channel_open_direct_tcpip(
            &mut self,
            channel: Channel<Msg>,
            host: &str,
            port: u32,
            _: &str,
            _: u32,
            reply: ChannelOpenHandle,
            _: &mut Session,
        ) -> std::result::Result<(), russh::Error> {
            let mut to = tokio::net::TcpStream::connect((host, u16::try_from(port).unwrap())).await.unwrap();
            reply.accept().await;
            tokio::spawn(async move { tokio::io::copy_bidirectional(&mut channel.into_stream(), &mut to).await });
            Ok(())
        }

        async fn data(
            &mut self,
            channel: ChannelId,
            data: &[u8],
            _: &mut Session,
        ) -> std::result::Result<(), russh::Error> {
            if let Some(given) = hold(&self.given).get(&channel) {
                let _ = given.send(Some(data.to_vec()));
            }
            Ok(())
        }

        async fn channel_eof(&mut self, channel: ChannelId, _: &mut Session) -> std::result::Result<(), russh::Error> {
            if let Some(given) = hold(&self.given).remove(&channel) {
                let _ = given.send(None);
            }
            Ok(())
        }

        async fn exec_request(
            &mut self,
            channel: ChannelId,
            line: &[u8],
            session: &mut Session,
        ) -> std::result::Result<(), russh::Error> {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut child = tokio::process::Command::new("sh")
                .arg("-c")
                .arg(String::from_utf8(line.to_vec()).unwrap())
                .env("HOME", &self.home)
                .env("PATH", format!("{}:{}", self.home.join("bin").display(), std::env::var("PATH").unwrap()))
                .process_group(0)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()?;
            let (send, mut read) = tokio::sync::mpsc::unbounded_channel();
            hold(&self.given).insert(channel, send);
            session.channel_success(channel)?;
            let handle = session.handle();
            let mut input = child.stdin.take().unwrap();
            tokio::spawn(async move {
                while let Some(Some(data)) = read.recv().await {
                    let _ = input.write_all(&data).await;
                }
            });
            let (mut out, mut wrong) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
            tokio::spawn(async move {
                // (Handed on as it comes, as a real one does.)
                let (mut some, mut other) = (vec![0; 8192], vec![0; 8192]);
                let (mut more, mut still) = (true, true);
                while more || still {
                    tokio::select! {
                        read = out.read(&mut some), if more => {
                            let read = read.unwrap_or(0);
                            more = read > 0;
                            let _ = handle.data(channel, some[..read].to_vec()).await;
                        }
                        read = wrong.read(&mut other), if still => {
                            let read = read.unwrap_or(0);
                            still = read > 0;
                            let _ = handle.extended_data(channel, 1, other[..read].to_vec()).await;
                        }
                    }
                }
                let code = u32::try_from(child.wait().await.unwrap().code().unwrap_or(255)).unwrap();
                let _ = handle.exit_status_request(channel, code).await;
                let _ = handle.eof(channel).await;
                let _ = handle.close(channel).await;
            });
            Ok(())
        }
    }

    const LINUX: &str = "#!/bin/sh\n[ \"$1\" = -n ] && echo cellar.home || echo Linux\n";

    fn cellar(name: &str, at: &str, seed: u8, only_asks: bool) -> Cellar {
        let home = std::env::temp_dir().join(format!("crumpet-cellar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        a_program(&home.join("bin/uname"), LINUX);
        let mut config = server::Config::default();
        config.keys = vec![Key::of(&[seed; 32]).0];
        config.auth_rejection_time = Duration::ZERO;
        let config = Arc::new(config);
        let door = wait(tokio::net::TcpListener::bind(at)).unwrap();
        let address = door.local_addr().unwrap().to_string();
        let guard = Guard { home: home.clone(), only_asks, given: Arc::default() };
        let inside: Arc<Mutex<Vec<std::net::TcpStream>>> = Arc::default();
        let came = inside.clone();
        #[allow(clippy::async_yields_async)] // (To be ended later, and not waited for.)
        let door = wait(async move {
            tokio::spawn(async move {
                while let Ok((from, _)) = door.accept().await {
                    let guard = Guard { given: Arc::default(), ..guard.clone() };
                    let config = config.clone();
                    hold(&came).push(from.as_fd().try_clone_to_owned().unwrap().into());
                    tokio::spawn(async move {
                        if let Ok(session) = server::run_stream(config, from, guard).await {
                            let _ = session.await;
                        }
                    });
                }
            })
        });
        Cellar { home, address, door, inside }
    }

    impl Drop for Cellar {
        fn drop(&mut self) {
            self.door.abort();
            self.breaks_off();
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    fn key() -> Key {
        Key::of(&[7; 32])
    }

    #[test]
    fn a_computer_is_added_with_the_password_and_come_back_to_with_the_key() {
        for only_asks in [false, true] {
            let there = cellar(if only_asks { "asks" } else { "takes" }, "127.0.0.1:0", 1, only_asks);
            std::fs::create_dir_all(there.home.join(".ssh")).unwrap();
            // (With somebody else's line on the list, that does not end in a new line.)
            std::fs::write(there.home.join(".ssh/authorized_keys"), "ssh-ed25519 AAAAother her laptop").unwrap();
            let wrong = Remote::add(&there.address, "ada", "a guess", key()).err().unwrap();
            assert!(wrong.to_string().contains("isn't right"), "{wrong}");
            let added = Remote::add(&there.address, "ada", "correct horse", key()).unwrap();
            assert_eq!(added.known().name, "cellar");
            assert!(added.known().key.starts_with("ssh-ed25519 "));
            let list = || std::fs::read_to_string(there.home.join(".ssh/authorized_keys")).unwrap();
            assert_eq!(list().lines().count(), 2, "{}", list());
            assert!(list().lines().nth(1).unwrap().starts_with("restrict,port-forwarding,"));
            assert!(!format!("{:?}", added.known()).contains("horse"));
            // Again, from what was kept alone.
            let back = Remote::new(added.known().clone(), key());
            assert_eq!(back.ask(&["echo", "hello"]).unwrap().stdout, "hello\n");
            // Added twice, it is on the list once; and it is taken off again, and nobody else.
            Remote::add(&there.address, "ada", "correct horse", key()).unwrap();
            assert_eq!(list().lines().count(), 2);
            back.let_go().unwrap();
            assert_eq!(list().trim(), "ssh-ed25519 AAAAother her laptop");
            let out = Remote::new(added.known().clone(), key()).ask(&["true"]).err().unwrap();
            assert!(out.to_string().contains("doesn't let this device in"), "{out}");
        }
    }

    /// Server apps run on Linux: anything else is told so, and keeps no key of this device's.
    #[test]
    fn a_computer_that_is_no_linux_is_not_added() {
        let there = cellar("mac", "127.0.0.1:0", 1, false);
        a_program(&there.home.join("bin/uname"), &LINUX.replace("Linux", "Darwin"));
        let why = Remote::add(&there.address, "ada", "correct horse", key()).err().unwrap();
        assert!(why.to_string().contains("can't run home server apps"), "{why}");
        assert!(!there.home.join(".ssh").exists());
    }

    impl Remote {
        fn ask(&self, words: &[&str]) -> Result<Output> {
            (self as &dyn Machine).ask(words)
        }
    }

    #[test]
    fn another_computer_at_its_address_is_turned_away() {
        let there = cellar("first", "127.0.0.1:0", 1, false);
        let known = Remote::add(&there.address, "ada", "correct horse", key()).unwrap().known().clone();
        let address = there.address.clone();
        // The other one lets anybody in who has the key: it must not get as far as being told.
        let list = std::fs::read(there.home.join(".ssh/authorized_keys")).unwrap();
        drop(there);
        until("it is off", || std::net::TcpStream::connect(&address).is_err());
        let other = cellar("other", "127.0.0.1:0", 2, false);
        std::fs::create_dir_all(other.home.join(".ssh")).unwrap();
        std::fs::write(other.home.join(".ssh/authorized_keys"), list).unwrap();
        let moved = Known { address: other.address.clone(), ..known.clone() };
        let why = Remote::new(moved, key()).ask(&["true"]).err().unwrap();
        assert!(why.to_string().contains("Another computer answers"), "{why}");
        // And one that is not there at all says that.
        let why = Remote::new(Known { address, ..known }, key()).ask(&["true"]).err().unwrap();
        assert!(why.to_string().contains("doesn't take connections"), "{why}");
    }

    /// Words get there as they are, what is read and printed too, and how it ended.
    #[test]
    fn a_program_over_there_is_run_as_one_here() {
        let there = cellar("runs", "127.0.0.1:0", 1, false);
        let far = Remote::add(&there.address, "ada", "correct horse", key()).unwrap();
        let odd = "it's \"$HOME\" `id` \\ ! \n\t* ü 日本";
        assert_eq!(far.ask(&["printf", "%s", odd]).unwrap().stdout, odd);
        let machine: &dyn Machine = &far;
        let long = "0123456789abcdef".repeat(20_000);
        assert_eq!(machine.script_reading("cat", &[], &long).unwrap().len(), long.len());
        // One that does not read what it is given is no fault.
        assert_eq!(machine.script_reading("echo done", &[], &long).unwrap(), "done\n");
        let bad = far.ask(&["sh", "-c", "echo out; echo wrong >&2; exit 3"]).unwrap();
        assert_eq!((bad.code, bad.stdout.as_str(), bad.stderr.as_str()), (3, "out\n", "wrong\n"));
        assert_eq!(far.ask(&["no-such-program"]).unwrap().code, 127);
        // Called off: stopped over there too.
        let file = there.home.join("still");
        let script = format!("n=0; while :; do n=$((n+1)); echo $n > '{}'; sleep 0.05; done", file.display());
        // (Not before it has begun, or there would be nothing to see it stop by.)
        let started = std::time::Instant::now();
        let going = || started.elapsed() < Duration::from_millis(if file.exists() { 600 } else { 10_000 });
        assert!(matches!(far.run(&["sh", "-c", &script], "", &going), Err(Error::Cancelled)));
        // (It writes twenty times a second: the same for this long, and it is over.)
        until("it stops", || {
            let last = std::fs::read(&file).unwrap();
            std::thread::sleep(Duration::from_millis(400));
            std::fs::read(&file).unwrap() == last
        });
    }

    #[test]
    fn a_port_only_it_can_open_is_opened_through_it() {
        use std::io::{Read, Write};
        let there = cellar("ports", "127.0.0.1:0", 1, false);
        let far = Remote::add(&there.address, "ada", "correct horse", key()).unwrap();
        let app = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = app.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for from in app.incoming() {
                from.unwrap().write_all(b"the app").unwrap();
            }
        });
        let at = far.web(port).unwrap();
        assert_eq!(far.web(port).unwrap(), at);
        assert_ne!(at, format!("http://127.0.0.1:{port}"));
        let open = || {
            let mut said = String::new();
            let mut way = std::net::TcpStream::connect(at.strip_prefix("http://").unwrap()).unwrap();
            let _ = way.read_to_string(&mut said);
            said
        };
        assert_eq!((open().as_str(), open().as_str()), ("the app", "the app"));
        // The computer was restarted, or the network was away for a moment: the same address
        // goes on being good.
        there.breaks_off();
        until("it is reached again", || open() == "the app");
    }

    #[test]
    fn an_address_may_have_a_port() {
        for (address, host, port) in [
            ("192.168.1.20", "192.168.1.20", 22),
            (" cellar.local:2222 ", "cellar.local", 2222),
            ("fd00::5", "fd00::5", 22),
            ("[fd00::5]:2222", "fd00::5", 2222),
            ("[fd00::5]", "fd00::5", 22),
        ] {
            assert_eq!(place(address), (host.to_string(), port), "{address}");
        }
    }

    #[test]
    fn a_key_is_the_same_from_what_was_kept_of_it() {
        let (key, kept) = Key::make().unwrap();
        assert_eq!(Key::from_kept(&kept).unwrap().line().unwrap(), key.line().unwrap());
        assert!(Key::from_kept("not a key").is_none());
        assert_eq!(base64(b"any carnal pleas"), "YW55IGNhcm5hbCBwbGVhcw==");
        assert_eq!(base64(b"any carnal pleasu"), "YW55IGNhcm5hbCBwbGVhc3U=");
        assert_eq!(base64(b"any carnal pleasur"), "YW55IGNhcm5hbCBwbGVhc3Vy");
    }
}
