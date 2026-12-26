//! Which cover is being decoded, noted on disk (#430), so a cover that closes or hangs the app
//! doesn't do it at every launch, whatever the cause: memory, a decoder's abort, a decode with no
//! end.
//!
//! A note is a small file named as the cover, in `decoding/` in the data folder: written before the
//! cover is decoded and deleted after, whether or not there was a picture in it. One that's there
//! when the library opens is a **strike**: the app ended in the middle. It holds a line for each
//! strike in a row, naming the build that was running. A cover with one strike is decoded again,
//! after everything else; with two it's given up on, until a build that hasn't tried it: that one
//! tries once more. Importing the book again gives its cover a new name, so no strikes.
//!
//! **It can only ever cost a picture.** No book, cover file or row is touched, and nothing here
//! returns an error: a note that can't be read is no strike, and a cover whose note can't be
//! written is decoded without one. There's no fsync: a note survives the app's end, which is what
//! it's for, and a power cut that loses one loses a strike.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{fs, io};

/// A decode this many seconds old when the app is left is taken for a hang, and its note stays. A
/// younger one is a good cover the reader didn't wait for.
const HANG_SECS: i64 = 5;

/// The notes' folder in the data folder.
pub(super) fn dir_in(app_dir: &Path) -> PathBuf {
    app_dir.join("decoding")
}

/// What earlier runs of the app left on a cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strikes {
    /// The app ended while decoding it: decoded again, after everything else.
    Suspect,
    /// It did twice in a row, the last time under this build: not decoded.
    Out,
}

/// The notes, for the one worker that decodes covers and the UI thread that leaves the app.
#[derive(Debug)]
pub struct CoverNotes {
    dir: PathBuf,
    build: &'static str,
    in_hand: Mutex<Option<InHand>>,
}

/// The cover being decoded.
#[derive(Debug)]
struct InHand {
    path: PathBuf,
    /// The strikes it had before.
    before: String,
    since: i64,
    noted: bool,
}

impl InHand {
    /// Writes the note with this decode's line, or takes that line back.
    fn note(&mut self, dir: &Path, build: &str, noted: bool) {
        if self.noted == noted {
            return;
        }
        self.noted = noted;
        if !noted && self.before.is_empty() {
            return forget(&self.path);
        }
        let line = if noted { format!("{build}\n") } else { String::new() };
        let text = format!("{}{line}", self.before);
        let written = fs::write(&self.path, &text).or_else(|e| match e.kind() {
            // The first note in this data folder.
            io::ErrorKind::NotFound => fs::create_dir(dir).and_then(|()| fs::write(&self.path, &text)),
            _ => Err(e),
        });
        if let Err(e) = written {
            log::warn!("couldn't note the cover being decoded at {}: {e}", self.path.display());
        }
    }
}

impl CoverNotes {
    pub(super) fn new(app_dir: &Path, build: &'static str) -> CoverNotes {
        CoverNotes {
            dir: dir_in(app_dir),
            build,
            in_hand: Mutex::new(None),
        }
    }

    /// The covers with strikes, by file name. Read once, before this run decodes anything: a note
    /// it writes itself is no strike.
    pub fn strikes(&self) -> HashMap<String, Strikes> {
        let Ok(notes) = fs::read_dir(&self.dir) else {
            return HashMap::new();
        };
        notes
            .flatten()
            .filter_map(|note| {
                let strikes = strikes_in(&read(&note.path()), self.build)?;
                Some((note.file_name().into_string().ok()?, strikes))
            })
            .collect()
    }

    /// The cover file `name` is about to be decoded, at `now` (unix seconds).
    pub fn begin(&self, name: &str, now: i64) {
        let path = self.dir.join(name);
        let mut cover = InHand {
            before: read(&path),
            path,
            since: now,
            noted: false,
        };
        cover.note(&self.dir, self.build, true);
        *self.in_hand() = Some(cover);
    }

    /// The decode ended, with a picture or without: its strikes go.
    pub fn end(&self) {
        if let Some(cover) = self.in_hand().take() {
            forget(&cover.path);
        }
    }

    /// The reader is leaving the app at `now` (it quits, or goes to the background, where it may be
    /// killed unseen): a decode under way is no strike, unless it's old enough to be a hang.
    pub fn leaving(&self, now: i64) {
        if let Some(cover) = &mut *self.in_hand() {
            cover.note(&self.dir, self.build, now - cover.since >= HANG_SECS);
        }
    }

    /// The reader is back, and the decode [`CoverNotes::leaving`] excused may still be going.
    pub fn back(&self) {
        if let Some(cover) = &mut *self.in_hand() {
            cover.note(&self.dir, self.build, true);
        }
    }

    fn in_hand(&self) -> MutexGuard<'_, Option<InHand>> {
        self.in_hand.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Deletes the note at `path`; none there is fine. In a folder that lets go of nothing it's
/// emptied, so a good cover doesn't gather strikes there.
pub(super) fn forget(path: &Path) {
    if let Err(e) = fs::remove_file(path)
        && e.kind() != io::ErrorKind::NotFound
    {
        let _ = fs::write(path, "");
    }
}

/// The note at `path`, or nothing if it can't be read.
fn read(path: &Path) -> String {
    fs::read(path).map_or_else(|_| String::new(), |note| String::from_utf8_lossy(&note).into_owned())
}

/// What a note says to this `build`. A damaged one never says more than [`Strikes::Suspect`]: its
/// last line is no build's name.
fn strikes_in(note: &str, build: &str) -> Option<Strikes> {
    let last = note.lines().last()?;
    Some(match note.lines().count() {
        2.. if last == build => Strikes::Out,
        _ => Strikes::Suspect,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const COVER: &str = "a.cover.jpg";

    fn app_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("temp dir")
    }

    /// The app under `build`, killed while it decodes the cover.
    fn killed(app_dir: &Path, build: &'static str) {
        CoverNotes::new(app_dir, build).begin(COVER, 0);
    }

    fn strikes(app_dir: &Path, build: &'static str) -> Option<Strikes> {
        CoverNotes::new(app_dir, build).strikes().get(COVER).copied()
    }

    /// #430: two strikes in a row and the cover is given up on. A decode that ends in between
    /// starts the count again, so kills now and then never cost a good cover its picture.
    #[test]
    fn two_strikes_in_a_row_give_a_cover_up() {
        let dir = app_dir();
        assert_eq!(strikes(dir.path(), "one"), None);
        killed(dir.path(), "one");
        assert_eq!(strikes(dir.path(), "one"), Some(Strikes::Suspect));
        let notes = CoverNotes::new(dir.path(), "one");
        notes.begin(COVER, 0);
        notes.end();
        assert_eq!(strikes(dir.path(), "one"), None, "it was decoded after all");
        killed(dir.path(), "one");
        killed(dir.path(), "one");
        assert_eq!(strikes(dir.path(), "one"), Some(Strikes::Out));
    }

    /// Another build tries a cover given up on once more, since it may decode it: a good cover gets
    /// its picture back, and a bad one ends each build once.
    #[test]
    fn another_build_tries_a_cover_given_up_on_once() {
        let dir = app_dir();
        killed(dir.path(), "one");
        killed(dir.path(), "one");
        assert_eq!(strikes(dir.path(), "two"), Some(Strikes::Suspect));
        killed(dir.path(), "two");
        assert_eq!(strikes(dir.path(), "two"), Some(Strikes::Out));
    }

    /// Quitting, or going to the background, in the middle of a decode is no strike, and an earlier
    /// strike stays as it was. A decode five seconds old is a hang, and one that goes on once the
    /// reader is back counts again.
    #[test]
    fn leaving_the_app_is_a_strike_only_on_a_hang() {
        let dir = app_dir();
        let notes = CoverNotes::new(dir.path(), "one");
        notes.begin(COVER, 100);
        notes.leaving(104);
        assert_eq!(strikes(dir.path(), "one"), None, "a decode just begun");
        notes.back();
        assert_eq!(strikes(dir.path(), "one"), Some(Strikes::Suspect), "back");
        notes.leaving(104);
        notes.leaving(105);
        assert_eq!(strikes(dir.path(), "one"), Some(Strikes::Suspect), "a hang");

        let notes = CoverNotes::new(dir.path(), "one");
        notes.begin(COVER, 200);
        assert_eq!(strikes(dir.path(), "one"), Some(Strikes::Out));
        notes.leaving(200);
        assert_eq!(
            strikes(dir.path(), "one"),
            Some(Strikes::Suspect),
            "the first strike went"
        );
    }

    /// A damaged note never gives a cover up by itself, whatever it holds: an empty one is no
    /// strike, and the rest are one.
    #[test]
    fn a_damaged_note_never_gives_a_cover_up() {
        let dir = app_dir();
        let notes = dir_in(dir.path());
        fs::create_dir(&notes).unwrap();
        for (note, says) in [
            (&b""[..], None),
            (b"\xff\xfe\0\0\n\n\x80\n", Some(Strikes::Suspect)),
            (b"one\none\non", Some(Strikes::Suspect)),
        ] {
            fs::write(notes.join(COVER), note).unwrap();
            assert_eq!(strikes(dir.path(), "one"), says, "{note:?}");
        }
    }

    /// Two copies of the app running at once decode the same cover: neither's end leaves a strike.
    #[test]
    fn two_running_copies_leave_no_strike() {
        let dir = app_dir();
        let (a, b) = (CoverNotes::new(dir.path(), "one"), CoverNotes::new(dir.path(), "one"));
        a.begin(COVER, 0);
        b.begin(COVER, 0);
        b.end();
        a.end();
        assert_eq!(strikes(dir.path(), "one"), None);
    }

    /// In a folder that can't be written nothing is noted and nothing fails; in one that lets go of
    /// no file (its notes still writable) a good cover gathers no strikes.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_be_written_gives_no_cover_up() {
        use std::os::unix::fs::PermissionsExt;
        let dir = app_dir();
        let notes = dir_in(dir.path());
        fs::create_dir(&notes).unwrap();
        fs::write(notes.join(COVER), "one\n").unwrap();
        let set = |mode| fs::set_permissions(&notes, fs::Permissions::from_mode(mode)).unwrap();
        set(0o555);
        let app = CoverNotes::new(dir.path(), "one");
        app.begin("b.cover.jpg", 0);
        app.end();
        app.begin(COVER, 0);
        app.end();
        let left = app.strikes();
        set(0o755);
        assert_eq!(left, HashMap::new());
    }
}
