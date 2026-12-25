//! A book nested too deeply in every way at once (#427): the app stays up through its import, the
//! next launch, opening it and counting it, and the rest of the book reads.

use ook_testkit::{SmallBook, nested, survives};
use ook_ui::Status;
use ook_ui::testing::{self, TestLibrary, settle};

const PHONE: (f32, f32) = (390.0, 844.0);

fn deep_book() -> Vec<u8> {
    let patterns: String = (0..3_000)
        .map(|i| {
            format!(
                r##"<pattern id="p{i}" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="9" height="9" fill="url(#p{})"/></pattern>"##,
                i + 1
            )
        })
        .collect();
    let point = r#"<navPoint><navLabel><text>One</text></navLabel><content src="c0.xhtml"/>"#;
    SmallBook {
        nav_points: nested(point, "</navPoint>", 50_000, ""),
        chapters: vec![
            "<p>first</p>".into(),
            nested("<div>", "</div>", 5_000, "<p>in the deep</p>"),
            "<p>last</p>".into(),
        ],
        cover: format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="60">{patterns}<rect width="40" height="60" fill="url(#p0)"/></svg>"##
        ),
        ..SmallBook::default()
    }
    .build()
}

#[test]
fn a_deep_book_never_closes_the_app() {
    survives("nesting::a_deep_book_never_closes_the_app", 8 << 20, || {
        let library = TestLibrary::new();
        let id = library.seed("deep", &deep_book());
        // A launch: the library decodes the cover, and shows its placeholder.
        let mut rt = testing::headless(testing::counting(library.services()), PHONE, 2.0);
        settle(&mut rt);
        assert!(rt.presented(&format!("cover-{id}-title")).is_some(), "the placeholder");

        let ([x, y, w, h], _) = rt.presented(&format!("cover-{id}")).unwrap();
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.touch(1, rune::TouchPhase::Started, x, y, 0.0);
        rt.frame(0.05);
        rt.touch(1, rune::TouchPhase::Ended, x, y, 0.05);
        settle(&mut rt);
        assert!(matches!(rt.state.book().unwrap().status(), Status::Ready));
        testing::count_book(&mut rt);
        let mut seen = Vec::new();
        for _ in 0..3 {
            let tree = rt.accessibility_json().to_string();
            seen.extend(
                ["first", "in the deep", "last"]
                    .into_iter()
                    .filter(|t| tree.contains(t)),
            );
            rt.key(rune::KeyEvent {
                key: rune::Key::Right,
                mods: rune::Mods::default(),
            });
            settle(&mut rt);
        }
        assert_eq!(seen, ["first", "in the deep", "last"]);
    });
}
