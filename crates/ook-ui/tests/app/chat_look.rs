//! The chat panel restyled (#325, spec #318 §8): its geometry and padding (the study's `#chat`),
//! the messages' and the composer's shapes, and its glass: the composer's row sits below the
//! messages on the paper (the user's choice on #344), so its controls are glass's flat composite,
//! and the chat's one real blur is the picker's listbox. What's asserted is drawn: the laid-out
//! boxes, the pixels, and Rune's presented blur.

use ook_core::Theme;
use ook_ui::testing::{self, settle};
use rune::{Key, KeyEvent, Mods, WheelEvent};

use crate::chat::{PHONE, ask, blur, keyed, long_reply, mac_with, open_chat, phone_with, plain};
use crate::settings::{Rt, centre_of, click, tap};
use crate::theme::{capture, pixel, run_out};

/// The laid-out box of the element keyed `key`, as drawn.
fn rect(rt: &Rt, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0
}

fn info(rt: &Rt, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The element keyed `key` inside the one keyed `within`.
fn info_in(rt: &Rt, within: &str, key: &str) -> rune::ElementInfo {
    let outer = format!("{}/", info(rt, within).path);
    rt.elements()
        .into_iter()
        .find(|e| e.path.starts_with(&outer) && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in {within}"))
}

fn near(a: [u8; 3], b: [u8; 3], by: u8) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= by)
}

/// `over` at `amount` over `under`, in sRGB bytes.
fn mix(under: [u8; 3], over: [u8; 3], amount: f32) -> [u8; 3] {
    std::array::from_fn(|c| (under[c] as f32 + (over[c] as f32 - under[c] as f32) * amount).round() as u8)
}

/// Shift-Tab then Tab: the keys move the focus off the focused control and back to it, so its
/// ring shows (#351).
pub(crate) fn tab_out_and_back(rt: &mut Rt) {
    for shift in [true, false] {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        });
        run_out(rt);
    }
}

fn close_to(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 0.5, "{what}: {got}, not {want}");
}

/// The chat on the Mac in `theme`, a reply to "Which city?" settled, the focus off the composer.
fn settled_mac(theme: Theme) -> Rt {
    let script = plain();
    let mut rt = mac_with(keyed(), [script.clone()]);
    testing::choose_theme(&mut rt, theme);
    settle(&mut rt);
    open_chat(&mut rt);
    ask(&mut rt, "Which city?");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    rt
}

/// The panel per #318 §8 and the study's `#chat`: 672 wide at the trailing edge of a wide Mac
/// window, padded 20 top (below the titlebar band), 24 at the sides and 22 at the bottom, 16
/// between its header, messages and composer; its leading corners round 26, a rim and a long
/// drop over the scrim; the pills' words 15 pt (14 on the phone). On the phone it fills the width, square, padded 14, 16 and 18 inside
/// the safe area.
///
/// The header (#318 §3, §8): the title is the study's 29 pt dialog heading in the UI face; the
/// model picker is the shared reading controls' 44 pt capsule (#318 §6), its listbox glass over
/// the messages, blurring them, each provider's name on the options' text line; Close a 44 pt
/// circle of glass.
#[test]
fn the_panel_takes_the_study_s_geometry() {
    let mut rt = settled_mac(Theme::Day);
    let panel = rect(&rt, "chat-panel");
    assert_eq!(
        (panel[0], panel[2]),
        (800.0 - 672.0, 672.0),
        "wide: 672 at the trailing edge"
    );
    let [hx, hy, hw, hh] = rect(&rt, "chat-header");
    let [_, ly, _, _] = rect(&rt, "chat-list");
    let [_, cy, _, ch] = rect(&rt, "chat-compose");
    close_to(hx - panel[0], 24.0, "the leading padding");
    close_to(panel[0] + panel[2] - (hx + hw), 24.0, "the trailing padding");
    // Below the macOS titlebar band (28), as the chrome is.
    close_to(hy, 28.0 + 20.0, "the top padding");
    close_to(ly - (hy + hh), 16.0, "header to messages");
    close_to(600.0 - (cy + ch), 22.0, "the bottom padding");
    let shot = capture(&mut rt, "book");
    let (paper, _) = Theme::Day.colors();
    // The rounded corner shows what's beside the panel (dimmed), the edge below it the paper.
    let corner = pixel(&shot, 2.0, (panel[0] + 2.0, 2.0));
    assert!(!near(corner, paper, 20), "the leading corner is square: {corner:?}");
    assert!(
        near(pixel(&shot, 2.0, (panel[0] + 4.0, 300.0)), paper, 3),
        "the panel's paper"
    );
    // Its rim on the paper (the study's `dialog` edge: Day's is white).
    let edge = pixel(&shot, 2.0, (panel[0] + 0.25, 300.0));
    assert!(
        (0..3).all(|c| edge[c] >= paper[c] + 4),
        "no rim at the panel's edge: {edge:?} on {paper:?}"
    );
    // Its drop darkens the scrim beside it.
    let beside = pixel(&shot, 2.0, (panel[0] - 3.0, 10.0));
    let away = pixel(&shot, 2.0, (20.0, 10.0));
    assert!(
        (0..3).all(|c| beside[c] + 3 <= away[c]),
        "no drop beside the panel: {beside:?} against {away:?}"
    );

    // The pills' words: 15 pt here, 14 on the phone (below), so Reset is 14/15 as wide there.
    let wide_reset = info(&rt, "chat-reset-label").text_size.expect("Reset's words")[0];

    // The header.
    {
        // "Chat"'s capitals: about 0.7 of 29 pt tall (17 would be ~12).
        let (w, _, rgba) = rt
            .capture_subtree_pixels("chat-title")
            .expect("the title draws")
            .to_rgba()
            .expect("CPU pixels");
        let w = w as usize;
        let inked = |y: usize| (0..w).any(|x| rgba[(y * w + x) * 4 + 3] > 128 && rgba[(y * w + x) * 4] < 128);
        let rows: Vec<usize> = (0..rgba.len() / 4 / w).filter(|&y| inked(y)).collect();
        let tall = (rows.last().unwrap() - rows.first().unwrap()) as f32 / 2.0;
        assert!((19.0..=23.0).contains(&tall), "the title's capitals are {tall} pt");

        let [_, _, tw, th] = rect(&rt, "chat-model-trigger");
        assert_eq!((tw, th), (210.0, 44.0), "the picker's capsule");
        let close = rect(&rt, "chat-close");
        assert_eq!((close[2], close[3]), (44.0, 44.0), "Close");
        let circle = info(&rt, "chat-close");
        assert_eq!(circle.radius, 22.0, "Close isn't round");
        assert!(circle.fill.a < 1.0, "Close isn't glass: {:?}", circle.fill);

        let at = centre_of(&rt, "chat-model-trigger");
        click(&mut rt, at);
        run_out(&mut rt);
        let listbox = info(&rt, "chat-model-content");
        assert_eq!(listbox.backdrop_blur, 20.0, "the listbox's glass doesn't blur");
        let option = rect(
            &rt,
            &format!("chat-model-option-{}", ook_core::ai::ChatModel::luna().key()),
        );
        assert_eq!(option[3], 44.0, "an option's row");
        let group = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("OpenAI"))
            .expect("the provider's name");
        let label = info_in(&rt, "chat-model-content", "option-label-gpt-6-luna");
        close_to(group.rect[0], label.rect[0], "the provider's name on the options' text");
        // A group's name sits 8 below the row before it (and the rows' 2 pt gap).
        let gemini = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("Gemini"))
            .expect("Gemini's name");
        close_to(
            gemini.rect[1] - (option[1] + option[3]),
            10.0,
            "the gap above a group's name",
        );
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        run_out(&mut rt);
    }

    // Full width below 720 (the study's `max-width: 719px`), 672 from it.
    for (window, width) in [(719.0, 719.0), (720.0, 672.0)] {
        rt.set_viewport((window, 600.0), 2.0);
        run_out(&mut rt);
        assert_eq!(rect(&rt, "chat-panel")[2], width, "the panel in a window {window} wide");
    }

    // The phone: the whole width, square, inside the safe area (59 over, 34 under).
    let mut rt = phone_with(keyed(), []);
    let ask_ai = centre_of(&rt, "chrome-ask-ai");
    tap(&mut rt, ask_ai);
    settle(&mut rt);
    run_out(&mut rt);
    let panel = rect(&rt, "chat-panel");
    assert_eq!((panel[0], panel[2]), (0.0, PHONE.0), "narrow: the whole width");
    let [hx, hy, hw, hh] = rect(&rt, "chat-header");
    let [_, ly, _, _] = rect(&rt, "chat-list");
    let [_, cy, _, ch] = rect(&rt, "chat-compose");
    close_to(hx, 16.0, "the phone's leading padding");
    close_to(PHONE.0 - (hx + hw), 16.0, "the phone's trailing padding");
    close_to(hy, 59.0 + 14.0, "the phone's top padding");
    close_to(ly - (hy + hh), 16.0, "the phone's header to messages");
    close_to(PHONE.1 - 34.0 - (cy + ch), 18.0, "the phone's bottom padding");
    let narrow_reset = info(&rt, "chat-reset-label").text_size.expect("Reset's words")[0];
    let ratio = narrow_reset / wide_reset;
    assert!(
        (ratio - 14.0 / 15.0).abs() < 0.02,
        "Reset's words narrow / wide: {ratio}, not 14/15"
    );
    let shot = capture(&mut rt, "book");
    let (paper, _) = Theme::Day.colors();
    assert!(
        near(pixel(&shot, 3.0, (1.0, 1.0)), paper, 3),
        "the phone's panel has a round corner"
    );
}

/// The messages (#318 §8, the study's `#messages`): the reader's on the 10 % accent wash, its
/// corners 18, its text 13 × 16 in; the reply directly on the paper, its text 8 × 2 in; 18
/// between them. The list ends 16 above the composer's row, which sits below it on the paper:
/// scrolled anywhere, no message reaches into the row.
#[test]
fn messages_take_the_study_s_spacing() {
    let script = long_reply(400);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    // Below the list, on the paper (the prototype's column): the list ends 16 above the
    // composer's row, and following the end puts the reply's last line at the list's bottom.
    let reply = rect(&rt, "chat-message-1");
    let list = rect(&rt, "chat-list");
    let [cx, cy, cw, ch] = rect(&rt, "chat-compose");
    close_to(cy - (list[1] + list[3]), 16.0, "the list's end to the composer's row");
    close_to(list[1] + list[3], reply[1] + reply[3], "the end followed");

    // Scrolled up to the top.
    let (x, y) = centre_of(&rt, "chat-list");
    rt.wheel_event(WheelEvent::new(0.0, 100_000.0).at(x, y));
    run_out(&mut rt);
    let you = rect(&rt, "chat-message-0");
    let you_text = rect(&rt, "chat-message-0-text");
    close_to(you_text[0] - you[0], 16.0, "the reader's text, from the side");
    close_to(you_text[1] - you[1], 13.0, "the reader's text, from the top");
    close_to(
        you[1] + you[3] - (you_text[1] + you_text[3]),
        13.0,
        "the reader's text, from the bottom",
    );
    let reply = rect(&rt, "chat-message-1");
    let reply_text = rect(&rt, "chat-message-1-text");
    close_to(reply[1] - (you[1] + you[3]), 18.0, "between the messages");
    close_to(reply_text[0] - reply[0], 2.0, "the reply's text, from the side");
    close_to(reply_text[1] - reply[1], 8.0, "the reply's text, from the top");

    let shot = capture(&mut rt, "book");
    let (paper, _) = Theme::Day.colors();
    let wash = mix(paper, Theme::Day.accent(), 0.1);
    // An 18 pt corner: 4 pt in along its diagonal is past the arc, 7 pt in isn't (a 10 pt one
    // would cover both).
    assert!(
        near(pixel(&shot, 2.0, (you[0] + 4.0, you[1] + 4.0)), paper, 2),
        "the wash's corner isn't 18"
    );
    assert!(
        near(pixel(&shot, 2.0, (you[0] + 7.5, you[1] + 7.5)), wash, 3),
        "the wash's corner is over 18"
    );
    assert!(
        near(pixel(&shot, 2.0, (you[0] + 20.0, you[1] + 1.5)), wash, 3),
        "the reader's wash"
    );
    assert!(
        near(pixel(&shot, 2.0, (reply[0] + 1.0, reply[1] + 1.0)), paper, 2),
        "the reply isn't on the paper"
    );

    // The reply runs on past the list's bottom: none of it reaches into the row's band. Its gaps
    // (above the composer, between the composer and the pills, beside Reset's round end) are
    // paper.
    let composer = rect(&rt, "chat-composer");
    let reset = rect(&rt, "chat-reset");
    let gaps = [
        // Above the composer (shorter than the pills' column), clear of its shadow.
        (cx + composer[2] / 2.0, cy + 2.0),
        (composer[0] + composer[2] + 4.0, cy + ch / 2.0),
        (cx + cw - 1.0, reset[1] + 1.0),
    ];
    for at in gaps {
        assert!(at.1 >= cy && at.1 < cy + ch, "{at:?} is outside the row's band");
        let p = pixel(&shot, 2.0, at);
        assert!(
            near(p, paper, 2),
            "a message shows in the composer's row at {at:?}: {p:?}"
        );
    }
}

/// The composer (#318 §8): glass with corners 20, its text 15 × 17 in, the accent's ring 3 pt out
/// while it has the focus, growing to six lines and no further. In a short window (480 pt or less
/// once the keyboard's room is off it) it's 10 × 14 in and grows to three. Send, the primary
/// action, is ink with paper lettering (#318 §3); off, it's muted halfway to the paper, opaque,
/// and an off Reset mutes its words.
#[test]
fn the_composer_takes_the_study_s_shape() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script]);
    open_chat(&mut rt);
    run_out(&mut rt);
    let composer = info(&rt, "chat-composer");
    assert_eq!(composer.radius, 20.0, "the composer's corners");
    let input = info_in(&rt, "chat-composer", "input");
    close_to(
        input.rect[0] - composer.rect[0],
        17.0,
        "the composer's text, from the side",
    );
    close_to(
        input.rect[1] - composer.rect[1],
        15.0,
        "the composer's text, from the top",
    );
    // Focused on open (the Mac), with no ring: the app put the focus there, not the keys (#351).
    let [x, y, w, _] = composer.rect;
    let shot = capture(&mut rt, "book");
    let ring = pixel(&shot, 2.0, (x + w / 2.0, y - 4.0));
    assert!(
        !near(ring, Theme::Day.accent(), 80),
        "a ring above the composer as the chat opens: {ring:?}"
    );
    // Out and back by the keys: its ring, 2 pt in the accent with a 3 pt gap, above its top.
    tab_out_and_back(&mut rt);
    let shot = capture(&mut rt, "book");
    let ring = pixel(&shot, 2.0, (x + w / 2.0, y - 4.0));
    assert!(
        near(ring, Theme::Day.accent(), 40),
        "no ring above the composer: {ring:?}"
    );
    let gap = pixel(&shot, 2.0, (x + w / 2.0, y - 1.5));
    assert!(
        !near(gap, Theme::Day.accent(), 80),
        "the ring sits on the composer: {gap:?}"
    );

    // Send, the primary action, is ink with paper lettering (#318 §3). Off (a blank draft) it's
    // muted halfway to the paper, opaque, and off Reset (an empty chat) mutes only its words.
    blur(&mut rt);
    let (paper, ink) = Theme::Day.colors();
    let send = rect(&rt, "chat-send");
    let shot = capture(&mut rt, "book");
    let off = pixel(&shot, 2.0, (send[0] + 8.0, send[1] + send[3] / 2.0));
    assert!(near(off, mix(ink, paper, 0.5), 2), "an off Send is {off:?}");
    let reset = info(&rt, "chat-reset");
    assert_eq!(reset.opacity, 1.0, "an off Reset fades its glass");
    // Its words' darkest pixel, as drawn on its glass.
    let [rx, ry, rw, rh] = rect(&rt, "chat-reset");
    let mut muted = 255;
    let mut y = ry + 4.0;
    while y < ry + rh - 4.0 {
        let mut x = rx + 12.0;
        while x < rx + rw - 12.0 {
            muted = muted.min(pixel(&shot, 2.0, (x, y))[0]);
            x += 0.5;
        }
        y += 0.5;
    }
    assert!(
        muted > ink[0] + 60,
        "an off Reset's words are {muted}, the ink's {}",
        ink[0]
    );

    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    rt.key(KeyEvent {
        key: Key::Text("Why?".to_owned()),
        mods: Mods::default(),
    });
    blur(&mut rt);
    let shot = capture(&mut rt, "book");
    let on = pixel(&shot, 2.0, (send[0] + 8.0, send[1] + send[3] / 2.0));
    assert!(near(on, ink, 3), "Send is {on:?}, not the ink");

    let at = centre_of(&rt, "chat-composer");
    click(&mut rt, at);
    let height = |rt: &Rt| rect(rt, "chat-composer")[3];
    let line = 16.0 * 1.4;
    let empty = height(&rt);

    // Short only once the keyboard is up: 600 tall, 380 left above a 220 pt keyboard.
    rt.set_keyboard_inset(220.0);
    run_out(&mut rt);
    let composer = info(&rt, "chat-composer");
    let input = info_in(&rt, "chat-composer", "input");
    close_to(
        input.rect[1] - composer.rect[1],
        10.0,
        "the composer above a keyboard, from the top",
    );
    rt.set_keyboard_inset(0.0);
    run_out(&mut rt);

    // A short window: a wide Mac window 460 pt tall.
    rt.set_viewport((800.0, 460.0), 2.0);
    run_out(&mut rt);
    let composer = info(&rt, "chat-composer");
    let input = info_in(&rt, "chat-composer", "input");
    close_to(
        input.rect[0] - composer.rect[0],
        14.0,
        "a short window's composer text, from the side",
    );
    close_to(
        input.rect[1] - composer.rect[1],
        10.0,
        "a short window's composer text, from the top",
    );
    type_lines(&mut rt, 10);
    close_to(
        height(&rt),
        3.0 * line + 20.0,
        "a short window's composer, at its tallest",
    );

    rt.set_viewport((800.0, 600.0), 2.0);
    run_out(&mut rt);
    let full = height(&rt);
    assert!(
        (full - empty - 4.0 * line).abs() < 1.5,
        "ten lines grew it {} from two lines' height, not four lines' {}",
        full - empty,
        4.0 * line
    );
}

/// The primary pill's hover wash (#325, #346): under the pointer an enabled Send (and Settings'
/// Save, built by the same `primary_pill`) lightens its ink fill by 14 % of the paper; away from it
/// it's the plain ink. Drawn, so it's a pixel; removing the wash leaves the two the same.
#[test]
fn send_washes_toward_the_paper_under_the_pointer() {
    let script = plain();
    let mut rt = mac_with(keyed(), [script]);
    open_chat(&mut rt);
    run_out(&mut rt);
    let at = centre_of(&rt, "chat-composer");
    click(&mut rt, at);
    rt.key(KeyEvent {
        key: Key::Text("Why?".to_owned()),
        mods: Mods::default(),
    });
    blur(&mut rt);
    let (paper, ink) = Theme::Day.colors();
    let [x, y, _, h] = rect(&rt, "chat-send");
    // Left of the label, on the plain fill.
    let probe = (x + 8.0, y + h / 2.0);
    let shot = capture(&mut rt, "book");
    let away = pixel(&shot, 2.0, probe);
    assert!(
        near(away, ink, 3),
        "Send away from the pointer is {away:?}, not the ink"
    );

    rt.pointer_move(probe.0, probe.1);
    run_out(&mut rt);
    let shot = capture(&mut rt, "book");
    let over = pixel(&shot, 2.0, probe);
    assert!(
        near(over, mix(ink, paper, 0.14), 3),
        "Send under the pointer is {over:?}, not the ink washed 14 % toward the paper"
    );
}

/// Types `n` lines into the focused composer, Shift+Return between them.
fn type_lines(rt: &mut Rt, n: usize) {
    for i in 0..n {
        if i > 0 {
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    shift: true,
                    ..Mods::default()
                },
            });
        }
        rt.key(KeyEvent {
            key: Key::Text(format!("line {i}")),
            mods: Mods::default(),
        });
    }
    run_out(rt);
}

/// The composer's row's glass is the flat composite (decision 5 on #318, amended for the chat on
/// #344): the tint, rim and shadows over the paper, no blur, at rest and while a reply streams;
/// nothing in the panel blurs but the picker's listbox, which is off meanwhile, and looks it
/// (#318 §3: muted to half). Reduce Transparency on it: `preferences::the_book_s_and_chat_s_…`.
#[test]
fn the_composer_s_row_is_flat_glass_and_only_the_listbox_blurs() {
    let script = long_reply(500);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count to five hundred");
    script.release(400);
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    let blurred = |rt: &Rt| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| e.backdrop_blur > 0.0)
            .map(|e| e.path)
            .collect()
    };
    assert!(
        blurred(&rt).is_empty(),
        "a blur while the reply streams: {:?}",
        blurred(&rt)
    );
    assert_eq!(
        info(&rt, "chat-model-trigger").opacity,
        0.5,
        "the picker isn't muted while off"
    );

    script.release_all();
    testing::take_reply(&mut rt, &script);
    run_out(&mut rt);
    assert_eq!(info(&rt, "chat-model-trigger").opacity, 1.0, "the picker's still muted");
    assert!(blurred(&rt).is_empty(), "a blur at rest: {:?}", blurred(&rt));
    // The tint over the paper, drawn (Day: white at 61 %), past the composer's corner and clear
    // of its placeholder.
    let [x, y, w, h] = rect(&rt, "chat-composer");
    assert!(
        info(&rt, "chat-composer").fill.a < 1.0,
        "the composer's glass is opaque"
    );
    let shot = capture(&mut rt, "book");
    let (paper, _) = Theme::Day.colors();
    let glass = pixel(&shot, 2.0, (x + w - 30.0, y + h / 2.0));
    let tint = mix(paper, [0xff; 3], 0x9c as f32 / 255.0);
    assert!(
        near(glass, tint, 2),
        "the composer is {glass:?}, not the tint over the paper {tint:?}"
    );

    let at = centre_of(&rt, "chat-model-trigger");
    click(&mut rt, at);
    run_out(&mut rt);
    let listbox = info(&rt, "chat-model-content");
    assert_eq!(blurred(&rt), [listbox.path], "the picker's listbox is the one blur");
}
