//! PROTOTYPE (ook #23): call the NSAccessibility protocol on our own window's content view, on
//! the main thread, the way VoiceOver's queries arrive. Run with `OOK_AXPROBE=1`.
#![allow(unsafe_code)]
use objc2::runtime::{AnyObject, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::{NSRange, NSRect, NSString};

unsafe fn responds(o: *mut AnyObject, s: Sel) -> bool { unsafe { msg_send![o, respondsToSelector: s] } }
unsafe fn desc(o: *mut AnyObject) -> String {
    if o.is_null() { return "-".into(); }
    let d: *mut NSString = unsafe { msg_send![o, description] };
    let s = unsafe { (*d).to_string() }.replace('\n', "⏎");
    if s.chars().count() > 70 { format!("{}…", s.chars().take(70).collect::<String>()) } else { s }
}
unsafe fn obj(o: *mut AnyObject, s: Sel) -> *mut AnyObject {
    if unsafe { responds(o, s) } { unsafe { msg_send![o, performSelector: s] } } else { std::ptr::null_mut() }
}

pub fn content_view() -> *mut AnyObject {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let wins: *mut AnyObject = msg_send![app, windows];
        let n: usize = msg_send![wins, count];
        if n == 0 { return std::ptr::null_mut(); }
        let w: *mut AnyObject = msg_send![wins, objectAtIndex: 0usize];
        msg_send![w, contentView]
    }
}

pub fn dump(label: &str) -> String {
    let mut out = format!("== {label} ==\n");
    let v = content_view();
    if v.is_null() { out.push_str("no window\n"); return out; }
    unsafe { walk(v, 0, &mut out) };
    out
}

unsafe fn walk(e: *mut AnyObject, d: usize, out: &mut String) {
    unsafe {
        let pad = "  ".repeat(d);
        let role = desc(obj(e, sel!(accessibilityRole)));
        let sub = desc(obj(e, sel!(accessibilitySubrole)));
        let label = desc(obj(e, sel!(accessibilityLabel)));
        let title = desc(obj(e, sel!(accessibilityTitle)));
        let value = desc(obj(e, sel!(accessibilityValue)));
        let ident = desc(obj(e, sel!(accessibilityIdentifier)));
        let frame: NSRect = if responds(e, sel!(accessibilityFrame)) { msg_send![e, accessibilityFrame] } else { NSRect::ZERO };
        let nchars: isize = if responds(e, sel!(accessibilityNumberOfCharacters)) { msg_send![e, accessibilityNumberOfCharacters] } else { -1 };
        out.push_str(&format!(
            "{pad}{role} sub={sub} id={ident} label={label} title={title} value={value} chars={nchars} frame=({:.0},{:.0},{:.0},{:.0})\n",
            frame.origin.x, frame.origin.y, frame.size.width, frame.size.height
        ));
        let ca = obj(e, sel!(accessibilityCustomActions));
        if !ca.is_null() {
            let n: usize = msg_send![ca, count];
            for i in 0..n {
                let a: *mut AnyObject = msg_send![ca, objectAtIndex: i];
                let name: *mut AnyObject = msg_send![a, name];
                out.push_str(&format!("{pad}  customAction: {}\n", desc(name)));
            }
        }
        if nchars > 0 && responds(e, sel!(accessibilityStringForRange:)) {
            let r = NSRange::new(0, (nchars as usize).min(48));
            let s: *mut AnyObject = msg_send![e, accessibilityStringForRange: r];
            let line30: isize = if responds(e, sel!(accessibilityLineForIndex:)) { msg_send![e, accessibilityLineForIndex: 30isize] } else { -1 };
            let rl1: NSRange = if responds(e, sel!(accessibilityRangeForLine:)) { msg_send![e, accessibilityRangeForLine: 1isize] } else { NSRange::new(0, 0) };
            let fr: NSRect = if responds(e, sel!(accessibilityFrameForRange:)) { msg_send![e, accessibilityFrameForRange: NSRange::new(0, 5)] } else { NSRect::ZERO };
            let sel_r: NSRange = if responds(e, sel!(accessibilitySelectedTextRange)) { msg_send![e, accessibilitySelectedTextRange] } else { NSRange::new(0, 0) };
            out.push_str(&format!(
                "{pad}  text: string[0..48]={} lineForIndex(30)={line30} rangeForLine(1)={:?} frameForRange(0,5)=({:.0},{:.0},{:.0},{:.0}) selectedRange={:?}\n",
                desc(s), (rl1.location, rl1.length), fr.origin.x, fr.origin.y, fr.size.width, fr.size.height, (sel_r.location, sel_r.length)
            ));
        }
        let kids = obj(e, sel!(accessibilityChildren));
        if !kids.is_null() {
            let n: usize = msg_send![kids, count];
            for i in 0..n {
                let c: *mut AnyObject = msg_send![kids, objectAtIndex: i];
                walk(c, d + 1, out);
            }
        }
    }
}
