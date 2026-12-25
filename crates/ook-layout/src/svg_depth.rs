//! How deeply usvg and resvg would recurse into an SVG (#427): into its elements, and from an
//! element into what it refers to (a clip path clipped by a clip path, a pattern filled with a
//! pattern), which nothing in them limits. An overflow closes the app, and for a cover it would do
//! so at every launch, since the library decodes its covers then.

use std::collections::HashMap;

use roxmltree::{Document, Node};

use crate::style::{Element, too_long};

/// The deepest an SVG may go, its elements and the references between them counted together. The
/// corpus's deepest is 5; the first overflow was at 472 patterns filled with patterns. Lower than
/// a chapter's limit, since an inline SVG is measured from inside the chapter's own walk.
const MAX_DEPTH: usize = 64;

/// Whether `svg` goes deeper than [`MAX_DEPTH`], refers to itself in a circle (an error in SVG),
/// or has a selector too long to match.
pub(crate) fn too_deep(svg: &Document<'_>) -> bool {
    // Its elements alone: the walks up to each ancestor below are then short.
    if crate::parse::depth(svg) > MAX_DEPTH {
        return true;
    }
    let nodes: Vec<Node<'_, '_>> = svg.descendants().collect();
    let css: String = (nodes.iter().filter(|n| n.tag_name().name() == "style"))
        .flat_map(|n| n.children().filter_map(|c| c.text()))
        .collect();
    let sheet = simplecss::StyleSheet::parse(&css);
    if sheet.rules.iter().any(|rule| too_long(&rule.selector)) {
        return true;
    }
    let referring: Vec<_> = (sheet.rules.iter())
        .filter(|rule| rule.declarations.iter().any(|d| d.value.contains("url(")))
        .collect();

    // usvg finds some references by the first element with an id and some by the last.
    let mut ids: HashMap<&str, [usize; 2]> = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        if let Some(id) = node.attribute("id") {
            ids.entry(id).or_insert([i, i])[1] = i;
        }
    }
    let targets = |id: &str| {
        let [first, last] = ids.get(id).copied().unwrap_or([usize::MAX; 2]);
        [Some(first), (last != first).then_some(last)]
            .into_iter()
            .flatten()
            // A gradient holds only its stops: nothing recurses into one.
            .filter(|&i| i != usize::MAX && !nodes[i].tag_name().name().ends_with("Gradient"))
    };

    // Each element's children and what it draws in its own place; and what it paints with, each
    // with whether its descendants inherit that.
    let mut inside: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut paints: Vec<Vec<(usize, bool)>> = vec![Vec::new(); nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        inside[i] = node.children().map(|c| c.id().get_usize()).collect();
        if !node.is_element() {
            continue;
        }
        let mut refer = |name: &str, value: &str| {
            let inherited = name == "fill" || name == "stroke" || name.starts_with("marker");
            for id in urls(value) {
                paints[i].extend(targets(id).map(|t| (t, inherited)));
            }
        };
        for a in node.attributes() {
            refer(a.name(), a.value());
            if a.name() == "href"
                && node.tag_name().name() != "a"
                && let Some(id) = a.value().trim().strip_prefix('#')
            {
                inside[i].extend(targets(id));
            }
        }
        for d in simplecss::DeclarationTokenizer::from(node.attribute("style").unwrap_or("")) {
            refer(d.name, d.value);
        }
        for rule in &referring {
            if rule.selector.matches(&Element(*node)) {
                rule.declarations.iter().for_each(|d| refer(d.name, d.value));
            }
        }
    }

    let edges = |i: usize| inside[i].iter().map(|&to| (to, 0));
    let Some(heights) = longest(nodes.len(), edges) else {
        return true;
    };
    // What an element paints with may be painted by its deepest descendant (it inherits a fill),
    // so it's entered from there. What's referred to inherits from its own ancestors too.
    let mut deeper: Vec<Vec<(usize, usize)>> = (paints.iter().zip(&heights))
        .map(|(p, &height)| p.iter().map(|&(to, _)| (to, height)).collect())
        .collect();
    let referred: std::collections::BTreeSet<usize> = (paints.iter().flatten().map(|&(to, _)| to))
        .chain(nodes.iter().flat_map(|n| {
            let i = n.id().get_usize();
            let children = n.children().count();
            inside[i][children..].to_vec()
        }))
        .collect();
    for i in referred {
        for above in nodes[i].ancestors().skip(1) {
            let inherited = paints[above.id().get_usize()]
                .iter()
                .filter(|(_, inherited)| *inherited);
            deeper[i].extend(inherited.map(|&(to, _)| (to, heights[i])));
        }
    }
    let edges = |i: usize| inside[i].iter().map(|&to| (to, 0)).chain(deeper[i].iter().copied());
    longest(nodes.len(), edges).is_none_or(|depths| depths.into_iter().any(|d| d > MAX_DEPTH))
}

/// The ids `value` refers to: each `url(#id)`.
fn urls(value: &str) -> impl Iterator<Item = &str> {
    value.split("url(").skip(1).filter_map(|rest| {
        let quotes = |c: char| c.is_whitespace() || c == '"' || c == '\'';
        let id = rest.split(')').next()?.trim_matches(quotes);
        id.strip_prefix('#')
    })
}

/// For each of `n` nodes, the longest way down from it: one a node, plus each edge's own weight.
/// `None` when the edges run in a circle.
fn longest<E: Iterator<Item = (usize, usize)>>(n: usize, edges: impl Fn(usize) -> E) -> Option<Vec<usize>> {
    let mut into = vec![0usize; n];
    for (to, _) in (0..n).flat_map(&edges) {
        into[to] += 1;
    }
    // Every node after all that lead to it.
    let mut order: Vec<usize> = (0..n).filter(|&i| into[i] == 0).collect();
    let mut next = 0;
    while let Some(&i) = order.get(next) {
        next += 1;
        for (to, _) in edges(i) {
            into[to] -= 1;
            if into[to] == 0 {
                order.push(to);
            }
        }
    }
    let mut depths = vec![1usize; n];
    for &i in order.iter().rev() {
        depths[i] = 1 + edges(i).map(|(to, weight)| weight + depths[to]).max().unwrap_or(0);
    }
    (order.len() == n).then_some(depths)
}
