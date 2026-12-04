//! PROTOTYPE (ook #7): macOS window. `cargo run --release -p book-view`.
//! Arrow keys / Space or click the side margins to turn; drag to select.
//!
//! `OOK_AUTOTURN=12 cargo run --release -p book-view` turns 12 pages one second apart, logs
//! every encoded and presented frame natively, prints a summary and exits.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::{App, FrameOutcome};

#[derive(Default)]
struct Log {
    encoded: Vec<(u64, Instant, bool, Option<f64>)>, // seq, at, drawn, hz
    presented: Vec<(u64, Option<Instant>)>,
    turns: Vec<Instant>,
    outcomes: [usize; 3],
}

static LOG: std::sync::OnceLock<Arc<Mutex<Log>>> = std::sync::OnceLock::new();

fn main() {
    let auto: Option<usize> = std::env::var("OOK_AUTOTURN").ok().and_then(|v| v.parse().ok());
    let manual = std::env::var("OOK_LOG").is_ok();
    let log = LOG.get_or_init(Default::default).clone();
    let mut app = App::new(book_view::spec(book_view::desktop_state));
    if manual {
        // You turn pages; each page change seen in a drawn frame counts as a turn. Quit (Cmd+Q)
        // or close the window to print the report.
        let (l1, l2, l3) = (log.clone(), log.clone(), log.clone());
        let mut last_page = 0usize;
        app = app
            .on_frame_encoded(move |f| {
                let drawn = matches!(f.outcome(), FrameOutcome::Drawn);
                l1.lock().unwrap().encoded.push((f.seq(), f.at(), drawn, f.refresh_hz()));
            })
            .on_frame_presented(move |p| l2.lock().unwrap().presented.push((p.seq(), p.presented_at())))
            .on_frame_drawn(move |rt: &rune::Runtime<book_view::State>| {
                if rt.state.page != last_page {
                    last_page = rt.state.page;
                    l3.lock().unwrap().turns.push(Instant::now());
                }
            })
            .on_close(|s, _| report(&LOG.get().unwrap().lock().unwrap(), &s.book))
            .on_quit(|s, _| report(&LOG.get().unwrap().lock().unwrap(), &s.book));
    }
    if std::env::var("OOK_AXPROBE").is_ok() {
        // ook #23: probe NSAccessibility in-process on the main thread at set times. A thread
        // wakes the app; the queued turn makes frames draw so `on_frame_drawn` runs.
        let q: Arc<std::sync::atomic::AtomicUsize> = Default::default();
        let q2 = q.clone();
        app = app.init(move || { let mut s = book_view::desktop_state(); s.queued_turns = q2; s });
        let start = Instant::now();
        let mut step = 0;
        app = app.on_frame_drawn(move |rt: &rune::Runtime<book_view::State>| {
            let t = start.elapsed().as_secs_f64();
            if step == 0 && t > 1.5 { step = 1; let _ = book_view::axprobe::dump("activate"); }
            else if step == 1 && t > 3.0 { step = 2; println!("{}", book_view::axprobe::dump(&format!("page {}", rt.state.page + 1))); }
            else if step == 2 && t > 5.5 { step = 3; println!("{}", book_view::axprobe::dump(&format!("after one turn: page {}", rt.state.page + 1))); std::process::exit(0); }
        });
        let handle = app.handle();
        std::thread::spawn(move || {
            for i in 0..30 {
                std::thread::sleep(Duration::from_millis(250));
                if i == 16 { q.fetch_add(1, Ordering::SeqCst); }
                handle.wake();
            }
        });
    }
    if let Some(n) = auto {
        let (l1, l2) = (log.clone(), log.clone());
        app = app
            .on_frame_encoded(move |f| {
                let drawn = matches!(f.outcome(), FrameOutcome::Drawn);
                let k = match f.outcome() { FrameOutcome::Drawn => 0, FrameOutcome::Unchanged => 1, _ => 2 };
                l1.lock().unwrap().outcomes[k] += 1;
                l1.lock().unwrap().encoded.push((f.seq(), f.at(), drawn, f.refresh_hz()));
            })
            .on_frame_presented(move |p| l2.lock().unwrap().presented.push((p.seq(), p.presented_at())));
        let q: Arc<std::sync::atomic::AtomicUsize> = Default::default();
        let book_slot: Arc<Mutex<Option<Arc<book_view::Book>>>> = Default::default();
        let (q2, slot2) = (q.clone(), book_slot.clone());
        app = app.init(move || {
            let mut s = book_view::desktop_state();
            s.queued_turns = q2;
            *slot2.lock().unwrap() = Some(s.book.clone());
            s
        });
        let handle = app.handle();
        let l3 = log.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(3000));
            for _ in 0..n {
                l3.lock().unwrap().turns.push(Instant::now());
                q.fetch_add(1, Ordering::SeqCst);
                handle.wake();
                std::thread::sleep(Duration::from_millis(1500));
            }
            let book = book_slot.lock().unwrap().clone().expect("book loaded");
            report(&l3.lock().unwrap(), &book);
            std::process::exit(0);
        });
    }
    app.run();
}

fn report(log: &Log, book: &book_view::Book) {
    let hz = log.encoded.iter().rev().find_map(|e| e.3).unwrap_or(60.0);
    let period = 1000.0 / hz;
    let mut intervals = Vec::new();
    let mut missed = 0;
    let mut drawn_per_turn = Vec::new();
    let mut idle_draws = 0;
    for (k, &t) in log.turns.iter().enumerate() {
        let end = log.turns.get(k + 1).copied().unwrap_or(t + Duration::from_millis(1500));
        // Manual turns can come faster than 1.5 s; only count a still page when it was still.
        let end = end.max(t + Duration::from_millis(900));
        // Present times of frames encoded within 600 ms after the turn started.
        let seqs: Vec<u64> = log.encoded.iter()
            .filter(|e| e.2 && e.1 >= t && e.1 < t + Duration::from_millis(850))
            .map(|e| e.0).collect();
        drawn_per_turn.push(seqs.len());
        let mut pts: Vec<Instant> = log.presented.iter()
            .filter(|p| seqs.contains(&p.0)).filter_map(|p| p.1).collect();
        pts.sort();
        for w in pts.windows(2) {
            let ms = (w[1] - w[0]).as_secs_f64() * 1e3;
            intervals.push(ms);
            if ms > 1.5 * period {
                missed += 1;
            }
        }
        // A still page: anything drawn from 900 ms after the turn (the spring settles by ~790 ms)
        // until the next one.
        idle_draws += log.encoded.iter()
            .filter(|e| e.2 && e.1 >= t + Duration::from_millis(900) && e.1 < end).count();
    }
    intervals.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |q: f64| intervals.get(((intervals.len() as f64 - 1.0) * q) as usize).copied().unwrap_or(0.0);
    let r = book.raster_ms.lock().unwrap();
    eprintln!("== ook spike native report ==");
    eprintln!("display {hz:.0} Hz (period {period:.2} ms); turns {}", log.turns.len());
    eprintln!("frame outcomes drawn/unchanged/skipped: {:?}", log.outcomes);
    eprintln!("drawn frames per turn: {drawn_per_turn:?}");
    eprintln!("present interval during turns: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms; missed refreshes (>1.5 periods): {missed} of {}",
        pct(0.5), pct(0.95), intervals.last().copied().unwrap_or(0.0), intervals.len());
    eprintln!("frames drawn on a still page (900..1500 ms after each turn): {idle_draws}");
    eprintln!("fonts {:.1} ms, layout+paginate {:.1} ms, pages {}; page rasters (ms): n={} max {:.1} mean {:.1}",
        book.t_fonts_ms, book.t_layout_ms, book.pages.len(), r.len(),
        r.iter().cloned().fold(0.0, f64::max), r.iter().sum::<f64>() / r.len().max(1) as f64);
}
