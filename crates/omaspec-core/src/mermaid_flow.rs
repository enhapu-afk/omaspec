//! A Mermaid flowchart's statements and links as mermaid.js lexes them
//! (`flow.jison`): where the statements of a line stand, where their links
//! run, and the lines mermaid.js refuses that mmdr reads otherwise.
//!
//! A box's name is a run of letters without a space: after `D --> Order
//! parts` mermaid.js stops at `parts`, a parse error, and mmdr drew a box
//! `Order` and dropped the rest without a word (REQ-112). A `click … call`
//! without parentheses (`click A call cb`) is likewise a parse error in
//! mermaid.js (mermaid-js/mermaid#9464), while mmdr drew a stray box named
//! `click` (REQ-235). Render and lint refuse such lines alike ([`wrong`]).

/// Whether `slice` starts a `click …` statement (so single-quoted JS strings
/// inside its `(...)` arguments are honored without affecting apostrophes in
/// ordinary node labels like `a[it's]`).
fn starts_click(slice: &str) -> bool {
    slice
        .trim_start()
        .strip_prefix("click")
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// Where the statements of `line` stand: apart at each `;`, up to a
/// comment. A `;` or `%%` in quotes, in brackets or in a link's label in
/// bars (`-->|a;b|`) is words.
pub fn statements(line: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let (mut depth, mut quote, mut escape, mut bar) = (0usize, None::<char>, false, false);
    let mut start = 0;
    let mut end = line.trim_end_matches(['\n', '\r']).len();
    for (at, ch) in line[..end].char_indices() {
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch == '"' || (ch == '\'' && depth > 0 && starts_click(&line[start..])) {
            quote = Some(ch);
        } else if bar {
            bar = ch != '|';
        } else if depth == 0 && ch == '|' {
            bar = true;
        } else if matches!(ch, '[' | '(' | '{') {
            depth += 1;
        } else if matches!(ch, ']' | ')' | '}') {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && ch == ';' {
            found.push((start, at));
            start = at + 1;
        } else if depth == 0 && line[at..].starts_with("%%") {
            end = at;
            break;
        }
    }
    found.push((start, end));
    found
}

/// Cap on how many ranks a single link may span, so a pathological run of
/// dashes cannot allocate unbounded dummy ranks.
pub const MAX_RANKS: u8 = 16;

/// A link of a statement: where it starts and ends, its label with it, and
/// how many ranks along the flow it spans at least (REQ-174).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    pub labelled: bool,
    pub ranks: u8,
}

/// The links of the statement `text`, outside quotes and boxes, each with
/// its label: `-->|yes|`, or `-- yes -->` from its first dashes to its
/// arrow (`-.yes.->` as mmdr reads it, without spaces).
pub fn links(text: &str) -> Vec<Link> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let byte = |index: usize| chars.get(index).map_or(text.len(), |&(at, _)| at);
    let mut found: Vec<Link> = Vec::new();
    // The opening dashes of a link with words, `-- yes -->`: where they
    // start and end, and whether a space follows them.
    let mut open: Option<(usize, usize, bool)> = None;
    let (mut depth, mut quote, mut escape) = (0usize, false, false);
    let mut index = 0;
    while index < chars.len() {
        let (_, ch) = chars[index];
        if quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                quote = false;
            }
        } else if ch == '"' {
            quote = true;
        } else if matches!(ch, '[' | '(' | '{') {
            depth += 1;
        } else if matches!(ch, ']' | ')' | '}') {
            depth = depth.saturating_sub(1);
        } else if ch == '>'
            && depth == 0
            && open.is_none()
            && index > 0
            && named(chars[index - 1].1)
        {
            // An asymmetric box, `id>text]`, open to its `]`; not in the
            // words of a link (`-- n>0 -->`).
            depth += 1;
        } else if depth == 0
            && let Some((len, opens, ranks)) = link_at(&chars, index)
        {
            let mut end = index + len;
            let start = byte(index);
            if let Some((first, last, spaced)) = open {
                if opens {
                    // Dashes among the words.
                    index = end;
                    continue;
                }
                open = None;
                // The arrow of the words' link: the words were its label.
                if spaced || ch == '.' {
                    found.push(Link {
                        start: first,
                        end: byte(end),
                        labelled: true,
                        ranks,
                    });
                    index = end;
                    continue;
                }
                // `-.b --> c`: the dots a link of their own, `b` its end.
                found.push(Link {
                    start: first,
                    end: byte(last),
                    labelled: false,
                    ranks: 1,
                });
            }
            let spaced = chars.get(end).is_some_and(|&(_, ch)| ch.is_whitespace());
            if opens && (spaced || text[start..byte(end)].ends_with("-.")) {
                open = Some((start, end, spaced));
                index = end;
                continue;
            }
            // A label in bars after the arrow, `-->|yes|` or `--> |yes|`.
            let mut next = end;
            while chars
                .get(next)
                .is_some_and(|&(_, ch)| ch == ' ' || ch == '\t')
            {
                next += 1;
            }
            let mut labelled = false;
            if chars.get(next).map(|&(_, ch)| ch) == Some('|')
                && let Some(close) = bar_close(&chars[next + 1..])
            {
                end = next + close + 2;
                labelled = true;
            }
            found.push(Link {
                start,
                end: byte(end),
                labelled,
                ranks,
            });
            index = end;
            continue;
        }
        index += 1;
    }
    // Opening dashes no arrow followed are a link without words.
    if let Some((start, last, _)) = open {
        let at = found.partition_point(|link| link.start < start);
        found.insert(
            at,
            Link {
                start,
                end: byte(last),
                labelled: false,
                ranks: 1,
            },
        );
    }
    found
}

/// Where the `|` that closes a label in bars stands in `rest`, past its
/// opening `|`: the first outside quotes (`-->|"a|b"|`).
fn bar_close(rest: &[(usize, char)]) -> Option<usize> {
    let mut quote = false;
    let mut escape = false;
    rest.iter().position(|&(_, ch)| {
        if quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                quote = false;
            }
            return false;
        }
        if ch == '"' {
            quote = true;
            return false;
        }
        ch == '|'
    })
}

/// Whether `ch` may end a box's name, so a `>` after it opens an
/// asymmetric box and an `o` or `x` after it is no link's end.
fn named(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// How many characters the link at `index` runs, whether it is the opening
/// `--`, `==` or `-.` of a link with words, and how many ranks along the
/// flow it spans at least; `None` when no link starts there. A circle or a
/// cross starts one only where no name runs into it (`A o--o B`), so
/// `box-->c` is the box `box`; a link has two dashes, or one with a dot or
/// an arrow (`-.`, `.->`, `->`). An invisible link is three tildes or more,
/// `~~~`.
fn link_at(chars: &[(usize, char)], index: usize) -> Option<(usize, bool, u8)> {
    let at = |k: usize| chars.get(k).map(|&(_, ch)| ch);
    let mut k = index;
    let mut marked = false;
    let mut capped = false;
    match at(k)? {
        '~' => {
            while at(k) == Some('~') {
                k += 1;
            }
            let count = k - index;
            let ranks = count.saturating_sub(2).clamp(1, usize::from(MAX_RANKS)) as u8;
            return (count >= 3).then_some((count, false, ranks));
        }
        '<' => {
            k += 1;
            marked = true;
            capped = true;
        }
        'o' | 'x' => {
            let after_name = index > 0 && at(index - 1).is_some_and(named);
            if after_name || !matches!(at(k + 1), Some('-' | '=' | '.')) {
                return None;
            }
            k += 1;
            capped = true;
        }
        '-' | '=' | '.' => {}
        _ => return None,
    }
    let body = k;
    while matches!(at(k), Some('-' | '=' | '.')) {
        k += 1;
    }
    let run: String = chars[body..k].iter().map(|&(_, ch)| ch).collect();
    let lines = run.chars().filter(|ch| matches!(ch, '-' | '=')).count();
    let dots = run.chars().filter(|&ch| ch == '.').count();
    marked |= dots > 0;
    let opens = matches!(run.as_str(), "--" | "==" | "-.");
    match at(k) {
        Some('>') => {
            k += 1;
            marked = true;
            capped = true;
        }
        Some('o' | 'x') if k > body => {
            k += 1;
            capped = true;
        }
        _ => {}
    }
    let opens = opens && k == body + run.len();
    let ranks = if dots > 0 {
        dots
    } else if capped {
        lines.saturating_sub(1)
    } else {
        lines.saturating_sub(2)
    }
    .clamp(1, usize::from(MAX_RANKS)) as u8;
    (lines >= 2 || (lines == 1 && marked)).then_some((k - index, opens, ranks))
}

/// Words that start a statement about parts, not about boxes: what
/// follows them is no box's name. `title` as mmdr has it, a title.
const KEYWORDS: &[&str] = &[
    "subgraph",
    "end",
    "direction",
    "classDef",
    "class",
    "style",
    "linkStyle",
    "click",
    "accTitle",
    "accDescr",
    "title",
];

/// Where a quote or a bracket stands open at the end of `line`, from
/// `open` at its start; a comment ends it. A link with its label, in bars
/// or between its dashes (`-->|n>0|`, `-- n>0 -->`), is words, opening
/// nothing, where the line starts with none open.
pub fn carried(line: &str, open: (usize, bool)) -> (usize, bool) {
    let (mut depth, mut quote) = (open.0, open.1.then_some('"'));
    let mut escape = false;
    let mut stmt_start = 0usize;
    let spans = if open == (0, false) {
        links(line)
    } else {
        Vec::new()
    };
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (index, &(at, ch)) in chars.iter().enumerate() {
        if spans
            .iter()
            .any(|link| (link.start..link.end).contains(&at))
        {
            continue;
        }
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch == '"' || (ch == '\'' && depth > 0 && starts_click(&line[stmt_start..])) {
            quote = Some(ch);
        } else if matches!(ch, '[' | '(' | '{') {
            depth += 1;
        } else if matches!(ch, ']' | ')' | '}') {
            depth = depth.saturating_sub(1);
        } else if ch == ';' && depth == 0 {
            stmt_start = at + 1;
        } else if ch == '>' && index > 0 && named(chars[index - 1].1) && depth == 0 {
            depth += 1;
        } else if depth == 0 && ch == '%' && chars.get(index + 1).map(|&(_, c)| c) == Some('%') {
            break;
        }
    }
    (depth, quote == Some('"'))
}

/// A name of a box in an end: where it stands in the end, and whether
/// something parts it from the name before.
struct Name {
    start: usize,
    end: usize,
    parted: bool,
}

/// The names of boxes in `end`, the words between two links (or before
/// the first, after the last), outside quotes and brackets: each with
/// whether something parts it from the name before, an `&` or dashes the
/// lexer took for no link. A class (`:::hot`), shape data (`@{ … }`), a
/// box's text after a space and a link's id before its link (`e1@-->`)
/// belong to the name before them.
fn names(end: &str) -> Vec<Name> {
    let chars: Vec<(usize, char)> = end.char_indices().collect();
    let mut words = Vec::new();
    let (mut depth, mut quote, mut escape) = (0usize, false, false);
    let mut start: Option<usize> = None;
    for (index, &(at, ch)) in chars.iter().enumerate() {
        if !quote && depth == 0 && ch.is_whitespace() {
            if let Some(from) = start.take() {
                words.push((from, at));
            }
            continue;
        }
        start.get_or_insert(at);
        if quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                quote = false;
            }
        } else if ch == '"' {
            quote = true;
        } else if matches!(ch, '[' | '(' | '{') {
            depth += 1;
        } else if matches!(ch, ']' | ')' | '}') {
            depth = depth.saturating_sub(1);
        } else if ch == '>' && index > 0 && named(chars[index - 1].1) && depth == 0 {
            depth += 1;
        }
    }
    if let Some(from) = start {
        words.push((from, end.len()));
    }
    let mut found: Vec<Name> = Vec::new();
    let mut parted = true;
    for (from, to) in words {
        let word = &end[from..to];
        if word == "&"
            || word
                .chars()
                .all(|ch| matches!(ch, '~' | '-' | '=' | '.' | '<' | '>'))
        {
            parted = true;
        } else if word.starts_with(":::")
            || word.starts_with("@{")
            || word.starts_with(['[', '(', '{', '>'])
            || word.ends_with('@')
        {
            // Of the name before it.
            if let Some(last) = found.last_mut() {
                last.end = to;
            }
        } else {
            found.push(Name {
                start: from,
                end: to,
                parted,
            });
            parted = false;
        }
    }
    found
}

/// The first run of names in `statement` that stand side by side without
/// a link or an `&` between them, which mermaid.js refuses: the run's
/// text, from its first name to its last, and each name's.
fn side_by_side(statement: &str) -> Option<(&str, Vec<&str>)> {
    let lead = statement.trim_start();
    let word = lead
        .split(|c: char| c.is_whitespace() || c == ':' || c == ';')
        .next()
        .unwrap_or("");
    if lead.is_empty() || KEYWORDS.contains(&word) {
        return None;
    }
    let links = links(statement);
    let mut from = 0;
    let bounds = links
        .iter()
        .map(|link| link.start)
        .chain([statement.len()])
        .zip(links.iter().map(|link| link.end).chain([statement.len()]));
    for (to, next) in bounds {
        let end = &statement[from..to];
        let words = names(end);
        if let Some(first) = words.windows(2).position(|pair| !pair[1].parted) {
            let run: Vec<&Name> = std::iter::once(&words[first])
                .chain(words[first + 1..].iter().take_while(|name| !name.parted))
                .collect();
            let last = run.last()?;
            let text = &end[run[0].start..last.end];
            return Some((
                text,
                run.iter().map(|name| &end[name.start..name.end]).collect(),
            ));
        }
        from = next;
    }
    None
}

/// What is said of `run`, the names `names` side by side, by what
/// follows the first: an `&` written onto a name, a box's text after a
/// space, a box beside a box, or one name with a space in it. The words
/// of the last go in brackets after the first's id, without classes.
fn said(run: &str, names: &[&str]) -> String {
    let rest = names[1..].join(" ");
    let bare = |name: &str| -> String {
        let end = name
            .find([':', '@', '[', '(', '{', '>', '"'])
            .unwrap_or(name.len());
        name[..end].to_owned()
    };
    if rest.contains('&') || names[0].ends_with('&') {
        format!(
            "`{run}`: an `&` stands apart from the names it joins (`A & B`), \
             and Mermaid refuses this line too"
        )
    } else if rest.contains(['[', ']', '(', ')', '{', '}', '>', '"']) {
        format!(
            "`{run}`: a box's text follows its name without a space between, \
             and Mermaid refuses this line too"
        )
    } else if names[0].contains(['[', '(', '{', '>', '"']) {
        format!(
            "`{run}`: boxes side by side want a link or an `&` between them, \
             and Mermaid refuses this line too"
        )
    } else {
        let words: Vec<String> = names.iter().map(|name| bare(name)).collect();
        let id = &words[0];
        let words = words.join(" ");
        format!(
            "`{run}` stands where one name goes: a box's name has no space, and \
             Mermaid refuses this line too; its words go in brackets, as \
             `{id}[{words}]`"
        )
    }
}

/// How a flowchart statement's `click … call` syntax reads: `None` when
/// `statement` is not a `click … call` statement, `Some(Ok(id))` when it has
/// a callback name with balanced parentheses, or `Some(Err(reason))` when
/// mermaid.js refuses it (mermaid-js/mermaid#9464, REQ-235) and mmdr would
/// otherwise turn it into a stray box named `click`.
pub fn parse_click_call(statement: &str) -> Option<Result<&str, String>> {
    let text = statement.trim();
    let rest = text.strip_prefix("click")?;
    if !rest.starts_with(char::is_whitespace) || !links(text).is_empty() {
        return None;
    }
    let rest = rest.trim_start();
    let (id, after_id) = rest.split_once(char::is_whitespace)?;
    let after_id = after_id.trim_start();
    let after_call = after_id.strip_prefix("call")?;
    if !after_call.is_empty() && !after_call.starts_with(char::is_whitespace) {
        return None;
    }
    let target = after_call.trim_start();
    if target.is_empty() {
        return Some(Err(format!(
            "`{text}`: `click ... call` needs a callback with parentheses, and \
             Mermaid refuses this line too; write `click {id} call callback()`"
        )));
    }
    // Find the `(` that opens the callback's arguments before any quote or `)`.
    let open = target.find(['(', ')', '"', '\'']);
    let Some(open) = open.filter(|&at| target.as_bytes()[at] == b'(') else {
        let name = target
            .split_whitespace()
            .next()
            .unwrap_or("")
            .split(['(', ')'])
            .next()
            .unwrap_or("");
        let suggestion = if name.is_empty() || name.starts_with(['"', '\'']) {
            format!("click {id} call callback()")
        } else {
            format!("click {id} call {name}()")
        };
        return Some(Err(format!(
            "`{text}`: `click ... call` needs parentheses after the callback name, \
             and Mermaid refuses this line too; write `{suggestion}`"
        )));
    };
    let callee = target[..open].trim();
    if callee.is_empty() || callee.chars().any(char::is_whitespace) {
        let name = callee
            .split_whitespace()
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or("callback");
        return Some(Err(format!(
            "`{text}`: `click ... call` needs a callback name immediately before \
             parentheses, and Mermaid refuses this line too; write \
             `click {id} call {name}()`"
        )));
    }
    // Check that the opening `(` has a matching `)` on this statement,
    // skipping `(` and `)` inside single- or double-quoted arguments.
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escape = false;
    for ch in target[open..].chars() {
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(Ok(id));
            }
        }
    }
    Some(Err(format!(
        "`{text}`: the `(` of `click ... call` is not closed, and Mermaid \
         refuses this line too"
    )))
}

/// The first line of the flowchart (or swimlane diagram) `body` that
/// mermaid.js refuses and mmdr would read otherwise, with what is said of
/// it: a box's name with a space (`D --> Order parts`, REQ-112) or a
/// `click … call` without matching parentheses (`click A call cb`,
/// REQ-235). `None` for a text of another kind. The statements start after
/// the header (`flowchart TD`), found and judged as [`crate::mermaid_head`]
/// has it, or on it where it names no kind and mmdr reads a flowchart's
/// line; lines in a directive over several lines, in comments, in
/// `accDescr { … }` and within quotes or brackets that run over several
/// lines are words, not statements.
pub fn wrong(body: &str) -> Option<(usize, String)> {
    use crate::mermaid_head::{Head, head_line, head_of, kind_of};
    let lines: Vec<&str> = body.split('\n').collect();
    let head = head_line(&lines)?;
    let headed = match kind_of(lines[head]) {
        Some("flowchart" | "graph" | "swimlane") => true,
        Some(_) => return None,
        None if head_of(lines[head]) == Head::Flowchart => false,
        None => return None,
    };
    let (mut directive, mut described) = (false, false);
    let mut open = (0usize, false);
    for (index, line) in lines.iter().enumerate().skip(head) {
        let trimmed = line.trim();
        if described {
            described = !trimmed.contains('}');
            continue;
        }
        if directive {
            directive = !trimmed.contains("}%%");
            continue;
        }
        if trimmed.starts_with("%%{") {
            directive = !trimmed.contains("}%%");
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        // A description over several lines: any words but a `}`.
        if trimmed
            .strip_prefix("accDescr")
            .is_some_and(|rest| rest.trim_start().starts_with('{'))
        {
            described = !trimmed.contains('}');
            continue;
        }
        // Words to the end of the line: a title, a description in one.
        let word = trimmed
            .split(|c: char| c.is_whitespace() || c == ':')
            .next()
            .unwrap_or("");
        if open == (0, false) && matches!(word, "accTitle" | "accDescr" | "title") {
            continue;
        }
        let mut parts = statements(line).into_iter();
        if index == head && headed {
            parts.next();
        }
        let was = open;
        open = carried(line, was);
        if was != (0, false) {
            continue;
        }
        for (start, end) in parts {
            let stmt = &line[start..end];
            if let Some(Err(reason)) = parse_click_call(stmt) {
                return Some((index, reason));
            }
            if open == (0, false)
                && let Some((run, names)) = side_by_side(stmt)
            {
                return Some((index, said(run, &names)));
            }
        }
    }
    None
}

/// Where `mark` stands in `text` outside quotes, double or single.
fn outside_quotes<'a>(text: &'a str, mark: &'a str) -> impl Iterator<Item = usize> + 'a {
    let mut quote: Option<char> = None;
    text.char_indices().filter_map(move |(at, c)| {
        match quote {
            Some(open) if c == open => {
                quote = None;
                return None;
            }
            Some(_) => return None,
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                return None;
            }
            None => {}
        }
        text[at..].starts_with(mark).then_some(at)
    })
}

/// The subgraphs written with a shape (`subgraph core@{ shape: hex }`),
/// which neither mermaid.js nor Omaspec draws yet (mermaid-js PR 8912):
/// each stays a frame, the shape kept for when one does (REQ-144). The
/// zero-based line of each, and its shape as written; a rectangle, which
/// a frame is, is none.
pub fn frame_shapes(body: &str) -> Vec<(usize, String)> {
    body.lines()
        .enumerate()
        .filter_map(|(at, line)| {
            let rest = line.trim_start().strip_prefix("subgraph")?;
            if !rest.starts_with(char::is_whitespace) {
                return None;
            }
            // The `@{ … }` outside quotes, its pairs split outside them.
            let open = outside_quotes(rest, "@{").next()?;
            let inside = &rest[open + 2..];
            let inside = &inside[..outside_quotes(inside, "}").next()?];
            let mut pairs = Vec::new();
            let mut from = 0;
            for comma in outside_quotes(inside, ",").chain([inside.len()]) {
                pairs.push(&inside[from..comma]);
                from = comma + 1;
            }
            let shape = pairs.into_iter().find_map(|pair| {
                let (key, value) = pair.split_once(':')?;
                (key.trim() == "shape").then(|| value.trim().trim_matches(['"', '\'']).to_owned())
            })?;
            // Mermaid's names of the rectangle a frame is already.
            let frame = ["rect", "rectangle", "proc", "process"];
            (!shape.is_empty() && !frame.contains(&shape.as_str())).then_some((at, shape))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-144: a subgraph's shape is told as drawn by nothing yet, on
    /// its line; a frame's own rectangle, a plain subgraph and a node's
    /// shape are not.
    #[test]
    fn a_subgraph_s_shape_is_told() {
        let code = "---\ntitle: Onion\n---\nflowchart TD\n  subgraph core@{ shape: hex, label: \"Core\" }\n    A\n  end\n  subgraph box@{ shape: rect }\n    B\n  end\n  subgraph plain\n    C@{ shape: hex }\n  end\n  subgraph p@{ shape: process }\n  end\n  subgraph q[\"Title @{ shape: hex }\"]\n  end\n  subgraph r@{ label: \"a, shape: hex\" }\n  end\n  subgraph s@{ label: 'b, shape: hex' }\n  end\n";
        let found: Vec<(usize, String)> = crate::lint::lint(code, crate::Language::Mermaid)
            .into_iter()
            .filter(|f| f.code == "frame-shape")
            .map(|f| (f.line, f.message))
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, 4, "{found:?}");
        assert!(found[0].1.contains("`hex`") && found[0].1.contains("stays a frame"));
    }

    fn said(body: &str) -> Option<usize> {
        wrong(body).map(|(line, _)| line)
    }

    #[test]
    fn a_name_with_a_space_is_refused_on_its_line() {
        assert_eq!(
            said("flowchart TD\n    A --> B\n    D --> Order parts\n"),
            Some(2)
        );
        assert_eq!(said("flowchart TD\n    Adjust again --> B\n"), Some(1));
        assert_eq!(said("graph LR\n    A --> B & Order parts\n"), Some(1));
        assert_eq!(said("flowchart TD\n    A --> B:Order parts\n"), Some(1));
        assert_eq!(
            said("flowchart TD\n    A[Start] --> Order parts --> C\n"),
            Some(1)
        );
        assert_eq!(said("flowchart TD\n    A --> B; C D\n"), Some(1));
        let (_, words) = wrong("flowchart TD\n    D --> Order parts\n").unwrap();
        assert!(words.contains("`Order parts`"), "{words}");
        assert!(words.contains("`Order[Order parts]`"), "{words}");
        // The whole run of words, and what else it is.
        let words = |body: &str| wrong(body).unwrap().1;
        assert!(
            words("flowchart TD\n    A --> Order many parts\n")
                .contains("`Order[Order many parts]`")
        );
        assert!(words("flowchart TD\n    A &B\n").contains("an `&` stands apart"));
        assert!(words("flowchart TD\n    A >some text]\n").contains("without a space between"));
        // By what follows the first name, and the words without classes.
        assert!(words("flowchart TD\n    A[x] B\n").contains("boxes side by side"));
        assert!(words("flowchart TD\n    A[x & y] B\n").contains("boxes side by side"));
        assert!(words("flowchart TD\n    A:::hot B --> C\n").contains("as `A[A B]`"));
        assert!(
            words("flowchart TD\n    Order parts:::hot --> C\n")
                .contains("as `Order[Order parts]`")
        );
        // A `>` in the words of a link, a `|` in a quoted label and a title
        // with an open bracket hide no line after them.
        assert_eq!(
            said("flowchart TD\n    A -- n>0 --> B\n    C --> Order parts\n"),
            Some(2)
        );
        assert_eq!(
            said("flowchart TD\n    A == n>0 ==> B\n    C --> Order parts\n"),
            Some(2)
        );
        assert_eq!(
            said("flowchart TD\n    A -->|\"a|b\"| B\n    C --> Order parts\n"),
            Some(2)
        );
        assert_eq!(
            said("flowchart TD\n    accTitle: Orders (draft\n    C --> Order parts\n"),
            Some(2)
        );
        assert_eq!(
            said("flowchart TD\n    accDescr: see (below\n    C --> Order parts\n"),
            Some(2)
        );
        // A label in bars with a `>` opens no box (it hid the rest), a
        // head as mmdr reads it, a flowchart without one, and swimlanes.
        assert_eq!(
            said("flowchart TD\n    A -->|n>0| B\n    C --> Order parts\n"),
            Some(2)
        );
        assert_eq!(said("Flowchart TD\n    A --> Order parts\n"), Some(1));
        assert_eq!(said("A --> Order parts\n"), Some(0));
        assert_eq!(
            said("swimlane-beta LR\n  subgraph shop [Shop]\n    A --> Order parts\n  end\n"),
            Some(2)
        );
        // Other kinds are not flowcharts.
        assert_eq!(said("sequenceDiagram\n    Order parts\n"), None);
    }

    /// REQ-235 (mermaid-js/mermaid#9464): `click A call cb` without matching
    /// parentheses is refused on the `click` line, not left to mmdr to draw
    /// as a stray box named `click`.
    #[test]
    fn click_call_without_parentheses_is_refused_on_its_line() {
        for (body, line, hint) in [
            (
                "flowchart TD\n  A --> B\n  click A call cb\n  B --> C\n",
                2,
                "`click A call cb()`",
            ),
            (
                "graph LR\n  A --> B\n  click A call cb \"Tooltip\"\n",
                2,
                "`click A call cb()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call cb \"see (docs)\"\n",
                2,
                "`click A call cb()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call cb %% (note)\n",
                2,
                "`click A call cb()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call cb(\n  B --> C\n",
                2,
                "not closed",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call cb(\"x\"\n",
                2,
                "not closed",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call cb)\n",
                2,
                "`click A call cb()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call\n",
                2,
                "`click A call callback()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call ()\n",
                2,
                "`click A call callback()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call \"Tooltip\"\n",
                2,
                "`click A call callback()`",
            ),
            (
                "flowchart TD\n  A --> B\n  click A call cb foo()\n",
                2,
                "`click A call cb()`",
            ),
            (
                "flowchart TD\n  A --> B; click A call cb\n",
                1,
                "`click A call cb()`",
            ),
            ("flowchart TD; click A call cb\n", 0, "`click A call cb()`"),
            (
                "flowchart TD\n  click call call cb\n",
                1,
                "`click call call cb()`",
            ),
            (
                "---\ntitle: Clicks\n---\nflowchart TD\n  subgraph S\n    A --> B\n    click A call cb\n  end\n",
                6,
                "`click A call cb()`",
            ),
            (
                "swimlane-beta LR\n  subgraph Shop\n    A --> B\n  end\n  click A call cb\n",
                4,
                "`click A call cb()`",
            ),
            ("A --> B\nclick A call cb\n", 1, "`click A call cb()`"),
        ] {
            let found = wrong(body).unwrap_or_else(|| panic!("expected refusal for:\n{body}"));
            assert_eq!(found.0, line, "{body}: {found:?}");
            assert!(found.1.contains(hint), "{body}: {}", found.1);
        }
        // Gantt allows `click taskId call callback` without parentheses, and
        // other diagram kinds are not flowcharts.
        for body in [
            "gantt\n  section S\n  Task :a1, 2026-01-01, 2d\n  click a1 call cb\n",
            "classDiagram\n  class A\n  click A call cb\n",
        ] {
            assert_eq!(wrong(body), None, "{body}");
        }
    }

    #[test]
    fn what_mermaid_reads_is_not_refused() {
        for body in [
            "flowchart TD\n    A[Order parts] --> B(Adjust again)\n",
            "flowchart TD\n    A -- Order parts --> B\n    A == Order parts ==> B\n",
            "flowchart TD\n    A -. Order parts .-> B\n    A -->|Order parts| B\n",
            "flowchart TD\n    A --> |Order parts| B\n    A --- |x y| B\n",
            "flowchart TD\n    A & B --> C & D\n    A&B --> C\n",
            "flowchart TD\n    A ~~~ B\n    A:::hot --> B\n",
            "flowchart TD\n    A ~~~B\n    C~~~ D\n    E~~~~F\n",
            "flowchart TD\n  accDescr {\n    1) Order parts\n    2) Ship them\n  }\n  A --> B\n",
            "flowchart TD\n    A -- n>0 --> B\n",
            "flowchart TD\n    A -->|a;b c| B\n    A -->|\"a|b\"| B\n",
            "flowchart TD\n    A>Order parts] --> B[/Adjust again/]\n",
            "flowchart TD\n    A((x y)) --> B{{x y}} --> C[(x y)] --> D([x y])\n",
            "flowchart TD\n    A[\"x y\"] --> B\n    A@{ shape: rect, label: \"x y\" } --> B\n",
            "flowchart TD\n    A e1@--> B\n    e1@{ animate: true }\n",
            "flowchart TD\n    subgraph Order parts\n    A --> B\n    end\n",
            "flowchart TD\n    subgraph S [Order parts]\n    direction LR\n    end\n",
            "flowchart TD\n    classDef hot fill:#f96,stroke:#333\n    class A,B hot\n",
            "flowchart TD\n    style A fill:#f9f,stroke-width:4px\n    linkStyle 0 stroke:#f00\n",
            "flowchart TD\n    click A \"https://example.org\" \"Order parts\"\n",
            "flowchart TD\n    click A href \"https://example.org\" \"call cb\" _blank\n",
            "flowchart TD\n    click A callback\n    click A callback \"Order parts\"\n",
            "flowchart TD\n    click A caller\n",
            "flowchart TD\n    click A call cb()\n    click A call cb( )\n",
            "flowchart TD\n    click A call cb(arg1, arg2) \"Order parts\"\n",
            "flowchart TD\n    click A call cb(\"a)b\") \"Tip\"\n",
            "flowchart TD\n    click A call my.ns.cb(f(1))\n",
            "flowchart TD\n    click A call cb ()\n",
            "flowchart TD\n    click call \"https://example.org\"\n    click call callback\n    click call call cb()\n",
            "flowchart TD\n    click -- call cb --> B\n    click[call cb] --> B\n",
            "flowchart TD\n    A[\"line 1\n    click A call cb\n    line 3\"] --> B\n",
            "flowchart TD\n    %% click A call cb\n    A --> B\n",
            "flowchart TD\n    accTitle: Order parts\n    accDescr: a b c\n",
            "flowchart TD\n    accDescr {\n      Order parts\n      Adjust again\n    }\n    A --> B\n",
            "flowchart TD\n    A[\"`Order\n    parts and more`\"] --> B\n",
            "flowchart TD\n    A@{\n      shape: rect\n      label: \"x y\"\n    }\n",
            "flowchart TD\n    %% Order parts here\n    A --> B %% a b c\n",
            "---\ntitle: Order parts\n---\nflowchart TD\n    A --> B\n",
            "%%{init: {\"flowchart\": {\"curve\": \"basis\"}}}%%\nflowchart TD\n    A --> B\n",
            "%%{init: {\n  \"theme\": \"forest\",\n  \"x\": { \"a b\": 1 }\n}}%%\nflowchart LR\n  A --> B\n",
            "flowchart TD\n    A --o B\n    A --x B\n    A <--> B\n    A -.- B\n    A === B\n",
            "flowchart TD\n    A -- x -- B\n    A --> B --> C\n",
            "flowchart TD\n    title Orders and parts\n    A --> B\n",
            "flowchart TD;\n    A-->B;\n",
            "graph TD\n    A [Order parts] --> B\n",
            "flowchart TD\n    A --> B\n    click A call cb('a)b;c')\n",
        ] {
            assert_eq!(wrong(body), None, "{body}");
        }
        // Single-quoted `(` inside `click ... call` must not hide a broken click on the next line.
        let after_squote =
            "flowchart TD\n  A --> B\n  click A call cb('a(b')\n  click B call broken\n";
        let found = wrong(after_squote).expect("broken click after single-quoted call");
        assert_eq!(found.0, 3, "{found:?}");
    }

    #[test]
    fn a_chain_is_cut_at_its_links() {
        let text = "a -->|don't| b --> c";
        let found: Vec<&str> = links(text).iter().map(|l| &text[l.start..l.end]).collect();
        assert_eq!(found, ["-->|don't|", "-->"]);
        let text = "A -- yes --> B -.-> C";
        let found: Vec<&str> = links(text).iter().map(|l| &text[l.start..l.end]).collect();
        assert_eq!(found, ["-- yes -->", "-.->"]);
    }

    #[test]
    fn link_ranks_follow_mermaid_length_rules() {
        let rank = |text: &str| {
            let found = links(text);
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            found[0].ranks
        };
        assert_eq!(rank("A --> B"), 1);
        assert_eq!(rank("A ---> B"), 2);
        assert_eq!(rank("A ----> B"), 3);
        assert_eq!(rank("A --- B"), 1);
        assert_eq!(rank("A ---- B"), 2);
        assert_eq!(rank("A ----- B"), 3);
        assert_eq!(rank("A ==> B"), 1);
        assert_eq!(rank("A ===> B"), 2);
        assert_eq!(rank("A ====> B"), 3);
        assert_eq!(rank("A === B"), 1);
        assert_eq!(rank("A ==== B"), 2);
        assert_eq!(rank("A -.-> B"), 1);
        assert_eq!(rank("A -..-> B"), 2);
        assert_eq!(rank("A -...-> B"), 3);
        assert_eq!(rank("A -.- B"), 1);
        assert_eq!(rank("A -..- B"), 2);
        assert_eq!(rank("A <--> B"), 1);
        assert_eq!(rank("A <---> B"), 2);
        assert_eq!(rank("A o--o B"), 1);
        assert_eq!(rank("A o---o B"), 2);
        assert_eq!(rank("A x--x B"), 1);
        assert_eq!(rank("A x---x B"), 2);
        assert_eq!(rank("A ~~~ B"), 1);
        assert_eq!(rank("A ~~~~ B"), 2);
        assert_eq!(rank("A ~~~~~ B"), 3);
        assert_eq!(rank("B ---->|No| E"), 3);
        assert_eq!(rank("B -- No ----> E"), 3);
        assert_eq!(rank("B == No ===> E"), 2);
        assert_eq!(rank("B -. No ..-> E"), 2);
        assert_eq!(rank("B -- No ---- E"), 2);
        let huge = format!("A {}> B", "-".repeat(100));
        assert_eq!(rank(&huge), MAX_RANKS);
    }
}
