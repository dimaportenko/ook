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

use super::files::bare;
use crate::config::Config;

/// A decode this many seconds old when the app is left is taken for a hang, and its note stays. A
/// younger one is a good cover the reader didn't wait for.
const HANG_SECS: i64 = 5;

/// The notes' folder in the data folder.
fn dir_in(config: &Config) -> PathBuf {
    config.app_dir.join("decoding")
}

/// Where the note on the cover `name` goes: the only way to one by name. None for a name that isn't
/// a bare file name, so a bad row can't reach outside the folder.
fn note_path(config: &Config, name: &str) -> Option<PathBuf> {
    Some(dir_in(config).join(bare(name).ok()?))
}

/// Deletes the note on the cover `name`, if it has one: its book goes.
pub(super) fn forget_cover(config: &Config, name: &str) {
    if let Some(path) = note_path(config, name) {
        forget(&path);
    }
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
    config: Config,
    build: &'static str,
    /// Held while a note is written or deleted, so leaving the app never falls between a cover and
    /// its note. The UI thread can so wait for one small file operation of the worker's, of the
    /// kind it then does itself; never for a decode.
    now: Mutex<Now>,
}

#[derive(Debug, Default)]
struct Now {
    in_hand: Option<InHand>,
    /// The reader has left the app: what's decoded meanwhile is no strike.
    away: bool,
}

/// The cover being decoded.
#[derive(Debug)]
struct InHand {
    cover: PathBuf,
    note: PathBuf,
    /// The strikes it had before.
    before: String,
    since: i64,
    noted: bool,
}

impl InHand {
    /// Writes the note with this decode's line, or takes that line back.
    fn note(&mut self, build: &str, noted: bool) {
        if self.noted == noted {
            return;
        }
        self.noted = noted;
        if !noted && self.before.is_empty() {
            return forget(&self.note);
        }
        let line = if noted { format!("{build}\n") } else { String::new() };
        let text = format!("{}{line}", self.before);
        let written = fs::write(&self.note, &text).or_else(|e| match (e.kind(), self.note.parent()) {
            // The first note in this data folder.
            (io::ErrorKind::NotFound, Some(dir)) => fs::create_dir(dir).and_then(|()| fs::write(&self.note, &text)),
            _ => Err(e),
        });
        if let Err(e) = written {
            log::warn!("couldn't note the cover being decoded at {}: {e}", self.note.display());
        }
    }

    /// Whether its book was removed, or imported again, while it was decoded: its note went with
    /// it, and isn't written again.
    fn gone(&self) -> bool {
        matches!(self.cover.try_exists(), Ok(false))
    }
}

impl CoverNotes {
    pub(super) fn new(config: &Config, build: &'static str) -> CoverNotes {
        CoverNotes {
            config: config.clone(),
            build,
            now: Mutex::default(),
        }
    }

    /// The covers with strikes, by file name. Read once, before this run decodes anything: a note
    /// it writes itself is no strike.
    pub fn strikes(&self) -> HashMap<String, Strikes> {
        let Ok(notes) = fs::read_dir(dir_in(&self.config)) else {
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

    /// The cover file `name` is about to be decoded, at `at` (unix seconds). With the reader away it
    /// gets no strike.
    pub fn begin(&self, name: &str, at: i64) {
        let in_hand = note_path(&self.config, name).map(|note| InHand {
            cover: self.config.books_dir.join(name),
            before: read(&note),
            note,
            since: at,
            noted: false,
        });
        let mut now = self.now();
        now.in_hand = in_hand;
        if !now.away
            && let Some(cover) = &mut now.in_hand
        {
            cover.note(self.build, true);
        }
    }

    /// The decode ended, with a picture or without: its strikes go.
    pub fn end(&self) {
        let mut now = self.now();
        if let Some(cover) = now.in_hand.take() {
            forget(&cover.note);
        }
    }

    /// The reader left the app at `at` (it quits, or goes to the background, where it may be killed
    /// unseen): a decode under way is no strike, unless it's old enough to be a hang, and nor is one
    /// begun from here on. Left already, nothing changes: the time since is no decode's.
    pub fn leaving(&self, at: i64) {
        let mut now = self.now();
        if std::mem::replace(&mut now.away, true) {
            return;
        }
        if let Some(cover) = &mut now.in_hand
            && !cover.gone()
        {
            cover.note(self.build, at - cover.since >= HANG_SECS);
        }
    }

    /// The reader is back at `at`, and a decode [`CoverNotes::leaving`] excused may still be going:
    /// it counts again, and its age from now, since the app may have been suspended.
    pub fn back(&self, at: i64) {
        let mut now = self.now();
        now.away = false;
        if let Some(cover) = &mut now.in_hand
            && !cover.noted
            && !cover.gone()
        {
            cover.since = at;
            cover.note(self.build, true);
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Deletes the note at `path`; none there is fine. In a folder that lets go of nothing it's
/// emptied, so a good cover doesn't gather strikes there.
fn forget(path: &Path) {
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

    /// A data folder with the cover in it.
    fn data() -> (tempfile::TempDir, Config) {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = Config::from_app_dir(dir.path().to_path_buf());
        config.ensure_dirs().unwrap();
        fs::write(config.books_dir.join(COVER), "art").unwrap();
        (dir, config)
    }

    /// The app under `build`, killed while it decodes the cover.
    fn killed(config: &Config, build: &'static str) {
        CoverNotes::new(config, build).begin(COVER, 0);
    }

    fn strikes(config: &Config, build: &'static str) -> Option<Strikes> {
        CoverNotes::new(config, build).strikes().get(COVER).copied()
    }

    /// #430: two strikes in a row and the cover is given up on. A decode that ends in between
    /// starts the count again, so kills now and then never cost a good cover its picture.
    #[test]
    fn two_strikes_in_a_row_give_a_cover_up() {
        let (_dir, config) = data();
        assert_eq!(strikes(&config, "one"), None);
        killed(&config, "one");
        assert_eq!(strikes(&config, "one"), Some(Strikes::Suspect));
        let notes = CoverNotes::new(&config, "one");
        notes.begin(COVER, 0);
        notes.end();
        assert_eq!(strikes(&config, "one"), None, "it was decoded after all");
        killed(&config, "one");
        killed(&config, "one");
        assert_eq!(strikes(&config, "one"), Some(Strikes::Out));
    }

    /// Another build tries a cover given up on once more, since it may decode it: a good cover gets
    /// its picture back, and a bad one ends each build once.
    #[test]
    fn another_build_tries_a_cover_given_up_on_once() {
        let (_dir, config) = data();
        killed(&config, "one");
        killed(&config, "one");
        assert_eq!(strikes(&config, "two"), Some(Strikes::Suspect));
        killed(&config, "two");
        assert_eq!(strikes(&config, "two"), Some(Strikes::Out));
    }

    /// Quitting, or going to the background, in the middle of a decode is no strike, and an earlier
    /// strike stays as it was. A decode five seconds old is a hang.
    #[test]
    fn leaving_the_app_is_a_strike_only_on_a_hang() {
        let (_dir, config) = data();
        for (left, says) in [(104, None), (105, Some(Strikes::Suspect))] {
            let notes = CoverNotes::new(&config, "one");
            notes.begin(COVER, 100);
            notes.leaving(left);
            assert_eq!(strikes(&config, "one"), says, "left at {left}");
        }
        let notes = CoverNotes::new(&config, "one");
        notes.begin(COVER, 200);
        assert_eq!(strikes(&config, "one"), Some(Strikes::Out));
        notes.leaving(200);
        assert_eq!(strikes(&config, "one"), Some(Strikes::Suspect), "the first strike went");
    }

    /// The worker goes on to the next cover after the reader leaves, and the app may be killed on
    /// that one: no strike either. Once the reader is back, it counts.
    #[test]
    fn a_cover_begun_while_the_reader_is_away_is_no_strike_until_they_are_back() {
        let (_dir, config) = data();
        let notes = CoverNotes::new(&config, "one");
        notes.leaving(100);
        notes.begin(COVER, 101);
        assert_eq!(strikes(&config, "one"), None, "away");
        notes.back(102);
        assert_eq!(strikes(&config, "one"), Some(Strikes::Suspect), "back");
        notes.end();
        notes.begin(COVER, 103);
        assert_eq!(strikes(&config, "one"), Some(Strikes::Suspect), "the next one");
    }

    /// Leaving at the very moment the worker begins a cover: whichever comes first, no strike. 500
    /// races, since an order that misses one shows only in some.
    #[test]
    fn leaving_as_a_cover_begins_leaves_no_strike() {
        let (_dir, config) = data();
        for race in 0..500 {
            let notes = CoverNotes::new(&config, "one");
            let start = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                s.spawn(|| {
                    start.wait();
                    notes.begin(COVER, 100);
                });
                start.wait();
                notes.leaving(100);
            });
            assert_eq!(strikes(&config, "one"), None, "race {race}");
        }
    }

    /// Time away is no decode's: an hour suspended makes no hang, whether iOS then ends the app or
    /// the reader comes back and leaves again. A hang found before stays one.
    #[test]
    fn time_away_does_not_make_a_hang() {
        let (_dir, config) = data();
        let notes = CoverNotes::new(&config, "one");
        notes.begin(COVER, 100);
        notes.leaving(101);
        notes.leaving(3_700);
        assert_eq!(strikes(&config, "one"), None, "ended in the background");
        notes.back(3_701);
        notes.leaving(3_705);
        assert_eq!(strikes(&config, "one"), None, "back for four seconds");
        notes.back(3_706);
        notes.leaving(3_711);
        assert_eq!(strikes(&config, "one"), Some(Strikes::Suspect), "back for five");
        notes.back(3_712);
        notes.leaving(3_713);
        assert_eq!(strikes(&config, "one"), Some(Strikes::Suspect), "it had hung");
    }

    /// A book removed while its cover hangs takes the note with it for good: neither leaving nor
    /// coming back writes it again.
    #[test]
    fn the_note_of_a_removed_cover_is_not_written_again() {
        let (_dir, config) = data();
        let remove = || {
            fs::remove_file(config.books_dir.join(COVER)).unwrap();
            forget_cover(&config, COVER);
        };
        let notes = CoverNotes::new(&config, "one");
        notes.begin(COVER, 100);
        notes.leaving(101);
        remove();
        notes.back(102);
        assert_eq!(strikes(&config, "one"), None, "back");

        fs::write(config.books_dir.join(COVER), "art").unwrap();
        killed(&config, "one");
        let notes = CoverNotes::new(&config, "one");
        notes.begin(COVER, 100);
        remove();
        notes.leaving(101);
        assert_eq!(strikes(&config, "one"), None, "left, with an earlier strike");
    }

    /// A damaged note never gives a cover up by itself, whatever it holds: an empty one is no
    /// strike, and the rest are one.
    #[test]
    fn a_damaged_note_never_gives_a_cover_up() {
        let (_dir, config) = data();
        let notes = dir_in(&config);
        fs::create_dir(&notes).unwrap();
        for (note, says) in [
            (&b""[..], None),
            (b"\xff\xfe\0\0\n\n\x80\n", Some(Strikes::Suspect)),
            (b"one\none\non", Some(Strikes::Suspect)),
        ] {
            fs::write(notes.join(COVER), note).unwrap();
            assert_eq!(strikes(&config, "one"), says, "{note:?}");
        }
    }

    /// Two copies of the app running at once decode the same cover: neither's end leaves a strike.
    #[test]
    fn two_running_copies_leave_no_strike() {
        let (_dir, config) = data();
        let (a, b) = (CoverNotes::new(&config, "one"), CoverNotes::new(&config, "one"));
        a.begin(COVER, 0);
        b.begin(COVER, 0);
        b.end();
        a.end();
        assert_eq!(strikes(&config, "one"), None);
    }

    /// In a folder that can't be written nothing is noted and nothing fails; in one that lets go of
    /// no file (its notes still writable) a good cover gathers no strikes.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_be_written_gives_no_cover_up() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, config) = data();
        let notes = dir_in(&config);
        fs::create_dir(&notes).unwrap();
        fs::write(notes.join(COVER), "one\n").unwrap();
        let set = |mode| fs::set_permissions(&notes, fs::Permissions::from_mode(mode)).unwrap();
        set(0o555);
        let app = CoverNotes::new(&config, "one");
        app.begin("b.cover.jpg", 0);
        app.end();
        app.begin(COVER, 0);
        app.end();
        let left = app.strikes();
        set(0o755);
        assert_eq!(left, HashMap::new());
    }
}
