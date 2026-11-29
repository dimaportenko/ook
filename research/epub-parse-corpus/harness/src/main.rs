//! Throwaway harness for ticket #14.
//! Usage: harness <dir-with-epubs>
//! Never writes anything extracted from the EPUBs to disk; reads zip entries in memory only.

use cssparser::{Parser, Token};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;

#[derive(Default)]
struct Agg {
    c: BTreeMap<String, u64>,
    ex: BTreeMap<String, Vec<String>>,
}
impl Agg {
    fn inc(&mut self, k: &str) {
        *self.c.entry(k.to_string()).or_default() += 1;
    }
    fn add(&mut self, k: &str, n: u64) {
        *self.c.entry(k.to_string()).or_default() += n;
    }
    fn ex(&mut self, k: &str, v: String) {
        let e = self.ex.entry(k.to_string()).or_default();
        if e.len() < 6 && !e.contains(&v) {
            e.push(v);
        }
    }
}

// ---------- allowlist (issue #9) ----------
fn allowed(n: &str) -> bool {
    if matches!(n, "border-radius" | "border-image" | "border-spacing" | "border-collapse") {
        return false;
    }
    const EXACT: &[&str] = &[
        "font-style", "font-weight", "font-feature-settings", "font", "font-size",
        "text-decoration", "vertical-align", "text-transform", "letter-spacing", "word-spacing",
        "white-space", "display", "text-align", "text-align-last", "text-indent",
        "list-style-type", "list-style", "hyphens", "-epub-hyphens", "-webkit-hyphens",
        "orphans", "widows", "direction",
    ];
    EXACT.contains(&n)
        || n.starts_with("font-variant")
        || n.starts_with("margin")
        || n.starts_with("padding")
        || n.starts_with("border")
        || n.starts_with("page-break-")
        || n.starts_with("break-")
}

// ---------- entity pre-pass ----------
fn entity_table() -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::new();
    for e in entities::ENTITIES.iter() {
        if e.entity.starts_with('&') && e.entity.ends_with(';') {
            m.insert(&e.entity[1..e.entity.len() - 1], e.characters);
        }
    }
    m
}

fn prepass(s: &str, t: &HashMap<&str, &str>) -> (String, usize) {
    let mut out = String::with_capacity(s.len());
    let mut n = 0;
    let b = s.as_bytes();
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(rel) = s[i + 1..].bytes().take(40).position(|c| c == b';') {
                let name = &s[i + 1..i + 1 + rel];
                if !name.starts_with('#')
                    && !matches!(name, "amp" | "lt" | "gt" | "quot" | "apos")
                    && let Some(chars) = t.get(name)
                {
                    out.push_str(&s[last..i]);
                    for ch in chars.chars() {
                        out.push_str(&format!("&#x{:X};", ch as u32));
                    }
                    n += 1;
                    i += rel + 2;
                    last = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[last..]);
    (out, n)
}

// ---------- reference CSS parse via cssparser ----------
#[derive(Debug, Clone)]
struct RefRule {
    ctx: String, // "" top level, "media:<q>", "supports", ...
    selectors: Vec<String>,
    body: String,
    decls: Vec<(String, String)>, // lowercased name, raw value (incl !important)
}
#[derive(Default)]
struct RefSheet {
    rules: Vec<RefRule>,
    at: Vec<(String, String)>, // (name, prelude)
}

fn strip_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(j) => rest = &rest[i + 2 + j + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn split_commas(s: &str) -> Vec<String> {
    let s = &strip_comments(s);
    let mut out = vec![];
    let (mut depth, mut cur) = (0i32, String::new());
    for ch in s.chars() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn parse_decls<'i>(p: &mut Parser<'i>) -> Vec<(String, String)> {
    let mut v = vec![];
    loop {
        let name = loop {
            match p.next() {
                Ok(Token::Ident(n)) => break Some(n.to_ascii_lowercase()),
                Ok(Token::Semicolon) => continue,
                Ok(_) => {
                    // garbage: skip to next semicolon
                    while let Ok(t) = p.next() {
                        if matches!(t, Token::Semicolon) {
                            break;
                        }
                    }
                }
                Err(_) => break None,
            }
        };
        let Some(name) = name else { break };
        if !matches!(p.next(), Ok(Token::Colon)) {
            while let Ok(t) = p.next() {
                if matches!(t, Token::Semicolon) {
                    break;
                }
            }
            continue;
        }
        let vs = p.position();
        loop {
            match p.next() {
                Ok(Token::Semicolon) | Err(_) => break,
                _ => {}
            }
        }
        let val = p.slice_from(vs).trim().trim_end_matches(';').trim().to_string();
        v.push((name, val));
    }
    v
}

fn walk<'i>(p: &mut Parser<'i>, ctx: &str, out: &mut RefSheet) {
    loop {
        let start = p.position();
        let tok = match p.next() {
            Ok(t) => t.clone(),
            Err(_) => break,
        };
        match tok {
            Token::CDO | Token::CDC | Token::Semicolon => continue,
            Token::AtKeyword(name) => {
                let name = name.to_ascii_lowercase();
                let ps = p.position();
                let mut block = false;
                loop {
                    match p.next_including_whitespace() {
                        Ok(Token::CurlyBracketBlock) => {
                            block = true;
                            break;
                        }
                        Ok(Token::Semicolon) | Err(_) => break,
                        _ => {}
                    }
                }
                let prelude = p.slice_from(ps).trim().trim_end_matches(['{', ';']).trim().to_string();
                out.at.push((name.clone(), prelude.clone()));
                if block && matches!(name.as_str(), "media" | "supports" | "document" | "-moz-document") {
                    let nctx = if name == "media" {
                        format!("media:{}", prelude.to_lowercase())
                    } else {
                        name.clone()
                    };
                    let _ = p.parse_nested_block(|p2| {
                        walk(p2, &nctx, out);
                        Ok::<_, cssparser::ParseError<()>>(())
                    });
                } else if block {
                    // consume the skipped block now so the next rule's start position is right
                    let _ = p.parse_nested_block(|p2| {
                        while p2.next().is_ok() {}
                        Ok::<_, cssparser::ParseError<()>>(())
                    });
                }
            }
            _ => {
                let mut block = false;
                loop {
                    match p.next_including_whitespace() {
                        Ok(Token::CurlyBracketBlock) => {
                            block = true;
                            break;
                        }
                        Err(_) => break,
                        _ => {}
                    }
                }
                if !block {
                    break;
                }
                let prelude = p.slice_from(start).trim().trim_end_matches('{').trim().to_string();
                let mut body = String::new();
                let mut decls = vec![];
                let _ = p.parse_nested_block(|p2| {
                    let s = p2.position();
                    // first pass: capture body text
                    while p2.next_including_whitespace_and_comments().is_ok() {}
                    body = p2.slice_from(s).to_string();
                    Ok::<_, cssparser::ParseError<()>>(())
                });
                // second parse for declarations on the captured body
                {
                    let mut p3 = Parser::new(&body);
                    decls.extend(parse_decls(&mut p3));
                }
                out.rules.push(RefRule {
                    ctx: ctx.to_string(),
                    selectors: split_commas(&prelude),
                    body,
                    decls,
                });
            }
        }
    }
}

fn ref_parse(text: &str) -> RefSheet {
    let mut p = Parser::new(text);
    let mut out = RefSheet::default();
    walk(&mut p, "", &mut out);
    out
}

// ---------- selector features ----------
fn sel_features(sel: &str) -> Vec<&'static str> {
    let s = sel.to_lowercase();
    let mut f = vec![];
    let chk = |f: &mut Vec<&'static str>, cond: bool, name: &'static str| {
        if cond {
            f.push(name)
        }
    };
    chk(&mut f, s.contains(":not("), ":not()");
    chk(&mut f, s.contains(":is(") || s.contains(":where(") || s.contains(":matches("), ":is/:where");
    chk(&mut f, s.contains(":nth-"), ":nth-*");
    chk(&mut f, s.contains("-of-type"), ":*-of-type");
    chk(&mut f, s.contains(":last-child") || s.contains(":only-child"), ":last/only-child");
    chk(&mut f, s.contains(":empty") || s.contains(":root") || s.contains(":checked") || s.contains(":target"), ":empty/:root/other-structural");
    let pe = s.contains("::") || s.contains(":before") || s.contains(":after") || s.contains(":first-letter") || s.contains(":first-line");
    chk(&mut f, pe, "pseudo-element");
    chk(&mut f, s.contains("^=") || s.contains("$=") || s.contains("*="), "attr ^= $= *=");
    // attribute selectors (any)
    chk(&mut f, s.contains('['), "attribute []");
    // general sibling combinator outside brackets
    let mut depth = 0;
    let mut tilde = false;
    for ch in s.chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            '~' if depth == 0 => tilde = true,
            _ => {}
        }
    }
    chk(&mut f, tilde, "~ general sibling");
    chk(&mut f, s.contains('+'), "+ adjacent sibling");
    chk(&mut f, s.contains('>'), "> child");
    chk(&mut f, s.contains('|') && !s.contains("|="), "namespace |");
    chk(&mut f, s.contains(":hover") || s.contains(":focus") || s.contains(":active") || s.contains(":visited"), "dynamic pseudo-class");
    chk(&mut f, s.contains(":first-child"), ":first-child");
    chk(&mut f, s.contains(":lang("), ":lang()");
    f
}

fn norm_val(v: &str) -> String {
    let v = v.to_lowercase().replace("!important", "");
    v.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn media_class(ctx: &str) -> &'static str {
    if ctx.is_empty() {
        return "top";
    }
    if let Some(q) = ctx.strip_prefix("media:") {
        let q = q.trim();
        if q == "screen" || q == "all" || q.is_empty() {
            return "media-screen/all";
        }
        if q.contains('(') || q.contains(" and ") {
            if q.contains("print") && !q.contains("screen") && !q.contains("all") {
                return "media-print/other";
            }
            return "media-conditional";
        }
        return "media-print/other";
    }
    "supports/document"
}

// ---------- per-stylesheet analysis ----------
fn analyse_css(text: &str, a: &mut Agg, book: &str, src: &str) {
    a.inc("css.sheets");
    a.add("css.bytes", text.len() as u64);
    let rs = ref_parse(text);
    let sc = std::panic::catch_unwind(|| simplecss::StyleSheet::parse(text).rules.len());
    match sc {
        Ok(n) => a.add("css.simplecss_rules_total", n as u64),
        Err(_) => {
            a.inc("css.simplecss_PANIC");
            return;
        }
    }
    for (n, pre) in &rs.at {
        a.inc(&format!("at-rule @{n}"));
        if n == "media" {
            let k = media_class(&format!("media:{}", pre.to_lowercase()));
            a.inc(&format!("  @media class: {k}"));
            a.ex(&format!("@media {k}"), format!("{book}: @media {pre}"));
        }
        if n == "supports" {
            a.ex("@supports", format!("{book}: @supports {pre}"));
        }
        if n == "import" {
            a.ex("@import", format!("{book}: @import {pre}"));
        }
    }
    let mut sheet_has_loss = false;
    for r in &rs.rules {
        let cls = media_class(&r.ctx);
        let al: Vec<&(String, String)> = r.decls.iter().filter(|(n, _)| allowed(n)).collect();
        a.inc(&format!("rules.ref[{cls}]"));
        if al.is_empty() {
            continue;
        }
        a.inc(&format!("rules.ref_touching_allowlist[{cls}]"));
        a.add(&format!("decls.allowlisted_ref[{cls}]"), al.len() as u64);
        let nsel = r.selectors.len().max(1) as u64;
        if cls != "top" {
            // simplecss skips these blocks entirely
            if cls == "media-screen/all" || cls == "media-conditional" || cls == "supports/document" {
                a.add(&format!("LOST decls (inside {cls})"), al.len() as u64 * nsel);
                a.inc(&format!("LOST rules (inside {cls})"));
                a.ex(&format!("LOST inside {cls}"), format!("{book}/{src}: {{ {} }} in {} => {}", r.selectors.join(", "), r.ctx, r.body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect::<String>()));
                sheet_has_loss = true;
            }
            continue;
        }
        // top-level: per selector accept/reject by simplecss
        let mut kept_sel = 0;
        for sel in &r.selectors {
            let probe = format!("{sel}{{x:y}}");
            let ok = std::panic::catch_unwind(|| simplecss::StyleSheet::parse(&probe).rules.len() >= 1).unwrap_or(false);
            let feats = sel_features(sel);
            a.inc("selectors.top_total");
            for f in &feats {
                a.inc(&format!("sel feature {f}: seen"));
                if ok {
                    a.inc(&format!("sel feature {f}: simplecss KEPT"));
                }
            }
            if ok {
                kept_sel += 1;
                // is the kept selector semantically the same? flag features that simplecss should not accept
                if feats.contains(&"pseudo-element") {
                    a.inc("selectors.MISPARSE accepted pseudo-element");
                    a.ex("MISPARSE pseudo-element accepted", format!("{book}: {sel}"));
                }
            } else {
                let wanted = !feats.contains(&"pseudo-element") && !feats.contains(&"dynamic pseudo-class");
                a.inc("selectors.top_dropped");
                a.add("LOST decls (selector unsupported, all)", al.len() as u64);
                a.inc("LOST rule-selectors (selector unsupported, all)");
                if wanted {
                    a.add("LOST decls (selector unsupported, ook-wanted)", al.len() as u64);
                    a.inc("LOST rule-selectors (selector unsupported, ook-wanted)");
                    sheet_has_loss = true;
                    let key = if feats.is_empty() { "unknown-feature".to_string() } else { feats.join("+") };
                    a.inc(&format!("LOST by feature [{key}]"));
                    a.ex(&format!("LOST selector [{key}]"), format!("{book}: {sel}"));
                } else {
                    a.add("lost-but-unwanted decls (pseudo-element/dynamic)", al.len() as u64);
                }
            }
        }
        if kept_sel == 0 {
            continue;
        }
        // declaration-level comparison inside kept rules
        let probe = format!("a{{{}}}", r.body);
        let got: Vec<(String, String)> = std::panic::catch_unwind(|| {
            simplecss::StyleSheet::parse(&probe)
                .rules
                .first()
                .map(|r| r.declarations.iter().map(|d| (d.name.to_lowercase(), d.value.to_string())).collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .unwrap_or_default();
        let gotn: BTreeSet<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
        let refn: BTreeSet<&str> = al.iter().map(|(n, _)| n.as_str()).collect();
        for n in refn.difference(&gotn) {
            a.add("LOST decls (dropped inside kept rule)", kept_sel);
            a.inc(&format!("  dropped decl name: {n}"));
            let v = al.iter().find(|(m, _)| m == n).map(|x| x.1.clone()).unwrap_or_default();
            a.ex(&format!("dropped decl {n}"), format!("{book}: {n}: {v}"));
            sheet_has_loss = true;
        }
        for n in refn.intersection(&gotn) {
            let rv = &al.iter().rev().find(|(m, _)| m == n).unwrap().1;
            let gv = &got.iter().rev().find(|(m, _)| m == n).unwrap().1;
            if norm_val(rv) != norm_val(gv) {
                a.inc("MISPARSE value differs (simplecss vs cssparser)");
                a.ex("MISPARSE value", format!("{book}: {n}: ref=`{rv}` simplecss=`{gv}`"));
            }
        }
    }
    if sheet_has_loss {
        a.inc("css.sheets_with_loss");
    }
}

fn read_zip_entries(path: &std::path::Path, mut f: impl FnMut(&str, Vec<u8>)) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut e = match z.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        if e.is_dir() {
            continue;
        }
        let name = e.name().map(|c| c.to_string()).unwrap_or_default();
        let l = name.to_lowercase();
        if !(l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm") || l.ends_with(".css")) {
            continue;
        }
        let mut buf = vec![];
        let _ = (&mut e).take(32 << 20).read_to_end(&mut buf);
        f(&name, buf);
    }
    Ok(())
}

fn main() {
    let dir = std::env::args().nth(1).expect("dir");
    let table = entity_table();
    let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "epub")).collect();
    paths.sort();
    let mut g = Agg::default();
    println!("book\tdocs\tstrict_fail_nopre\tfail_after_pre\tentities_replaced\tcss_sheets\tstyle_blocks\tcss_loss_sheets\tallowlisted_decls\tlost_decls_ook_wanted\tlost_pct");
    for p in &paths {
        let book = p.file_stem().unwrap().to_string_lossy().to_string();
        let kind = book.split('-').next().unwrap_or("?").to_string();
        let mut a = Agg::default();
        let mut docs = 0;
        let mut fail_nopre = 0;
        let mut fail_pre = 0;
        let mut ents = 0;
        let mut style_blocks = 0;
        let mut css_files: Vec<(String, String)> = vec![];
        let mut inline: Vec<(String, String)> = vec![];
        let r = read_zip_entries(p, |name, bytes| {
            let l = name.to_lowercase();
            let text = match String::from_utf8(bytes) {
                Ok(s) => s,
                Err(e) => {
                    a.inc("docs.non_utf8");
                    String::from_utf8_lossy(e.as_bytes()).to_string()
                }
            };
            let text = text.trim_start_matches('\u{feff}').to_string();
            if l.ends_with(".css") {
                css_files.push((name.to_string(), text));
                return;
            }
            docs += 1;
            if text.contains("<!DOCTYPE") || text.contains("<!doctype") {
                a.inc("docs.with_doctype");
            }
            let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
            if roxmltree::Document::parse(&text).is_err() {
                a.inc("docs.fail_default_opts_no_prepass");
            }
            if roxmltree::Document::parse_with_options(&text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).is_err() {
                fail_nopre += 1;
            }
            let (fixed, n) = prepass(&text, &table);
            ents += n;
            if n > 0 {
                a.inc("docs.needing_entity_prepass");
            }
            match roxmltree::Document::parse_with_options(&fixed, opts) {
                Ok(doc) => {
                    for node in doc.descendants() {
                        if node.is_element() && node.tag_name().name().eq_ignore_ascii_case("style") {
                            let t: String = node.descendants().filter(|n| n.is_text()).map(|n| n.text().unwrap_or("")).collect();
                            inline.push((name.to_string(), t));
                            style_blocks += 1;
                        }
                        if node.is_element() && node.attribute("style").is_some() {
                            a.inc("style attributes");
                        }
                    }
                }
                Err(e) => {
                    fail_pre += 1;
                    let d = format!("{:?}", e);
                    let kindn = d.split(|c: char| c == '(' || c == ' ' || c == '{').next().unwrap_or("?").to_string();
                    a.inc(&format!("FAIL kind {kindn}"));
                    a.ex(&format!("FAIL kind {kindn}"), format!("{book}/{name}: {e}"));
                    // best-effort: <style> blocks still extractable by naive scan
                    let mut rest = fixed.as_str();
                    while let Some(i) = rest.find("<style") {
                        if let Some(j) = rest[i..].find('>') {
                            let after = &rest[i + j + 1..];
                            if let Some(k) = after.find("</style>") {
                                inline.push((name.to_string(), after[..k].to_string()));
                                style_blocks += 1;
                                rest = &after[k..];
                                continue;
                            }
                        }
                        break;
                    }
                }
            }
        });
        if let Err(e) = r {
            eprintln!("{book}: zip error {e}");
            continue;
        }
        let before = a.c.get("css.sheets_with_loss").copied().unwrap_or(0);
        for (n, t) in css_files.iter().chain(inline.iter()) {
            analyse_css(t, &mut a, &book, n);
        }
        let loss = a.c.get("css.sheets_with_loss").copied().unwrap_or(0) - before;
        let lost: u64 = a.c.iter().filter(|(k, _)| k.starts_with("LOST decls (inside") || k.as_str() == "LOST decls (selector unsupported, ook-wanted)" || k.as_str() == "LOST decls (dropped inside kept rule)").map(|(_, v)| *v).sum();
        let tot: u64 = a.c.iter().filter(|(k, _)| k.starts_with("decls.allowlisted_ref[") && !k.contains("print")).map(|(_, v)| *v).sum();
        let pct = if tot > 0 { 100.0 * lost as f64 / tot as f64 } else { 0.0 };
        println!("{book}\t{docs}\t{fail_nopre}\t{fail_pre}\t{ents}\t{}\t{style_blocks}\t{loss}\t{tot}\t{lost}\t{pct:.1}", css_files.len());
        g.add("allowlisted_decls_total_nonprint", tot);
        g.add("lost_decls_ook_wanted_total", lost);
        if lost > 0 {
            g.inc("books.with_ook_wanted_loss");
        }
        if pct >= 1.0 {
            g.inc("books.with_ook_wanted_loss_ge_1pct");
        }
        if pct >= 5.0 {
            g.inc("books.with_ook_wanted_loss_ge_5pct");
        }
        // merge
        g.inc("books");
        g.inc(&format!("books[{kind}]"));
        g.add("docs", docs);
        g.add(&format!("docs[{kind}]"), docs);
        g.add("docs.fail_without_prepass", fail_nopre);
        g.add("docs.fail_after_prepass", fail_pre);
        g.add(&format!("docs.fail_after_prepass[{kind}]"), fail_pre);
        g.add("entities_replaced", ents as u64);
        if fail_pre > 0 {
            g.inc("books.with_any_fail_after_prepass");
        }
        if fail_nopre > 0 {
            g.inc("books.with_any_fail_without_prepass");
        }
        if loss > 0 {
            g.inc("books.with_css_loss");
            g.inc(&format!("books.with_css_loss[{kind}]"));
        }
        for (k, v) in a.c {
            *g.c.entry(k).or_default() += v;
        }
        for (k, v) in a.ex {
            for s in v {
                g.ex(&k, s);
            }
        }
    }
    println!("\n==== AGGREGATE ====");
    for (k, v) in &g.c {
        println!("{k}\t{v}");
    }
    println!("\n==== EXAMPLES ====");
    for (k, v) in &g.ex {
        println!("## {k}");
        for s in v {
            println!("  - {s}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(s: &str) -> Result<(), String> {
        roxmltree::Document::parse_with_options(s, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[test]
    fn prepass_fixes_named_entities() {
        let t = entity_table();
        let doc = "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\"><html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>a&nbsp;b &mdash; c &amp; d &#169; &hellip; &fjlig;</p></body></html>";
        assert!(parse(doc).is_err(), "raw must fail on &nbsp;");
        let (fixed, n) = prepass(doc, &t);
        assert_eq!(n, 4);
        parse(&fixed).unwrap();
        // default options (no allow_dtd) reject every DOCTYPE
        assert!(roxmltree::Document::parse(&fixed).is_err());
        // unknown entity stays an error
        assert!(parse(&prepass("<p>&bogus;</p>", &t).0).is_err());
    }
}
