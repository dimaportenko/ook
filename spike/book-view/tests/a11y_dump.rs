//! PROTOTYPE (ook #23): dump the AccessKit tree of the book view, headless.
use book_view::State;
use rune::{App, Env, Runtime};

fn runtime() -> Runtime<State> {
    let mut rt = App::new(book_view::spec(book_view::desktop_state)).headless_runtime((600.0, 860.0), Env::new(false, 2.0));
    rt.frame(0.0);
    rt
}

#[test]
fn dump_page0_tree() {
    let mut rt = runtime();
    let j = rt.accessibility_json();
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../voiceover/tree-after.json"), j.to_string()).unwrap();
    eprintln!("{}", &j.to_string()[..j.to_string().len().min(3000)]);
}

#[test]
fn raw_tree_roles() {
    let mut rt = runtime();
    let t = rt.accessibility_tree();
    let mut runs = 0;
    for (id, n) in t.nodes.iter() {
        let r = n.role();
        if r == accesskit::Role::TextRun {
            runs += 1;
            if runs <= 3 {
                eprintln!("run {id:?} value={:?} words={:?} bounds={:?} actions? sel={}", n.value(), n.word_starts(), n.bounds(), n.supports_action(accesskit::Action::SetTextSelection));
            }
        } else {
            eprintln!("{id:?} {r:?} key={:?} label={:?} children={} bounds={:?} hidden={} scrollR={} ", n.author_id(), n.label().map(|s| s.chars().take(40).collect::<String>()), n.children().len(), n.bounds(), n.is_hidden(), n.supports_action(accesskit::Action::ScrollRight));
        }
    }
    eprintln!("TextRuns: {runs}; focus {:?}", t.focus);
}

/// The "Next page" custom action (VoiceOver Actions rotor) turns, re-labels the document and
/// leaves only the new page in the tree.
#[test]
fn next_page_custom_action_turns() {
    let mut rt = runtime();
    let t = rt.accessibility_tree();
    let doc = t.nodes.iter().find(|(_, n)| n.author_id() == Some("page-0")).unwrap().1.clone();
    let id = doc.custom_actions().iter().find(|a| a.description == "Next page").unwrap().id;
    assert!(rt.accessibility_action("page-0", accesskit::Action::CustomAction, Some(accesskit::ActionData::CustomAction(id))));
    for _ in 0..60 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.state.page, 1);
    let t = rt.accessibility_tree();
    let docs: Vec<_> = t.nodes.iter().filter(|(_, n)| n.role() == accesskit::Role::Document).map(|(_, n)| n.label().unwrap_or_default().to_owned()).collect();
    let status: Vec<_> = t.nodes.iter().filter(|(_, n)| n.role() == accesskit::Role::Status).map(|(_, n)| (n.value().map(str::to_owned), n.label().map(str::to_owned))).collect();
    eprintln!("after turn: documents={docs:?} status={status:?} focus={:?}", t.focus);
    assert_eq!(docs, vec!["Page 2 of 37".to_string()]);
}

/// VoiceOver's text selection (AXSelectedTextRange → SetTextSelection) over a TextRun.
#[test]
fn set_text_selection_on_a_run_selects() {
    let mut rt = runtime();
    let t = rt.accessibility_tree();
    let (pid, _) = t.nodes.iter().find(|(_, n)| n.author_id() == Some("text-0-1")).unwrap();
    let para = &t.nodes.iter().find(|(id, _)| id == pid).unwrap().1;
    let run = para.children()[0];
    let runn = &t.nodes.iter().find(|(id, _)| *id == run).unwrap().1;
    eprintln!("run supports SetTextSelection: {} ; para supports: {}", runn.supports_action(accesskit::Action::SetTextSelection), para.supports_action(accesskit::Action::SetTextSelection));
    let sel = accesskit::TextSelection {
        anchor: accesskit::TextPosition { node: run, character_index: 2 },
        focus: accesskit::TextPosition { node: run, character_index: 12 },
    };
    let host = if std::env::var("OOK_NO_CARET").is_err() { "page-0" } else { "text-0-1" };
    let ok = rt.accessibility_action(host, accesskit::Action::SetTextSelection, Some(accesskit::ActionData::SetTextSelection(sel)));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    eprintln!("SetTextSelection accepted={ok} selected={:?} rune={:?}", rt.state.selected, rt.selected_text());
}
