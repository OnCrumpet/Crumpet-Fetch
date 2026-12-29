//! The computer an app for a home server runs on, as far as setting one up needs it: a
//! place to run a program and hand it something to read. Everything else (writing a file,
//! copying a folder) is done with that computer's own `sh`, so that what is done on this
//! computer and on another one at home is the same, tried once.

use crate::os::Output;
use crumpet_fetch::error::{Error, Result};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

pub trait Machine: Send + Sync {
    /// Run a program there to its end. `input` is what it reads. `going` is asked a few
    /// times a second; once it says no the program is stopped (`Error::Cancelled`).
    fn run(&self, words: &[&str], input: &str, going: &dyn Fn() -> bool) -> Result<Output>;

    /// The same as its administrator, who is asked for the password.
    fn as_administrator(&self, words: &[&str]) -> Result<Output>;

    /// Where a port that only that computer itself can open is reached from here:
    /// `http://127.0.0.1:8096`.
    fn web(&self, port: u16) -> Result<String>;

    /// Its address for the other devices at home, where it is known.
    fn address(&self) -> Option<String>;

    /// The person's password there, for as long as the store runs: for a computer that has no
    /// way of its own to ask them for it.
    fn remember(&self, _password: &str) {}

    /// The person takes the computer off their list: leave nothing of this device there.
    fn let_go(&self) -> Result<()> {
        Ok(())
    }
}

impl dyn Machine + '_ {
    /// Run it, whatever it takes.
    pub fn ask(&self, words: &[&str]) -> Result<Output> {
        self.run(words, "", &|| true)
    }

    /// Run a script written here, with `words` as its `$1`, `$2`…, and give what it
    /// printed. A script never has anything of the person's or the list's in it: those are
    /// always handed over as words, which `sh` does not read as commands.
    pub fn script(&self, script: &str, words: &[&str]) -> Result<String> {
        self.script_reading(script, words, "")
    }

    pub fn script_reading(&self, script: &str, words: &[&str], input: &str) -> Result<String> {
        let all: Vec<&str> = ["sh", "-c", script, "sh"].into_iter().chain(words.iter().copied()).collect();
        well(self.run(&all, input, &|| true)?)
    }
}

/// What it printed, or what it said went wrong.
pub fn well(output: Output) -> Result<String> {
    if output.code == 0 {
        return Ok(output.stdout);
    }
    let said = if output.stderr.trim().is_empty() { output.stdout.trim() } else { output.stderr.trim() };
    Err(Error::Unsupported(match said {
        "" => format!("It stopped with code {}.", output.code),
        said => said.to_string(),
    }))
}

/// This computer.
pub struct Here {
    /// What asks for the password and runs a command as administrator (`Dirs::elevate`).
    pub elevate: PathBuf,
}

impl Machine for Here {
    fn run(&self, words: &[&str], input: &str, going: &dyn Fn() -> bool) -> Result<Output> {
        let mut command = Command::new(words[0]);
        command.args(&words[1..]).env("LC_ALL", "C");
        run(command, input, going)
    }

    fn as_administrator(&self, words: &[&str]) -> Result<Output> {
        let mut command = Command::new(&self.elevate);
        command.args(words).env("LC_ALL", "C");
        let output = run(command, "", &|| true)?;
        match output.code {
            // pkexec: the person closed the prompt, or it was not allowed.
            126 | 127 => Err(crate::said::password_not_given()),
            _ => Ok(output),
        }
    }

    fn web(&self, port: u16) -> Result<String> {
        Ok(format!("http://127.0.0.1:{port}")) // (not shown)
    }

    /// The address it uses towards the rest of the network. (Nothing is sent: a socket of
    /// this kind only looks up which way it would go.)
    fn address(&self) -> Option<String> {
        let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        let ip = socket.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
    }
}

/// Run a command to its end, handing it `input`, unless `going` says to stop.
pub(super) fn run(mut command: Command, input: &str, going: &dyn Fn() -> bool) -> Result<Output> {
    #[cfg(unix)]
    {
        // It may start helpers of its own: stopped together.
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Each on a thread of its own, so that nobody waits for a pipe that is full.
    let (mut to, input) = (child.stdin.take(), input.to_string());
    std::thread::spawn(move || to.as_mut().map(|to| to.write_all(input.as_bytes())));
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).into_owned()
        })
    };
    let out = reader(child.stdout.take().map(|pipe| Box::new(pipe) as _));
    let wrong = reader(child.stderr.take().map(|pipe| Box::new(pipe) as _));
    let mut pause = 5;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if !going() {
            stop(&mut child);
            return Err(Error::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(pause));
        pause = (pause * 2).min(100);
    };
    Ok(Output {
        code: status.code().unwrap_or(-1),
        stdout: out.join().unwrap_or_default(),
        stderr: wrong.join().unwrap_or_default(),
    })
}

fn stop(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Ok(group) = libc::pid_t::try_from(child.id()) {
        // SAFETY: a signal to the group this very function's caller started.
        unsafe { libc::kill(-group, libc::SIGTERM) };
        for _ in 0..50 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}
