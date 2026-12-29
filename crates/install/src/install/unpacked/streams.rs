//! Compressed files that are several, one after the other: what the programs that compress
//! on all processors at once write (`pbzip2`, `pzstd`). The readers used here stop at the
//! end of the first, which left an archive cut off after its first 900 kB.

use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use std::cell::RefCell;
use std::io::{BufRead, Error, Read, Result};
use std::rc::Rc;

/// Every stream of a `.bz2`, as one.
pub(super) struct Bz2<R: Read> {
    all: Rc<RefCell<Parts<R>>>,
    now: bzip2_rs::DecoderReader<Part<R>>,
}

impl<R: Read> Bz2<R> {
    pub fn new(from: R) -> Bz2<R> {
        let all = Rc::new(RefCell::new(Parts { from, held: Vec::new(), at: 0, begun: false, ended: false }));
        Bz2 { now: bzip2_rs::DecoderReader::new(Part(all.clone())), all }
    }
}

impl<R: Read> Read for Bz2<R> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        loop {
            let read = self.now.read(into)?;
            if read > 0 || into.is_empty() || !self.all.borrow_mut().go_on()? {
                return Ok(read);
            }
            self.now = bzip2_rs::DecoderReader::new(Part(self.all.clone()));
        }
    }
}

/// How a stream begins: "BZh", how large its parts are (1 to 9), and six bytes that are the
/// same in every one. By chance they do not turn up in what is compressed.
const HEAD: usize = 10;

fn begins(bytes: &[u8]) -> bool {
    bytes.starts_with(b"BZh") && matches!(bytes[3], b'1'..=b'9') && bytes[4..HEAD] == *b"\x31\x41\x59\x26\x53\x59"
}

struct Parts<R> {
    from: R,
    held: Vec<u8>,
    /// How much of what is held was given out.
    at: usize,
    /// Something of this stream was given out.
    begun: bool,
    ended: bool,
}

impl<R: Read> Parts<R> {
    /// Have the beginning of a stream in sight, if there is one that begins here.
    fn fill(&mut self) -> Result<()> {
        if self.held.len() - self.at >= HEAD || self.ended {
            return Ok(());
        }
        self.held.drain(..self.at);
        self.at = 0;
        let mut piece = [0u8; 1 << 14];
        while self.held.len() < HEAD && !self.ended {
            let read = self.from.read(&mut piece)?;
            self.ended = read == 0;
            self.held.extend_from_slice(&piece[..read]);
        }
        Ok(())
    }

    /// Some of the stream that is being read, up to where the next one begins.
    fn some(&mut self, into: &mut [u8]) -> Result<usize> {
        self.fill()?;
        let held = &self.held[self.at..];
        // (The last few bytes held may be the beginning of a beginning, and wait for more.)
        let mut sure = if self.ended { held.len() } else { held.len() + 1 - HEAD };
        let first = usize::from(!self.begun);
        let near = &held[..held.len().min(into.len() + HEAD)];
        if let Some(next) = near.windows(HEAD).skip(first).position(begins) {
            sure = sure.min(next + first);
        }
        let give = sure.min(into.len());
        into[..give].copy_from_slice(&held[..give]);
        self.at += give;
        self.begun |= give > 0;
        Ok(give)
    }

    /// Is there another stream after this one? What is left of this one is passed over: the
    /// reader is done with it.
    fn go_on(&mut self) -> Result<bool> {
        let mut rest = [0u8; 1 << 10];
        while self.some(&mut rest)? > 0 {}
        self.begun = false;
        Ok(self.held[self.at..].get(..HEAD).is_some_and(begins))
    }
}

struct Part<R>(Rc<RefCell<Parts<R>>>);

impl<R: Read> Read for Part<R> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        self.0.borrow_mut().some(into)
    }
}

/// Every frame of a `.zst`, as one.
pub(super) struct Zst<R> {
    from: R,
    frame: FrameDecoder,
    begun: bool,
}

impl<R: BufRead> Zst<R> {
    pub fn new(from: R) -> Zst<R> {
        Zst { from, frame: FrameDecoder::new(), begun: false }
    }

    /// Go on to the next frame; none at the end of the file.
    fn next(&mut self) -> Result<bool> {
        while !self.from.fill_buf()?.is_empty() {
            match self.frame.init(&mut self.from) {
                Ok(()) => return Ok(true),
                // (One that holds words of the program that wrote it, and nothing of the file.)
                Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame { length, .. })) => {
                    std::io::copy(&mut self.from.by_ref().take(length.into()), &mut std::io::sink())?;
                }
                Err(why) => return Err(Error::other(why)),
            }
        }
        Ok(false)
    }
}

impl<R: BufRead> Read for Zst<R> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        if into.is_empty() {
            return Ok(0);
        }
        loop {
            if !self.begun || (self.frame.is_finished() && self.frame.can_collect() == 0) {
                self.begun = true;
                if !self.next()? {
                    self.begun = false;
                    return Ok(0);
                }
            }
            while self.frame.can_collect() == 0 && !self.frame.is_finished() {
                let one = BlockDecodingStrategy::UptoBlocks(1);
                self.frame.decode_blocks(&mut self.from, one).map_err(Error::other)?;
            }
            let read = self.frame.read(into)?;
            if read > 0 {
                return Ok(read);
            }
        }
    }
}
