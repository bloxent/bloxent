//! The design check: finds styles that would reach outside the extension's own page.
//! The panel checks Tailwind classes only; this also covers hand-written CSS.

#[derive(Debug, Default, PartialEq)]
pub struct Findings {
    /// Selectors that repaint parts of the panel itself.
    pub repaints: Vec<String>,
    /// Classes without the extension's prefix, which could clash with another extension.
    pub unprefixed: Vec<String>,
    /// Rules with something wide after `:has(...)`: they cost time at every change inside what they begin with.
    pub slow: Vec<String>,
    /// The same on something every page has. One of them slows down the whole panel.
    pub gates: Vec<String>,
}

struct Block {
    /// Rules inside this block still count as top level (`@media`, `@layer` and so on).
    grouping: bool,
    /// Selectors waiting for their declarations.
    selectors: Vec<String>,
    /// The selectors with those of the blocks around them, as if nothing were nested.
    whole: Vec<String>,
    /// Only for paper, so it does nothing on a screen.
    print: bool,
    foreign: bool,
}

pub fn check(css: &str, prefix: &str, id: &str) -> Findings {
    let mut found = Findings::default();
    let mut blocks: Vec<Block> = Vec::new();
    let mut text = String::new();
    let chars: Vec<char> = css.chars().collect();
    let mut i = 0;
    let mut depth = 0i32;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
                continue;
            }
            '\\' => {
                text.push(c);
                if let Some(next) = chars.get(i + 1) {
                    text.push(*next);
                }
                i += 2;
                continue;
            }
            '"' | '\'' => {
                text.push(c);
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
                text.push(c);
            }
            '(' | '[' => {
                depth += 1;
                text.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                text.push(c);
            }
            '{' if depth <= 0 => {
                let head = text.trim().to_string();
                text.clear();
                let top = blocks.iter().all(|b| b.grouping);
                let grouping = head.starts_with('@')
                    && ["@media", "@supports", "@container", "@layer", "@starting-style"].iter().any(|p| head.starts_with(p));
                let (around, paper) = blocks.last().map(|b| (b.whole.clone(), b.print)).unwrap_or_default();
                let print = paper || head.strip_prefix("@media").is_some_and(|q| q.split(',').all(|q| matches!(q.split_whitespace().find(|w| *w != "only"), Some("print"))));
                let whole = if head.starts_with('@') { around } else { nested(split(&head), &around) };
                if !print && !head.starts_with('@') {
                    for one in whole.iter().filter(|s| s.contains(":has(")) {
                        let kinds = parts(&mut one.chars().peekable());
                        if kinds.iter().any(|k| gate(k)) { found.gates.push(one.clone()) } else if kinds.iter().any(|k| dear(k)) { found.slow.push(one.clone()) }
                    }
                }
                let selectors = if top && !head.starts_with('@') { split(&head) } else { Vec::new() };
                blocks.push(Block { grouping, selectors, whole, print, foreign: false });
            }
            ';' if depth <= 0 => {
                declare(&mut blocks, &text, prefix);
                text.clear();
            }
            '}' if depth <= 0 => {
                declare(&mut blocks, &text, prefix);
                text.clear();
                if let Some(block) = blocks.pop()
                    && block.foreign
                {
                    for selector in block.selectors {
                        judge(&selector, prefix, id, &mut found);
                    }
                }
            }
            _ => text.push(c),
        }
        i += 1;
    }
    found.repaints.dedup();
    found.unprefixed.dedup();
    found.slow.dedup();
    found.gates.dedup();
    found
}

fn nested(own: Vec<String>, around: &[String]) -> Vec<String> {
    let outer = match around {
        [] => return own,
        [one] if !one.contains([' ', ':']) => one.clone(),
        all => format!(":is({})", all.join(",")),
    };
    own.into_iter().map(|s| if s.contains('&') { s.replace('&', &outer) } else { format!("{outer} {s}") }).collect()
}

/// One piece of a selector, as far as it matters for what the browser has to look at.
enum Part {
    /// A space, `>`, `+` or `~`.
    Join,
    /// A class or an id.
    Name,
    Attribute,
    Tag,
    /// `::after` and the like.
    Drawn,
    Has,
    /// `:is(...)` and `:where(...)` with true, `:not(...)` with false.
    Group(bool, Vec<Vec<Part>>),
    /// `*`, `:hover` and whatever else says nothing about how many it means.
    Any,
}

fn parts(text: &mut std::iter::Peekable<std::str::Chars>) -> Vec<Vec<Part>> {
    let word = |text: &mut std::iter::Peekable<std::str::Chars>| {
        let mut word = String::new();
        while let Some(c) = text.next_if(|c| c.is_alphanumeric() || !c.is_ascii() || "-_\\".contains(*c)) {
            word.push(c);
            if c == '\\' {
                word.extend(text.next());
            }
        }
        word
    };
    let skip = |text: &mut std::iter::Peekable<std::str::Chars>| {
        let mut deep = 1;
        while deep > 0 && let Some(c) = text.next() {
            deep += match c { '(' | '[' => 1, ')' | ']' => -1, _ => 0 };
        }
    };
    let mut all = vec![Vec::new()];
    while let Some(c) = text.next() {
        let part = match c {
            ')' => break,
            ',' => {
                all.push(Vec::new());
                continue;
            }
            '.' | '#' => { word(text); Part::Name }
            '[' => { skip(text); Part::Attribute }
            ':' => {
                let drawn = text.next_if_eq(&':').is_some();
                let name = word(text).to_lowercase();
                let open = text.next_if_eq(&'(').is_some();
                match name.as_str() {
                    "is" | "where" | "not" if open => Part::Group(name != "not", parts(text)),
                    _ => {
                        if open {
                            skip(text);
                        }
                        if name == "has" { Part::Has } else if drawn || ["before", "after", "first-line", "first-letter"].contains(&name.as_str()) { Part::Drawn } else { Part::Any }
                    }
                }
            }
            c if c.is_whitespace() || ">+~".contains(c) => {
                while text.next_if(|c| c.is_whitespace() || ">+~".contains(*c)).is_some() {}
                if all.last().is_none_or(Vec::is_empty) || text.peek().is_none_or(|c| ",)".contains(*c)) {
                    continue;
                }
                Part::Join
            }
            c if c.is_alphanumeric() || !c.is_ascii() || "-_\\".contains(c) => {
                if c == '\\' {
                    text.next();
                }
                word(text);
                Part::Tag
            }
            _ => Part::Any,
        };
        if let Some(last) = all.last_mut() {
            last.push(part);
        }
    }
    all
}

fn has(part: &Part) -> bool {
    match part {
        Part::Has => true,
        Part::Group(_, all) => all.iter().flatten().any(has),
        _ => false,
    }
}

/// How many elements the last word can mean: 3 every one, 2 those of a tag or attribute, 1 those of a class.
fn width(selector: &[Part]) -> u8 {
    selector.rsplit(|p| matches!(p, Part::Join)).next().into_iter().flatten().map(|part| match part {
        Part::Name => 1,
        Part::Tag | Part::Attribute => 2,
        Part::Group(true, all) => all.iter().map(|one| width(one)).max().unwrap_or(1).max(1),
        _ => 3,
    }).min().unwrap_or(3)
}

/// Whether the browser looks at many elements again after every small change, because something wide follows a `:has(...)`.
fn dear(selector: &[Part]) -> bool {
    selector.iter().enumerate().any(|(n, part)| {
        let right = &selector[n + 1..];
        let joined = right.iter().any(|p| matches!(p, Part::Join));
        has(part) && (joined && width(right) > 1 || !joined && right.iter().any(|p| matches!(p, Part::Drawn)))
            || matches!(part, Part::Group(_, all) if all.iter().any(|one| dear(one)))
    })
}

/// A `:has(...)` on something every page has, as body, main or div, with no class at the end. One of them makes all others dear, on the whole page.
fn gate(selector: &[Part]) -> bool {
    fn named(part: &Part) -> bool {
        match part {
            Part::Name | Part::Attribute => true,
            Part::Group(true, all) => all.iter().all(|one| one.iter().any(named)),
            _ => false,
        }
    }
    let words: Vec<&[Part]> = selector.split(|p| matches!(p, Part::Join)).collect();
    let mut before = words[..words.len() - 1].iter().map_while(|word| (!word.iter().any(named)).then_some(word));
    before.any(|word| word.iter().any(has)) && width(selector) > 1 || selector.iter().any(|p| matches!(p, Part::Group(_, all) if all.iter().any(|one| gate(one))))
}

/// A block that only sets the extension's own variables changes nothing outside it.
fn declare(blocks: &mut [Block], text: &str, prefix: &str) {
    let Some(block) = blocks.last_mut() else { return };
    let Some((name, _)) = text.trim().split_once(':') else { return };
    let name = name.trim();
    if !(name.starts_with("--tw-") || name.starts_with(&format!("--{prefix}-"))) {
        block.foreign = true;
    }
}

fn split(head: &str) -> Vec<String> {
    let (mut parts, mut part, mut depth, mut escaped) = (Vec::new(), String::new(), 0, false);
    for c in head.chars() {
        if !escaped {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(part.trim().to_string());
                    part.clear();
                    continue;
                }
                _ => {}
            }
        }
        escaped = c == '\\' && !escaped;
        part.push(c);
    }
    parts.push(part.trim().to_string());
    parts.retain(|p| !p.is_empty());
    parts
}

fn judge(selector: &str, prefix: &str, id: &str, found: &mut Findings) {
    let own = [
        format!(".{prefix}\\:"),
        format!(".{prefix}-"),
        format!(".{prefix}_"),
        format!(".{id}"),
        format!("#{id}"),
        format!("#{prefix}-"),
    ];
    if own.iter().any(|o| selector.contains(o.as_str())) || (selector.contains("[data-") && selector.contains(id)) {
        return;
    }
    let panel_part = ["[data-ui", "[data-part", "[data-slot"].iter().any(|p| selector.contains(p));
    if panel_part || !(selector.contains('.') || selector.contains('#')) {
        found.repaints.push(selector.to_string());
    } else {
        found.unprefixed.push(selector.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(css: &str) -> Findings {
        check(css, "rp", "repaints")
    }

    #[test]
    fn own_styles_pass() {
        let css = "@layer utilities{.rp\\:flex{display:flex}:where(.rp\\:space-y-2>*){margin:0}}\
                   .rp-card button:hover{color:red}@media (width>=40rem){.rp-card{padding:1rem}}\
                   :root,:host{--rp-spacing:1px}*,:before{--tw-ring:0}@keyframes spin{to{rotate:360deg}}\
                   @font-face{font-family:x;src:url(a.woff2)}";
        assert_eq!(run(css), Findings::default());
    }

    #[test]
    fn panel_wide_styles_are_found() {
        let css = "button{background:red!important}:root{--primary:#f00}.rp-card{color:red}[data-ui=\"button\"]{color:red}";
        assert_eq!(run(css).repaints, ["button", ":root", "[data-ui=\"\"]"]);
    }

    #[test]
    fn hidden_in_lists_comments_and_media() {
        let css = "/* } */@media print{.rp-x,body{color:red}}a[href=\"{}\"]{color:red}";
        assert_eq!(run(css).repaints, ["body", "a[href=\"\"]"]);
    }

    #[test]
    fn unprefixed_class_is_only_noted() {
        let found = run("body .card{border:0}");
        assert!(found.repaints.is_empty());
        assert_eq!(found.unprefixed, ["body .card"]);
    }

    // The same cases as in Byteprint's own check of its extensions, measured in Chrome.
    #[test]
    fn wide_rules_after_has_are_found() {
        for slow in ["[role='dialog']:has(.a) > *{color:red}", ".a .b:not(:has(bdi))::first-letter{color:red}", ".a:is(body:has(.c) *){color:red}", "x:is(.p, y:has(.c)) b{color:red}", ".d:has(.x){ b{color:red} }", ".d{ &:has(.x) b{color:red} }", "@media (width>1px){@layer a{.d:has(.x) b{color:red}}}", "body:has(.x) :is(.a, b){color:red}", ".g:has(.y) .h *{color:red}"] {
            let found = run(slow);
            assert!(!found.slow.is_empty() || !found.gates.is_empty(), "{slow}");
        }
        for fine in ["[role='dialog']:has(.a){color:red}", ".l:has(:checked){color:red}", ".d:has(.x > .y), .z b{color:red}", ".a:active:has(> a:active){color:red}", ".g:has(> .y) + .h{color:red}", "body:has(.x) :is(.a, .b):not(p *){color:red}", ".g:has(.y) button.h{color:red}", ".g:has(.y) .h::after{color:red}"] {
            let found = run(fine);
            assert!(found.slow.is_empty() && found.gates.is_empty(), "{fine}");
        }
    }

    #[test]
    fn a_gate_is_found_and_nothing_else_is_one() {
        for gate in ["body:has(.x) main", "body:has(> .x) > div", ":root:has(.x) [data-part='title']", "html:has(.x) *", "main:has(.x) button", "div:has(.x) *", "*:has(.x) button", ":has(.x) button", "body main:has(.x) button"] {
            assert_eq!(run(&format!("{gate}{{color:red}}")).gates.len(), 1, "{gate}");
        }
        assert_eq!(run("body:has(.x){ main{color:red} }").gates, [":is(body:has(.x)) main"]);
        assert_eq!(run("@media (width>1px){body:has(.x) main{color:red}}").gates.len(), 1);
        for fine in [".a :is(div, .b):has(.x) p", ".x-page div:has(> input) > button", "div:has(.x) .y", ".x-page:has(.y) button", "div.x-row:has(.y) p", "main:not(:has(~ p))", "body:has(.x)", "body:has(.x) .y", "body:has(.x) main .y", ":root:has(#m) :is(.a, .b):not([role='dialog'] *)", "[role='dialog']:has(.x) button", "body[data-x] main:not(:has(~ p))", "body main"] {
            assert!(run(&format!("{fine}{{color:red}}")).gates.is_empty(), "{fine}");
        }
        assert!(run("@media print{body:has(> .x) > :not(.x){color:red}}").gates.is_empty());
        assert!(!run("@media print, screen{body:has(> .x) > div{color:red}}").gates.is_empty());
    }

    #[test]
    fn broken_css_does_not_panic() {
        for css in ["", "}", "}}}{", "/*", "\\", "a{", "\"", "a{b:c", ")(}{", ":has({", "a:has(b))) ,{"] {
            run(css);
        }
    }
}
