//! A compressed file that is several, one after the other: what a program that compresses
//! on all processors at once writes (`pzstd`). The reader used here stops at the end of the
//! first, which left an archive cut off there.

use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use std::io::{BufRead, Error, Read, Result};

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
