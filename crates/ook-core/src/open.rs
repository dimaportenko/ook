//! Opening an EPUB with rbook on a stack that's deep enough for it (#427). rbook drops a ToC, and
//! follows metadata that refines metadata, by recursion, with no limit.
//!
//! Neither can nest more than its file has room for, so the stack comes from the size of the
//! largest file in the zip, whatever is in it: the zip reader fails a file that turns out longer
//! than the zip says. A file too large for that ([`MAX_FILE`]: an image, a film) can't be read
//! while the book opens: if it's the ToC, the book opens without one.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rbook::Epub;
use rbook::ebook::errors::{ArchiveError, EbookError, FormatError};
use rbook::epub::EpubOpenOptions;
use rbook::epub::errors::EpubError;

use crate::stack;

/// Stack for each byte of a file. A level of a ToC takes 64 bytes of stack and at least the 3 bytes
/// of a tag; one of metadata at most 416 (a debug build) and the 25 of `<x id="1" refines="2"/>`.
const STACK_PER_BYTE: usize = 32;
/// The largest file rbook may read while it opens a book: 8 MB, with [`stack::MAX`] for it.
const MAX_FILE: u64 = (stack::MAX / STACK_PER_BYTE) as u64;
/// The deepest ToC kept: the [`Epub`] is dropped wherever its book is. (Metadata is no more than 256
/// deep once rbook has read it, whatever is in the file: it sorts it by a depth it keeps in a byte.)
const MAX_DEPTH: usize = 128;

/// The EPUB at `path`, a zip or (as rbook allows) an unpacked folder.
pub(crate) fn open(path: &Path) -> Result<Epub, EbookError> {
    if path.is_dir() {
        // No sizes to go by: without what recurses.
        return Epub::options().skip_toc(true).skip_metadata(true).open(path);
    }
    let file = File::open(path).map_err(unreadable)?;
    read(BufReader::new(file), || File::open(path).map(BufReader::new))
}

/// The EPUB in `bytes`.
pub(crate) fn from_bytes(bytes: &'static [u8]) -> Result<Epub, EbookError> {
    read(io::Cursor::new(bytes), || Ok(io::Cursor::new(bytes)))
}

fn unreadable(source: io::Error) -> EbookError {
    EbookError::Archive(ArchiveError::UnreadableArchive { source, path: None })
}

fn read<R>(zip: R, again: impl Fn() -> io::Result<R> + Sync) -> Result<Epub, EbookError>
where
    R: Read + Seek + Send + Sync + 'static,
{
    let (largest, closed) = sizes(zip).map_err(unreadable)?;
    let opening = Arc::new(AtomicBool::new(true));
    let refused = Arc::new(AtomicBool::new(false));
    let open = |options: &EpubOpenOptions| {
        options.read(Guarded {
            inner: again().map_err(unreadable)?,
            at: 0,
            closed: closed.clone(),
            opening: opening.clone(),
            refused: refused.clone(),
        })
    };
    let stack = (1 << 20) + largest as usize * STACK_PER_BYTE;
    let chained = |e: &EbookError| matches!(e, EbookError::Format(FormatError::Epub(EpubError::CyclicMeta(_))));
    let epub = stack::on(stack, || {
        let (mut no_toc, mut no_metadata) = (false, false);
        loop {
            let mut options = Epub::options();
            let options = options.skip_toc(no_toc).skip_metadata(no_metadata);
            // A chain of over 255 overflows that byte: a panic in a debug build. A circle is an error.
            let epub = catch_unwind(AssertUnwindSafe(|| open(options)));
            let (toc, metadata) = match &epub {
                Ok(Ok(epub)) => (deep_toc(epub), false),
                Ok(Err(e)) => (refused.load(Relaxed), chained(e)),
                Err(_) => (false, true),
            };
            if (no_toc || !toc) && (no_metadata || !metadata) {
                return epub.unwrap_or_else(|panic| resume_unwind(panic));
            }
            no_toc |= toc;
            no_metadata |= metadata;
            log::warn!("too deep or too large: the book opens without its ToC ({no_toc}) or metadata ({no_metadata})");
            // `epub` is dropped here, where there's stack for it.
        }
    });
    opening.store(false, Relaxed);
    epub.map_err(unreadable)?
}

/// The size of the zip's largest file up to [`MAX_FILE`], and where the larger ones start.
fn sizes(zip: impl Read + Seek) -> io::Result<(u64, Vec<u64>)> {
    let mut zip = zip::ZipArchive::new(zip)?;
    let (mut largest, mut closed) = (0, Vec::new());
    for i in 0..zip.len() {
        let Some(size) = zip.by_index_data(i).ok().map(|file| file.size()) else {
            continue;
        };
        if size <= MAX_FILE {
            largest = largest.max(size);
        } else if let Ok(file) = zip.by_index_raw(i)
            && let Some(start) = file.data_start()
        {
            closed.push(start);
        }
    }
    Ok((largest, closed))
}

fn deep_toc(epub: &Epub) -> bool {
    (epub.toc().iter()).any(|root| root.flatten().any(|entry| entry.depth() > MAX_DEPTH))
}

/// A zip in which no file that starts at one of `closed` can be read while the book is `opening`: a
/// file is read from its start. (The search for the zip's directory may well read inside one.)
struct Guarded<R> {
    inner: R,
    at: u64,
    closed: Vec<u64>,
    opening: Arc<AtomicBool>,
    /// Set once a read was refused.
    refused: Arc<AtomicBool>,
}

impl<R: Read> Read for Guarded<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.opening.load(Relaxed) && self.closed.contains(&self.at) {
            self.refused.store(true, Relaxed);
            return Err(io::Error::other("the file is too large to open a book with"));
        }
        let n = self.inner.read(buf)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl<R: Seek> Seek for Guarded<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = self.inner.seek(to)?;
        Ok(self.at)
    }
}
