//! Preprocessor directive parsing, argument splitting, macro expansion, and plain theme.

use super::*;

/// Parses `$var in <expr>` from `!foreach $var in <expr>`.
pub(super) fn parse_foreach(rest: &str, no: usize) -> Result<(&str, &str), Declined> {
    let rest = rest.trim();
    let var_end = rest
        .find(|c: char| c.is_whitespace())
        .ok_or_else(|| fail(no, "`!foreach` needs `$var in <list>`"))?;
    let var = &rest[..var_end];
    if !var.starts_with('$') || var.len() < 2 {
        return Err(fail(no, "`!foreach` needs a `$variable` name"));
    }
    let after = rest[var_end..].trim_start();
    let Some(expr) = after
        .strip_prefix("in")
        .or_else(|| after.strip_prefix("IN"))
        .filter(|s| s.starts_with(char::is_whitespace))
    else {
        return Err(fail(no, "`!foreach` needs `in` before its list"));
    };
    Ok((var, expr.trim()))
}

/// Collects continuation lines when a JSON `{…}` or `[…]` assignment spans
/// multiple lines; returns the joined assignment text and the next index.
pub(super) fn collect_balanced(body: &[Line], at: usize, first: &str) -> (String, usize) {
    let mut text = first.to_owned();
    let mut next = at + 1;
    while delimiter_balance(&text) > 0 && next < body.len() {
        text.push(' ');
        text.push_str(body[next].text);
        next += 1;
    }
    (text, next)
}

fn delimiter_balance(text: &str) -> i32 {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut esc = false;
    for c in text.chars() {
        if esc {
            esc = false;
            continue;
        }
        if let Some(q) = quote {
            if c == '\\' {
                esc = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// The directive's word in lowercase, and what follows it, trimmed.
pub(super) fn split_word(text: &str) -> (String, &str) {
    let end = text
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .unwrap_or(text.len());
    (text[..end].to_ascii_lowercase(), text[end..].trim())
}

/// `$x = …`, `x ?= …`: a name, then `=` or `?=`.
pub(super) fn is_assignment(directive: &str) -> bool {
    let rest = directive.strip_prefix('$').unwrap_or(directive);
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let after = rest[end..].trim_start();
    end > 0 && (after.starts_with("?=") || (after.starts_with('=') && !after.starts_with("==")))
}

/// The heads of `!if`, `!elseif` and `!else` that start at `at`, and the
/// index of its `!endif`.
pub(super) fn if_parts(body: &[Line], at: usize) -> Result<(Vec<usize>, usize), Declined> {
    let mut heads = vec![at];
    let mut depth = 0usize;
    let mut after_else = false;
    for (index, line) in body.iter().enumerate().skip(at + 1) {
        let Some(directive) = line.text.strip_prefix('!') else {
            continue;
        };
        match split_word(directive).0.as_str() {
            "if" | "ifdef" | "ifndef" => depth += 1,
            "endif" if depth == 0 => return Ok((heads, index)),
            "endif" => depth -= 1,
            word @ ("elseif" | "else") if depth == 0 => {
                if after_else {
                    return Err(fail(line.no, format!("`!{word}` after `!else`")));
                }
                after_else = word == "else";
                heads.push(index);
            }
            _ => {}
        }
    }
    Err(fail(body[at].no, "`!if` has no `!endif`"))
}

/// The index of the `!close` that ends the block `!open` starts at `at`.
pub(super) fn block_end(
    body: &[Line],
    at: usize,
    open: &str,
    close: &str,
) -> Result<usize, Declined> {
    let mut depth = 0usize;
    for (index, line) in body.iter().enumerate().skip(at + 1) {
        let Some(directive) = line.text.strip_prefix('!') else {
            continue;
        };
        let word = split_word(directive).0;
        if word == open {
            depth += 1;
        } else if word == close {
            if depth == 0 {
                return Ok(index);
            }
            depth -= 1;
        }
    }
    Err(fail(body[at].no, format!("`!{open}` has no `!{close}`")))
}

/// The `!endfunction` or `!endprocedure` of the definition at `at`; another
/// definition inside it declines.
pub(super) fn callable_end(body: &[Line], at: usize, close: &str) -> Result<usize, Declined> {
    for (index, line) in body.iter().enumerate().skip(at + 1) {
        let Some(directive) = line.text.strip_prefix('!') else {
            continue;
        };
        match split_word(directive).0.as_str() {
            word if word == close => return Ok(index),
            "function" | "procedure" | "unquoted" | "final" => {
                return Err(fail(
                    line.no,
                    "a definition inside a definition is not supported",
                ));
            }
            _ => {}
        }
    }
    Err(fail(
        body[at].no,
        format!("the definition has no `!{close}`"),
    ))
}

/// `$name($a, $b = "x")` and what follows it.
pub(super) fn header(text: &str, no: usize) -> Result<(String, Vec<Param>, &str), Declined> {
    let open = text
        .find('(')
        .ok_or_else(|| fail(no, "a function needs `(` and its parameters"))?;
    let name = text[..open].trim();
    let valid = name
        .strip_prefix('$')
        .unwrap_or(name)
        .chars()
        .enumerate()
        .all(|(i, c)| c.is_alphabetic() || c == '_' || (i > 0 && c.is_alphanumeric()));
    if name.is_empty() || name == "$" || !valid {
        return Err(fail(no, format!("`{name}` is no function name")));
    }
    let close = closing_paren(text, open).ok_or_else(|| fail(no, "a `(` is not closed"))?;
    Ok((
        name.to_owned(),
        params(&text[open + 1..close], no)?,
        text[close + 1..].trim(),
    ))
}

pub(super) fn params(text: &str, no: usize) -> Result<Vec<Param>, Declined> {
    split_args(text)
        .into_iter()
        .map(|param| {
            let (name, default) = match split_outside(param, '=') {
                Some((name, default)) => (name.trim(), Some(default.trim().to_owned())),
                None => (param, None),
            };
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(fail(no, format!("`{param}` is no parameter")));
            }
            // As in PlantUML: `$x`, `x`, `$x_1`.
            let bare = name.strip_prefix('$').unwrap_or(name);
            if !bare.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(fail(no, format!("`{name}` is no parameter name")));
            }
            Ok(Param {
                name: name.to_owned(),
                default,
            })
        })
        .collect()
}

/// The arguments written in a line: text for `!unquoted`, else expressions.
pub(super) fn args_of(raw: &str, unquoted: bool, no: usize) -> Result<Vec<Arg>, Declined> {
    let parts = split_args(raw);
    if parts.len() > 256 {
        return Err(fail(no, "a call is given too many arguments"));
    }
    parts
        .into_iter()
        .map(|arg| {
            if unquoted {
                return Ok(Arg {
                    name: None,
                    expr: Expr::Lit(Value::Str(unquote(arg).to_owned())),
                });
            }
            expr::parse_arg(arg).map_err(|reason| fail(no, reason))
        })
        .collect()
}

/// The text of a `!define` with parameters, its arguments put in.
pub(super) fn macro_text(
    name: &str,
    define: &Define,
    raw: &str,
    no: usize,
) -> Result<String, Declined> {
    let params = define.params.as_deref().unwrap_or_default();
    let args = split_args(raw);
    if args.len() > params.len() {
        return Err(fail(
            no,
            format!("`{name}` takes {} argument(s)", params.len()),
        ));
    }
    let mut values = HashMap::new();
    for (index, param) in params.iter().enumerate() {
        let value = match (args.get(index), &param.default) {
            (Some(arg), _) => (*arg).to_owned(),
            (None, Some(default)) => unquote(default).to_owned(),
            (None, None) => return Err(fail(no, format!("`{name}` needs `{}`", param.name))),
        };
        values.insert(param.name.as_str(), value);
    }
    let mut out = String::with_capacity(define.body.len());
    let body = &define.body;
    let mut at = 0;
    while let Some(c) = body[at..].chars().next() {
        let starts = (c.is_alphabetic() || c == '_' || c == '$')
            && !body[..at].ends_with(|p: char| p.is_alphanumeric() || p == '_');
        if !starts {
            out.push(c);
            at += c.len_utf8();
            continue;
        }
        let end = at
            + c.len_utf8()
            + body[at + c.len_utf8()..]
                .find(|n: char| !(n.is_alphanumeric() || n == '_'))
                .unwrap_or(body.len() - at - c.len_utf8());
        let word = &body[at..end];
        out.push_str(values.get(word).map_or(word, String::as_str));
        if out.len() > MAX_TEXT {
            return Err(fail(no, "a line grows too long in the preprocessor"));
        }
        at = end;
    }
    Ok(out.replace("##", ""))
}

/// `name(args)` that is the whole line: the name and the raw arguments.
pub(super) fn whole_call(text: &str) -> Option<(&str, &str)> {
    let open = text.find('(')?;
    let name = &text[..open];
    let bare = name.strip_prefix(['$', '%']).unwrap_or(name);
    if bare.is_empty() || !bare.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let close = closing_paren(text, open)?;
    (close == text.len() - 1).then(|| (name, &text[open + 1..close]))
}

/// The index of the `)` that closes the `(` at `open`. Quotes hide
/// parentheses; a `'` counts as a quote only where an argument starts.
pub(super) fn closing_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut last = '(';
    for (index, c) in text[open..].char_indices() {
        let index = open + index;
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' => quote = Some('"'),
            '\'' if matches!(last, '(' | ',') => quote = Some('\''),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        if !c.is_whitespace() {
            last = c;
        }
    }
    None
}

/// The arguments in `text`, split at the commas outside quotes and
/// parentheses, trimmed. No text is no argument.
pub(super) fn split_args(text: &str) -> Vec<&str> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (index, c) in text.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' => quote = Some('"'),
            '\'' if text[start..index].trim().is_empty() => quote = Some('\''),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    out.push(text[start..].trim());
    out
}

/// `text` split at the first `sep` outside quotes.
pub(super) fn split_outside(text: &str, sep: char) -> Option<(&str, &str)> {
    let mut quote: Option<char> = None;
    for (index, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == sep => return Some((&text[..index], &text[index + 1..])),
            None => {}
        }
    }
    None
}

/// `"text"` or `'text'` without its quotes.
pub(super) fn unquote(text: &str) -> &str {
    let text = text.trim();
    for q in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(q).and_then(|t| t.strip_suffix(q)) {
            return inner;
        }
    }
    text
}

pub(super) fn fail(line: usize, reason: impl Into<String>) -> Declined {
    Declined::at(line, reason)
}

#[inline(never)]
pub(super) fn negate_value(value: Value, no: usize) -> Result<Value, Declined> {
    let n = value
        .number()
        .and_then(i64::checked_neg)
        .ok_or_else(|| fail(no, format!("`-` needs a number, not `{value}`")))?;
    Ok(Value::Int(n))
}

#[inline(never)]
pub(super) fn unsupported_directive(line: usize, word: &str, directive: &str) -> Declined {
    let shown: String = if word.is_empty() {
        directive.chars().take(20).collect()
    } else {
        word.to_owned()
    };
    fail(
        line,
        format!("the preprocessor's `!{shown}` is not supported yet"),
    )
}

/// The plain theme's lines, each carrying the `!theme` line so a decline
/// there names the call.
pub(super) fn plain_theme(no: usize) -> Vec<Line<'static>> {
    PLAIN_THEME
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|text| Line {
            no,
            text,
            at: 0,
            indent: 0,
            blank_before: 0,
        })
        .collect()
}

/// What Omaspec draws of PlantUML's `plain` theme. The variables are the
/// theme's own, so a diagram can set them first.
const PLAIN_THEME: &str = r#"
!$THEME = "plain"
!if %not(%variable_exists("$BGCOLOR"))
!$BGCOLOR = "white"
!endif
!if %not(%variable_exists("$FGCOLOR"))
!$FGCOLOR = "black"
!endif
!ifndef $FONT_NAME
!$FONT_NAME = "Verdana"
!endif
<style>
root {
BackgroundColor $BGCOLOR
FontColor $FGCOLOR
FontName $FONT_NAME
LineColor $FGCOLOR
LineThickness 1
}
document {
title {
FontSize 22
}
}
</style>
skinparam BackgroundColor $BGCOLOR
skinparam DefaultFontName $FONT_NAME
skinparam Shadowing false
skinparam ArrowColor $FGCOLOR
skinparam SequenceLifeLineBorderColor $FGCOLOR
skinparam State {
BackgroundColor $BGCOLOR
BorderColor $FGCOLOR
}
skinparam Activity {
BackgroundColor $BGCOLOR
BarColor $FGCOLOR
BorderColor $FGCOLOR
FontColor $FGCOLOR
}
skinparam Note {
FontColor $FGCOLOR
}
"#;
