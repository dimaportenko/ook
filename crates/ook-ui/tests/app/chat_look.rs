//! The chat panel restyled (#325, spec #318 §8): its geometry and padding (the study's `#chat`),
//! the messages' and the composer's shapes, and its glass, a real blur of the messages scrolled
//! under the composer's row that never runs, or shows anything through, while a reply streams.
//! What's asserted is drawn: the laid-out boxes, the pixels, and Rune's presented blur.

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
/// between its header, messages and composer; its leading corners round 26, a rim in Night and a
/// long drop over the scrim. On the phone it fills the width, square, padded 14, 16 and 18 inside
/// the safe area.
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
    // Its drop darkens the scrim beside it.
    let beside = pixel(&shot, 2.0, (panel[0] - 3.0, 10.0));
    let away = pixel(&shot, 2.0, (20.0, 10.0));
    assert!(
        (0..3).all(|c| beside[c] + 3 <= away[c]),
        "no drop beside the panel: {beside:?} against {away:?}"
    );

    // Full width below 720 (the study's `max-width: 719px`), 672 from it.
    for (window, width) in [(719.0, 719.0), (720.0, 672.0)] {
        rt.set_viewport((window, 600.0), 2.0);
        run_out(&mut rt);
        assert_eq!(rect(&rt, "chat-panel")[2], width, "the panel in a window {window} wide");
    }

    // Night: the rim on the paper (the study's `dialog` edge, #ffffff30).
    let mut rt = settled_mac(Theme::Night);
    let shot = capture(&mut rt, "book");
    let (paper, _) = Theme::Night.colors();
    let edge = pixel(&shot, 2.0, (panel[0] + 0.25, 300.0));
    assert!(
        (0..3).all(|c| edge[c] >= paper[c] + 20),
        "no rim at the panel's edge: {edge:?} on {paper:?}"
    );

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
    let shot = capture(&mut rt, "book");
    let (paper, _) = Theme::Day.colors();
    assert!(
        near(pixel(&shot, 3.0, (1.0, 1.0)), paper, 3),
        "the phone's panel has a round corner"
    );
}

/// The header (#318 §3, §8): the title is the study's 29 pt dialog heading in the UI face; the
/// model picker is the shared reading controls' 44 pt capsule (#318 §6), its listbox glass over
/// the messages, blurring them, each provider's name on the options' text line; Close a 44 pt
/// circle of glass.
#[test]
fn the_header_is_the_title_the_shared_picker_and_close() {
    let mut rt = settled_mac(Theme::Day);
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
}

/// The messages (#318 §8, the study's `#messages`): the reader's on the 10 % accent wash, its
/// corners 18, its text 13 × 16 in; the reply directly on the paper, its text 8 × 2 in; 18
/// between them; and at the end of the list, 16 between the last message and the composer's row,
/// which floats over the list.
#[test]
fn messages_take_the_study_s_spacing() {
    let mut rt = settled_mac(Theme::Day);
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

    // A reply longer than the list, at its end: 16 between it and the composer's row, which
    // floats over the list. Scrolled up, the list shows under the row but not below its ends.
    let script = long_reply(400);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count");
    script.release_all();
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    let reply = rect(&rt, "chat-message-1");
    let compose = rect(&rt, "chat-compose");
    let list = rect(&rt, "chat-list");
    close_to(
        compose[1] - (reply[1] + reply[3]),
        16.0,
        "the end of the reply to the composer",
    );
    assert!(
        list[1] + list[3] > compose[1] + 24.0,
        "the list ends above the composer's row"
    );
    close_to(
        compose[1] + compose[3] - (list[1] + list[3]),
        22.0,
        "the list's end above the row's",
    );
}

/// The composer (#318 §8): glass with corners 20, its text 15 × 17 in, the accent's ring 3 pt out
/// while it has the focus, growing to six lines and no further. In a short window (the keyboard's
/// room off it, 480 pt or less) it's 10 × 14 in and grows to three.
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
    // Focused on open (the Mac): its ring, 2 pt in the accent with a 3 pt gap, above its top.
    let [x, y, w, _] = composer.rect;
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

    let height = |rt: &Rt| rect(rt, "chat-composer")[3];
    let line = 16.0 * 1.4;
    let empty = height(&rt);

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

/// Send, the primary action, is ink with paper lettering (#318 §3). Off (a blank draft) it's muted
/// halfway to the paper, opaque, and off Reset (an empty chat) mutes only its words: the messages
/// under the composer's row never show through a control.
#[test]
fn send_is_ink_and_off_controls_stay_opaque() {
    let mut rt = mac_with(keyed(), []);
    open_chat(&mut rt);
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
}

/// The composer's row's glass (decision 5 on #318): a real blur of a reply the reader scrolled up
/// under it, once it settled; while a reply streams, none, anywhere (no blur runs in a streaming
/// frame), and its glass is opaque: the words under it don't show, sharp or blurred.
#[test]
fn the_composer_s_glass_blurs_a_settled_reply_but_never_a_streaming_one() {
    let script = long_reply(500);
    let mut rt = mac_with(keyed(), [script.clone()]);
    open_chat(&mut rt);
    ask(&mut rt, "Count to five hundred");
    script.release(400);
    testing::take_reply(&mut rt, &script);
    blur(&mut rt);
    let (x, y) = centre_of(&rt, "chat-list");
    rt.wheel_event(WheelEvent::new(0.0, 150.0).at(x, y));
    run_out(&mut rt);

    let composer = rect(&rt, "chat-composer");
    let reply = rect(&rt, "chat-reply");
    assert!(
        reply[1] < composer[1] && reply[1] + reply[3] > composer[1] + composer[3],
        "the streaming reply isn't under the composer: {reply:?}, {composer:?}"
    );
    let blurred: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.backdrop_blur > 0.0)
        .map(|e| e.path)
        .collect();
    assert!(blurred.is_empty(), "a blur while the reply streams: {blurred:?}");
    assert_eq!(
        info(&rt, "chat-composer").fill.a,
        1.0,
        "the composer's see-through while streaming"
    );
    // The picker's off meanwhile, and looks it (#318 §3: muted to half).
    assert_eq!(
        info(&rt, "chat-model-trigger").opacity,
        0.5,
        "the picker isn't muted while off"
    );
    let streaming = spread(&mut rt, composer);
    assert!(
        streaming <= 1,
        "the streaming reply shows through the composer: {streaming}"
    );

    script.release_all();
    testing::take_reply(&mut rt, &script);
    run_out(&mut rt);
    let composer = rect(&rt, "chat-composer");
    let reply = rect(&rt, "chat-message-1");
    assert!(
        reply[1] < composer[1] && reply[1] + reply[3] > composer[1] + composer[3],
        "the reply isn't under the composer once it settled"
    );
    assert_eq!(info(&rt, "chat-model-trigger").opacity, 1.0, "the picker's still muted");
    let glass = info(&rt, "chat-composer");
    assert_eq!(glass.backdrop_blur, 20.0, "the composer doesn't blur the settled reply");
    assert!(glass.fill.a < 1.0, "the composer's glass is opaque at rest");
    let settled = spread(&mut rt, composer);
    assert!(
        settled > 3,
        "nothing of the reply shows in the composer's glass: {settled}"
    );
}

/// How much the colour varies across the composer's empty right-hand part (clear of its
/// placeholder, its rim and its corners): the largest difference of any channel, as drawn.
fn spread(rt: &mut Rt, [x, y, w, h]: [f32; 4]) -> u8 {
    let shot = capture(rt, "chat-body");
    let [bx, by, _, _] = rect(rt, "chat-body");
    let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
    let mut py = y + 10.0;
    while py < y + h - 10.0 {
        let mut px = x + w * 0.6;
        while px < x + w - 24.0 {
            let p = pixel(&shot, 2.0, (px - bx, py - by));
            for c in 0..3 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
            px += 1.0;
        }
        py += 1.0;
    }
    (0..3).map(|c| hi[c] - lo[c]).max().unwrap_or(0)
}

/// Reduce Transparency turned on with the chat open (#318 §2): the composer's glass is opaque and
/// blurs nothing, Close's too, and nothing moves or loses the focus; turned off, it blurs again.
#[test]
fn reduce_transparency_with_the_chat_open() {
    let mut rt = settled_mac(Theme::Sepia);
    let composer = centre_of(&rt, "chat-composer");
    click(&mut rt, composer);
    run_out(&mut rt);
    let keys = [
        "chat-header",
        "chat-model-trigger",
        "chat-close",
        "chat-composer",
        "chat-reset",
        "chat-send",
    ];
    let bounds = keys.map(|k| rect(&rt, k));
    let focus = rt.presented_focus_key().map(str::to_owned);
    let close = |rt: &Rt| info(rt, "chat-close");
    assert_eq!(info(&rt, "chat-composer").backdrop_blur, 20.0);
    assert!(close(&rt).fill.a < 1.0);

    rt.set_system_reduced_transparency(true);
    settle(&mut rt);
    run_out(&mut rt);
    let solid = info(&rt, "chat-composer");
    assert_eq!(solid.backdrop_blur, 0.0, "the composer still blurs");
    assert_eq!(solid.fill.a, 1.0, "the composer isn't opaque");
    assert_eq!(close(&rt).fill.a, 1.0, "Close isn't opaque");
    assert_eq!(keys.map(|k| rect(&rt, k)), bounds, "the bounds moved");
    assert_eq!(rt.presented_focus_key().map(str::to_owned), focus, "the focus moved");

    rt.set_system_reduced_transparency(false);
    settle(&mut rt);
    run_out(&mut rt);
    assert_eq!(
        info(&rt, "chat-composer").backdrop_blur,
        20.0,
        "the blur didn't come back"
    );
}

/// The composer's glass blurs the messages on every frame it's drawn, from the press on Ask AI:
/// nothing that holds it is below full opacity, fading or not (#333: Rune's Backdrop Root would
/// make it sample only that layer, its thin fill over sharp text).
#[test]
fn nothing_holding_the_composer_s_glass_fades() {
    let mut rt = mac_with(keyed(), []);
    let (x, y) = centre_of(&rt, "chrome-ask-ai");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let mut drawn = 0;
    for frame in 0..60 {
        rt.frame(1.0 / 60.0);
        let elements = rt.elements();
        let Some(glass) = elements.iter().find(|e| e.key.as_deref() == Some("chat-composer")) else {
            continue;
        };
        drawn += 1;
        assert_eq!(glass.backdrop_blur, 20.0, "frame {frame}: no blur");
        let faded: Vec<_> = elements
            .iter()
            .filter(|e| e.path != glass.path && glass.path.starts_with(&format!("{}/", e.path)))
            .filter(|e| e.opacity < 1.0)
            .map(|e| (e.path.clone(), e.opacity))
            .collect();
        assert!(faded.is_empty(), "frame {frame}: an ancestor fades: {faded:?}");
    }
    assert!(drawn > 0, "the composer never showed");
}
