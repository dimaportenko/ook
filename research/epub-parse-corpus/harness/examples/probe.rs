fn main() {
    for sel in ["p:first-of-type", "p:last-child", "p:nth-child(2)", "a:not(.x)", "p::first-letter", "p:first-line", "a[href^='x']", "a[href$='x']", "a[href*='x']", "p ~ p", "p + p", "li::marker", ":root", "p:empty", "*[epub|type~='x']", "[epub\\:type~='x']", "P.Foo", "p:LINK"] {
        let css = format!("{sel}{{x:y}}");
        let ss = simplecss::StyleSheet::parse(&css);
        println!("{sel:24} rules={} {:?}", ss.rules.len(), ss.rules.first().map(|r| r.selector.to_string()));
    }
    // @media, @supports handling; important; shorthand; uppercase props
    let css = "@media screen { p{font-style:italic} } p{FONT-STYLE:italic !important} q{margin:0 auto}";
    let ss = simplecss::StyleSheet::parse(css);
    for r in ss.rules { println!("{} => {:?}", r.selector, r.declarations.iter().map(|d| (d.name, d.value, d.important)).collect::<Vec<_>>()); }
}
