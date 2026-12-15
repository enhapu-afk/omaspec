//! PlantUML's preprocessor, run on the body's lines before a parser sees
//! them: variables and expressions, `!if` and `!ifdef`, the old `!define`
//! macros, functions and procedures, `!while`, and the `%` built-ins that
//! need nothing from outside. It does no I/O: `!include` of a URL, every
//! `!theme` but `plain`, and the built-ins that read the clock, the
//! environment or files decline, naming the line. `!theme plain` expands
//! to the part of that theme the engines draw.
//!
//! A diagram without a `!` line and without a `%` built-in passes through
//! untouched. A line that a procedure or a macro writes carries the line of
//! the call, so a construct the parser declines there names the call.

mod builtin;
mod expr;

mod syntax;
#[cfg(test)]
mod tests;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use expr::{Arg, Expr, Op, Value};

use crate::Declined;
use crate::source::{self, Line};

use syntax::{
    args_of, block_end, callable_end, closing_paren, collect_balanced, fail, header, if_parts,
    is_assignment, macro_text, negate_value, params, parse_foreach, plain_theme, split_outside,
    split_word, unquote, unsupported_directive, whole_call,
};
/// Calls, `!if` and `!while` inside each other, and `!define`s inside
/// `!define`s.
const MAX_DEPTH: usize = 64;
/// Expressions evaluating inside each other, across calls: brackets around
/// a call that calls again add up, and each level is a frame of the stack.
/// A chain of operators runs in a loop and takes one level.
const MAX_EVAL: usize = 500;
/// Lines run, loops and calls included.
const MAX_STEPS: usize = 200_000;
/// Lines written.
const MAX_LINES: usize = 100_000;
/// Bytes in one written line or value.
const MAX_TEXT: usize = 1 << 20;
/// Bytes across all written lines.
const MAX_OUT_BYTES: usize = 16 << 20;
/// Largest run kept in [`LAST`].
const MAX_CACHED: usize = 1 << 20;
/// Files a diagram includes, and their bytes together.
const MAX_INCLUDES: usize = 256;
const MAX_INCLUDED: usize = 8 << 20;

/// Reads the files `!include` names. Omaspec's renderer gives one that
/// reads local files inside the project folder; without one, `!include`
/// declines.
pub trait Includes {
    /// The file `path` names, as written after `!include`, relative to the
    /// file `from` (by its key) or, for `None`, to the diagram itself. The
    /// error says why it cannot be read.
    fn read(&self, path: &str, from: Option<&str>) -> Result<Included, String>;

    /// The bytes of the picture file `path` names, as written in the text
    /// (`<img:logo.png>`), relative to the diagram. The error says why it
    /// cannot be read; without a reader of pictures none is read.
    fn picture(&self, path: &str) -> Result<Vec<u8>, String> {
        Err(format!("`{path}` is not read"))
    }
}

/// Why `path` of PlantUML's standard library (`<awslib/AWSCommon>`) is
/// not read: Omaspec does not ship the library. C4 and ArchiMate, which
/// it draws itself, are taken out before the preprocessor runs. Said
/// without reading anything, so lint says it too (REQ-115).
pub fn library_missing(path: &str) -> String {
    format!("`{path}` is in PlantUML's standard library, which Omaspec does not have")
}

/// A file read for `!include`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Included {
    /// Names the file whichever way it was written, for "only once".
    pub key: String,
    pub text: String,
}

/// A line after preprocessing; [`Owned::line`] lends it to a parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owned {
    pub no: usize,
    pub text: String,
    pub at: usize,
    pub indent: usize,
    pub blank_before: usize,
}

impl From<Line<'_>> for Owned {
    fn from(line: Line<'_>) -> Self {
        Owned {
            no: line.no,
            text: line.text.to_owned(),
            at: line.at,
            indent: line.indent,
            blank_before: line.blank_before,
        }
    }
}

impl Owned {
    pub fn line(&self) -> Line<'_> {
        Line {
            no: self.no,
            text: &self.text,
            at: self.at,
            indent: self.indent,
            blank_before: self.blank_before,
        }
    }
}

/// The lines a run was given, and what came of them.
type Kept = (Vec<Owned>, Result<Vec<Owned>, Declined>);

thread_local! {
    /// The last run without includes on this thread. Lint, outline, the
    /// checks and the drawing each read the same diagram, and a long
    /// `!while` would cost every one of them.
    static LAST: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// Runs the preprocessor on `lines`, reading `!include`s through
/// `includes`; `None` when there is nothing for it to do, so the lines stay
/// as they are.
pub fn run(
    lines: &[Line],
    includes: Option<&dyn Includes>,
) -> Result<Option<Vec<Owned>>, Declined> {
    if !lines
        .iter()
        .any(|line| line.text.starts_with('!') || calls_builtin(line.text))
    {
        return Ok(None);
    }
    // What a file holds may change between runs; the text alone may not.
    if includes.is_some() {
        return expand(lines, includes).map(Some);
    }
    let same = |kept: &[Owned]| {
        kept.len() == lines.len() && kept.iter().zip(lines).all(|(k, l)| k.line() == *l)
    };
    let kept = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|(kept, _)| same(kept))
            .map(|(_, result)| result.clone())
    });
    if let Some(result) = kept {
        return result.map(Some);
    }
    let result = expand(lines, None);
    let in_bytes: usize = lines.iter().map(|l| l.text.len()).sum();
    let out_bytes: usize = result
        .as_ref()
        .map_or(0, |out| out.iter().map(|l| l.text.len()).sum());
    if in_bytes.saturating_add(out_bytes) <= MAX_CACHED {
        let key = lines.iter().copied().map(Owned::from).collect();
        LAST.set(Some((key, result.clone())));
    }
    result.map(Some)
}

fn expand(lines: &[Line], includes: Option<&dyn Includes>) -> Result<Vec<Owned>, Declined> {
    let mut machine = Machine {
        includes,
        ..Machine::default()
    };
    let mut out = Out::default();
    machine.exec(lines, &mut Frame::default(), &mut out)?;
    Ok(out.lines)
}

/// Whether `text` has a `%name(`, which the preprocessor runs.
fn calls_builtin(text: &str) -> bool {
    text.match_indices('%').any(|(at, _)| {
        let rest = &text[at + 1..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        rest.starts_with(|c: char| c.is_ascii_alphabetic()) && rest[end..].starts_with('(')
    })
}

#[derive(Default)]
struct Machine<'i> {
    globals: HashMap<String, Value>,
    callables: HashMap<String, Rc<Callable>>,
    defines: HashMap<String, Rc<Define>>,
    steps: usize,
    depth: usize,
    evals: usize,
    includes: Option<&'i dyn Includes>,
    /// The keys of the files included so far.
    included: HashSet<String>,
    included_bytes: usize,
    /// The keys of the files being included, the innermost last.
    files: Vec<String>,
}

/// A `!function` or `!procedure`.
struct Callable {
    procedure: bool,
    /// `!unquoted`: arguments written in a line are text, not expressions.
    unquoted: bool,
    params: Vec<Param>,
    body: Body,
}

enum Body {
    Lines(Vec<Owned>),
    /// `!function $f($a) !return …` on one line: the expression and its line.
    Return(String, usize),
}

struct Param {
    name: String,
    /// The default as written: an expression, or text for a `!define`.
    default: Option<String>,
}

/// An old `!define` or `!definelong`; its text replaces its name.
struct Define {
    params: Option<Vec<Param>>,
    body: String,
}

#[derive(Default)]
struct Frame {
    /// `None` outside functions and procedures, where variables are global.
    locals: Option<HashMap<String, Value>>,
    /// Inside a function, which returns a value and writes no lines.
    function: bool,
    /// The line of the outermost call, which the written lines carry.
    call: Option<usize>,
}

enum Flow {
    Next,
    Return(Value),
}

#[derive(Default)]
struct Out {
    lines: Vec<Owned>,
    bytes: usize,
    /// Blank lines not yet given to a written line.
    blanks: usize,
}

impl Out {
    /// Writes `text` for `line`; a `%newline()` in it starts another line.
    fn write(&mut self, line: Line, call: Option<usize>, text: &str) -> Result<(), Declined> {
        let mut blanks = std::mem::take(&mut self.blanks) + line.blank_before;
        for part in text.split('\n') {
            let part = part.trim();
            if part.is_empty() {
                blanks += 1;
                continue;
            }
            if self.lines.len() >= MAX_LINES {
                return Err(fail(line.no, "the preprocessor writes too many lines"));
            }
            self.bytes = self.bytes.saturating_add(part.len());
            if self.bytes > MAX_OUT_BYTES {
                return Err(fail(line.no, "the preprocessor writes too much text"));
            }
            self.lines.push(Owned {
                no: call.unwrap_or(line.no),
                text: part.to_owned(),
                at: line.at,
                indent: line.indent,
                blank_before: std::mem::take(&mut blanks),
            });
        }
        self.blanks = blanks;
        Ok(())
    }
}

impl Machine<'_> {
    fn exec(&mut self, body: &[Line], frame: &mut Frame, out: &mut Out) -> Result<Flow, Declined> {
        let mut at = 0;
        while at < body.len() {
            let line = body[at];
            self.step(line.no)?;
            let Some(directive) = line.text.strip_prefix('!') else {
                self.text_line(line, frame, out)?;
                at += 1;
                continue;
            };
            out.blanks += line.blank_before;
            let (word, rest) = split_word(directive);
            match word.clone().as_str() {
                "if" | "ifdef" | "ifndef" => {
                    self.enter(line.no)?;
                    let (flow, next) = self.branch(body, at, frame, out)?;
                    self.depth -= 1;
                    if let Flow::Return(value) = flow {
                        return Ok(Flow::Return(value));
                    }
                    at = next;
                    continue;
                }
                "while" => {
                    let (flow, next) = self.exec_while(body, at, rest, frame, out)?;
                    if let Flow::Return(value) = flow {
                        return Ok(Flow::Return(value));
                    }
                    at = next;
                    continue;
                }
                "foreach" => {
                    let (flow, next) = self.foreach(body, at, rest, frame, out)?;
                    if let Flow::Return(value) = flow {
                        return Ok(Flow::Return(value));
                    }
                    at = next;
                    continue;
                }
                "function" | "procedure" | "unquoted" | "final" => {
                    at = self.define_callable(body, at)?;
                    continue;
                }
                "definelong" => {
                    at = self.exec_definelong(body, at, rest, line.no)?;
                    continue;
                }
                "return" => {
                    if !frame.function {
                        return Err(fail(line.no, "`!return` is only for a function"));
                    }
                    return Ok(Flow::Return(self.eval_text(rest, line.no, frame)?));
                }
                "define" => self.define(rest, None, line.no)?,
                "undef" => {
                    self.defines.remove(rest);
                }
                "global" | "local" => {
                    at = self.assign_balanced(
                        body,
                        at,
                        rest,
                        line.no,
                        frame,
                        Some(word == "global"),
                    )?;
                    continue;
                }
                "assert" => self.assert(rest, line.no, frame)?,
                "include" | "include_many" | "include_once" => {
                    self.include(&word, rest, line, frame, out)?;
                }
                "theme" => self.theme(rest, line, frame, out)?,
                "pragma" => self.exec_pragma(rest, line, frame, out)?,
                // Debug output, and the markers `!includesub` looks for.
                "log" | "dump_memory" | "startsub" | "endsub" => {}
                "elseif" | "else" | "endif" | "endwhile" | "endfor" | "endfunction"
                | "endprocedure" | "enddefinelong" => {
                    return Err(fail(line.no, format!("`!{word}` has no start")));
                }
                _ if is_assignment(directive) => {
                    at = self.assign_balanced(body, at, directive, line.no, frame, None)?;
                    continue;
                }
                _ => {
                    return Err(unsupported_directive(line.no, &word, directive));
                }
            }
            at += 1;
        }
        Ok(Flow::Next)
    }

    #[inline(never)]
    fn exec_while(
        &mut self,
        body: &[Line],
        at: usize,
        rest: &str,
        frame: &mut Frame,
        out: &mut Out,
    ) -> Result<(Flow, usize), Declined> {
        let no = body[at].no;
        let end = block_end(body, at, "while", "endwhile")?;
        self.enter(no)?;
        while self.eval_text(rest, no, frame)?.truthy() {
            self.step(no)?;
            if let Flow::Return(value) = self.exec(&body[at + 1..end], frame, out)? {
                self.depth -= 1;
                return Ok((Flow::Return(value), end + 1));
            }
        }
        self.depth -= 1;
        Ok((Flow::Next, end + 1))
    }

    #[inline(never)]
    fn exec_definelong(
        &mut self,
        body: &[Line],
        at: usize,
        rest: &str,
        no: usize,
    ) -> Result<usize, Declined> {
        let end = block_end(body, at, "definelong", "enddefinelong")?;
        let text: Vec<&str> = body[at + 1..end].iter().map(|l| l.text).collect();
        self.define(rest, Some(text.join("\n")), no)?;
        Ok(end + 1)
    }

    #[inline(never)]
    fn exec_pragma(
        &mut self,
        rest: &str,
        line: Line,
        frame: &Frame,
        out: &mut Out,
    ) -> Result<(), Declined> {
        let words: Vec<&str> = rest.split_whitespace().collect();
        match words[..] {
            // PlantUML's other engine for sequence diagrams, which
            // `&` needs there. Here one engine draws both.
            [name, value]
                if name.eq_ignore_ascii_case("teoz")
                    && ["true", "false", "on", "off"]
                        .iter()
                        .any(|v| value.eq_ignore_ascii_case(v)) =>
            {
                Ok(())
            }
            // The layout engine PlantUML takes (Graphviz, Smetana, ELK):
            [name, value]
                if name.eq_ignore_ascii_case("layout")
                    && (value.eq_ignore_ascii_case("elk.radial")
                        || value.eq_ignore_ascii_case("radial")) =>
            {
                let line = Line {
                    blank_before: 0,
                    ..line
                };
                out.write(line, frame.call, line.text)
            }
            // Omaspec lays every diagram out itself.
            [name, _] if name.eq_ignore_ascii_case("layout") => Ok(()),
            // How an activity diagram stacks its `elseif`s, and whether
            // a class diagram makes the packages between: handed on to
            // the diagram's frame (`common::Frame::line`).
            [name]
                if name.eq_ignore_ascii_case("useverticalif")
                    || name.eq_ignore_ascii_case("useintermediatepackages") =>
            {
                Ok(())
            }
            [name, value]
                if (name.eq_ignore_ascii_case("useverticalif")
                    || name.eq_ignore_ascii_case("useintermediatepackages"))
                    && ["true", "false", "on", "off"]
                        .iter()
                        .any(|v| value.eq_ignore_ascii_case(v)) =>
            {
                let line = Line {
                    blank_before: 0,
                    ..line
                };
                out.write(line, frame.call, line.text)
            }
            [name, ..]
                if name.eq_ignore_ascii_case("useverticalif")
                    || name.eq_ignore_ascii_case("useintermediatepackages") =>
            {
                Err(fail(line.no, format!("`!pragma {name}` is on or off")))
            }
            _ => Err(unsupported_directive(line.no, "pragma", rest)),
        }
    }

    #[inline(never)]
    fn foreach(
        &mut self,
        body: &[Line],
        at: usize,
        rest: &str,
        frame: &mut Frame,
        out: &mut Out,
    ) -> Result<(Flow, usize), Declined> {
        let no = body[at].no;
        let end = block_end(body, at, "foreach", "endfor")?;
        let (var, collection) = parse_foreach(rest, no)?;
        let items = match self.eval_text(collection, no, frame)? {
            Value::Array(items) => items,
            Value::Object(entries) => entries.into_iter().map(|(_, v)| v).collect(),
            Value::Str(s) if s.is_empty() => Vec::new(),
            other => vec![other],
        };
        self.enter(no)?;
        for item in items {
            self.step(no)?;
            self.store(var, item, frame, None);
            if let Flow::Return(value) = self.exec(&body[at + 1..end], frame, out)? {
                self.depth -= 1;
                return Ok((Flow::Return(value), end + 1));
            }
        }
        self.depth -= 1;
        Ok((Flow::Next, end + 1))
    }

    #[inline(never)]
    fn assign_balanced(
        &mut self,
        body: &[Line],
        at: usize,
        first: &str,
        no: usize,
        frame: &mut Frame,
        global: Option<bool>,
    ) -> Result<usize, Declined> {
        let (combined, next) = collect_balanced(body, at, first);
        self.assign(&combined, no, frame, global)?;
        Ok(next)
    }

    fn step(&mut self, no: usize) -> Result<(), Declined> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(fail(
                no,
                "the preprocessor runs too long; is a `!while` endless?",
            ));
        }
        Ok(())
    }

    fn enter(&mut self, no: usize) -> Result<(), Declined> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(fail(no, "the preprocessor nests too deep"));
        }
        Ok(())
    }

    /// Runs the branch of `!if`, `!elseif` or `!else` whose test holds; the
    /// flow and the index after `!endif`.
    fn branch(
        &mut self,
        body: &[Line],
        at: usize,
        frame: &mut Frame,
        out: &mut Out,
    ) -> Result<(Flow, usize), Declined> {
        let (mut heads, end) = if_parts(body, at)?;
        heads.push(end);
        for pair in heads.windows(2) {
            let head = body[pair[0]];
            let (word, rest) = split_word(&head.text[1..]);
            let taken = match word.as_str() {
                "if" | "elseif" => self.eval_text(rest, head.no, frame)?.truthy(),
                "ifdef" => self.defined(rest, frame),
                "ifndef" => !self.defined(rest, frame),
                _ => true,
            };
            if taken {
                let flow = self.exec(&body[pair[0] + 1..pair[1]], frame, out)?;
                return Ok((flow, end + 1));
            }
        }
        Ok((Flow::Next, end + 1))
    }

    /// `!ifdef A`, also `A || B` and `A && B`.
    fn defined(&self, names: &str, frame: &Frame) -> bool {
        names.split("||").any(|any| {
            any.split("&&").all(|name| {
                let name = name.trim();
                self.defines.contains_key(name)
                    || self.callables.contains_key(name)
                    || self.lookup(name, frame).is_some()
            })
        })
    }

    fn define_callable(&mut self, body: &[Line], at: usize) -> Result<usize, Declined> {
        let line = body[at];
        let mut rest = &line.text[1..];
        let mut unquoted = false;
        let procedure = loop {
            let (word, after) = split_word(rest);
            match word.as_str() {
                "unquoted" | "final" => {
                    unquoted |= word == "unquoted";
                    rest = after.strip_prefix('!').unwrap_or(after);
                }
                "function" => break false,
                "procedure" => break true,
                _ => {
                    return Err(fail(
                        line.no,
                        format!("`!{word}` needs `!function` or `!procedure`"),
                    ));
                }
            }
        };
        let (_, rest) = split_word(rest);
        let (name, params, tail) = header(rest, line.no)?;
        let (body, next) = if let Some(expr) = tail.strip_prefix("!return") {
            if procedure {
                return Err(fail(line.no, "a procedure returns nothing"));
            }
            (Body::Return(expr.trim().to_owned(), line.no), at + 1)
        } else if tail.is_empty() {
            let close = if procedure {
                "endprocedure"
            } else {
                "endfunction"
            };
            let end = callable_end(body, at, close)?;
            let lines = body[at + 1..end].iter().map(|&line| Owned::from(line));
            (Body::Lines(lines.collect()), end + 1)
        } else {
            return Err(fail(
                line.no,
                format!("`{tail}` after the parameters is not supported"),
            ));
        };
        self.callables.insert(
            name,
            Rc::new(Callable {
                procedure,
                unquoted,
                params,
                body,
            }),
        );
        Ok(next)
    }

    /// `!define NAME`, `!define NAME text`, `!define NAME(a, b) text`, and
    /// the head of a `!definelong` with its `long` body.
    fn define(&mut self, rest: &str, long: Option<String>, no: usize) -> Result<(), Declined> {
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(fail(no, "`!define` needs a name"));
        }
        let name = rest[..end].to_owned();
        let after = &rest[end..];
        let (params, text) = if after.starts_with('(') {
            let close =
                closing_paren(after, 0).ok_or_else(|| fail(no, format!("`{name}(` has no `)`")))?;
            (
                Some(params(&after[1..close], no)?),
                after[close + 1..].trim(),
            )
        } else {
            (None, after.trim())
        };
        let body = match long {
            Some(lines) if text.is_empty() => lines,
            Some(_) => return Err(fail(no, "`!definelong` takes its text on the next lines")),
            None => text.to_owned(),
        };
        self.defines.insert(name, Rc::new(Define { params, body }));
        Ok(())
    }

    /// `$x = expr` and `$x ?= expr`; `global` forces the scope.
    fn assign(
        &mut self,
        text: &str,
        no: usize,
        frame: &mut Frame,
        global: Option<bool>,
    ) -> Result<(), Declined> {
        let end = text
            .char_indices()
            .find(|&(at, c)| !(c.is_alphanumeric() || c == '_' || (at == 0 && c == '$')))
            .map_or(text.len(), |(at, _)| at);
        let name = &text[..end];
        let after = text[end..].trim_start();
        let (only_new, expr) = if let Some(expr) = after.strip_prefix("?=") {
            (true, expr)
        } else if let Some(expr) = after.strip_prefix('=')
            && !expr.starts_with('=')
        {
            (false, expr)
        } else {
            return Err(fail(no, format!("`!{name}` needs `=` and a value")));
        };
        if name.is_empty() || name == "$" {
            return Err(fail(no, "a variable needs a name"));
        }
        if only_new && self.lookup(name, frame).is_some() {
            return Ok(());
        }
        let value = self.eval_text(expr, no, frame)?;
        self.store(name, value, frame, global);
        Ok(())
    }

    /// Inside a function or procedure a variable is local, unless a global
    /// one of that name exists or `!global` says so.
    fn store(&mut self, name: &str, value: Value, frame: &mut Frame, global: Option<bool>) {
        match (&mut frame.locals, global) {
            (Some(locals), Some(false)) => {
                locals.insert(name.to_owned(), value);
            }
            (Some(locals), None)
                if locals.contains_key(name) || !self.globals.contains_key(name) =>
            {
                locals.insert(name.to_owned(), value);
            }
            _ => {
                self.globals.insert(name.to_owned(), value);
            }
        }
    }

    fn lookup(&self, name: &str, frame: &Frame) -> Option<Value> {
        frame
            .locals
            .as_ref()
            .and_then(|locals| locals.get(name))
            .or_else(|| self.globals.get(name))
            .cloned()
    }

    /// `!assert expr` or `!assert expr : "message"`.
    fn assert(&mut self, rest: &str, no: usize, frame: &mut Frame) -> Result<(), Declined> {
        let (test, message) = match split_outside(rest, ':') {
            Some((test, message)) => (test, Some(message.trim().trim_matches('"'))),
            None => (rest, None),
        };
        if self.eval_text(test, no, frame)?.truthy() {
            return Ok(());
        }
        Err(fail(
            no,
            match message {
                Some(message) => format!("`!assert` fails: {message}"),
                None => format!("`!assert {}` fails", test.trim()),
            },
        ))
    }

    /// `!theme plain`. Other names decline: Omaspec does not ship them,
    /// and PlantUML itself draws an error page for a theme it does not have.
    ///
    /// The lines are the part of `puml-theme-plain` the behavior diagrams
    /// draw. `$BGCOLOR`, `$FGCOLOR` and `$FONT_NAME` set before the theme
    /// are kept, as the theme checks them. Left out, because a diagram
    /// declines when a setting names something the engine does not draw:
    /// margins, padding, hyperlinks, monospaced and per-element font names,
    /// `LifelineStrategy`, `UseBetaStyle`, and the class, icon and stereotype
    /// skinparams.
    fn theme(
        &mut self,
        rest: &str,
        line: Line,
        frame: &mut Frame,
        out: &mut Out,
    ) -> Result<(), Declined> {
        if !rest.eq_ignore_ascii_case("plain") {
            return Err(fail(
                line.no,
                "the preprocessor's `!theme` is not supported yet",
            ));
        }
        let lines = plain_theme(line.no);
        self.enter(line.no)?;
        let flow = self.exec(&lines, frame, out)?;
        self.depth -= 1;
        if let Flow::Return(_) = flow {
            return Err(fail(line.no, "`!return` outside a function"));
        }
        Ok(())
    }

    /// `!include`, `!include_many` and `!include_once`: runs the file's lines
    /// here. They carry the line of the `!include`, and what declines in them
    /// names the file. As in PlantUML, `!include` takes a file once and
    /// `!include_once` declines a second time.
    fn include(
        &mut self,
        word: &str,
        rest: &str,
        line: Line,
        frame: &mut Frame,
        out: &mut Out,
    ) -> Result<(), Declined> {
        // The standard library is not there, with a folder or without;
        // without one nothing else is read, nor worked out.
        let written = unquote(rest.trim());
        if written.starts_with('<') {
            return Err(fail(line.no, library_missing(written)));
        }
        let Some(includes) = self.includes else {
            return Err(fail(
                line.no,
                format!("`!{word}` needs the diagram's folder; save the diagram first"),
            ));
        };
        let expanded = self.expand(rest, line.no, frame, 0)?;
        let target = unquote(&expanded);
        if target.is_empty() {
            return Err(fail(line.no, format!("`!{word}` needs a file")));
        }
        if target.starts_with('<') {
            return Err(fail(line.no, library_missing(target)));
        }
        if let Some((_, part)) = target.rsplit_once('!')
            && !part.contains(['/', '\\'])
        {
            return Err(fail(
                line.no,
                format!("including one diagram of a file (`!{part}`) is not supported yet"),
            ));
        }
        let from = self.files.last().map(String::as_str);
        let file = includes
            .read(target, from)
            .map_err(|reason| fail(line.no, reason))?;
        let again = !self.included.insert(file.key.clone());
        match word {
            "include" if again => return Ok(()),
            "include_once" if again => {
                return Err(fail(line.no, format!("`{target}` is already included")));
            }
            _ => {}
        }
        self.included_bytes += file.text.len();
        if self.included.len() > MAX_INCLUDES || self.included_bytes > MAX_INCLUDED {
            return Err(fail(line.no, "the diagram includes too much"));
        }
        let top = frame.call.unwrap_or(line.no);
        let in_file = |err: Declined| Declined {
            line: Some(top),
            reason: format!("in `{target}`: {}", err.reason),
            refused: err.refused,
        };
        let (_, lines) = source::body(&file.text).map_err(in_file)?;
        let lines: Vec<Line> = lines.into_iter().map(|l| Line { no: top, ..l }).collect();
        self.enter(line.no)?;
        self.files.push(file.key);
        let flow = self.exec(&lines, frame, out).map_err(in_file)?;
        self.files.pop();
        self.depth -= 1;
        if let Flow::Return(_) = flow {
            return Err(fail(
                top,
                format!("in `{target}`: `!return` outside a function"),
            ));
        }
        Ok(())
    }

    fn text_line(&mut self, line: Line, frame: &mut Frame, out: &mut Out) -> Result<(), Declined> {
        if frame.function {
            return Err(fail(
                line.no,
                "a function writes no lines; a procedure does",
            ));
        }
        if let Some((name, raw)) = whole_call(line.text) {
            if name == "%invoke_procedure" {
                return self.invoke_procedure(line, raw, frame, out);
            }
            if let Some(callable) = self.callables.get(name).filter(|c| c.procedure).cloned() {
                out.blanks += line.blank_before;
                let args = args_of(raw, callable.unquoted, line.no)?;
                let locals = self.bind(&callable, name, &args, line.no, frame)?;
                let mut inner = Frame {
                    locals: Some(locals),
                    function: false,
                    call: Some(frame.call.unwrap_or(line.no)),
                };
                self.enter(line.no)?;
                if let Body::Lines(lines) = &callable.body {
                    let lines: Vec<Line> = lines.iter().map(Owned::line).collect();
                    self.exec(&lines, &mut inner, out)?;
                }
                self.depth -= 1;
                return Ok(());
            }
        }
        let text = self.expand(line.text, line.no, frame, 0)?;
        out.write(line, frame.call, &text)
    }

    #[inline(never)]
    fn invoke_procedure(
        &mut self,
        line: Line,
        raw: &str,
        frame: &mut Frame,
        out: &mut Out,
    ) -> Result<(), Declined> {
        out.blanks += line.blank_before;
        let parsed = args_of(raw, false, line.no)?;
        if parsed.is_empty() {
            return Err(fail(line.no, "`%invoke_procedure` needs a procedure name"));
        }
        let target_name = self.eval(&parsed[0].expr, line.no, frame)?.to_string();
        let Some(callable) = self
            .callables
            .get(&target_name)
            .filter(|c| c.procedure)
            .cloned()
        else {
            return Err(fail(
                line.no,
                format!("there is no procedure `{target_name}`"),
            ));
        };
        let rest_args: Vec<Arg> = parsed
            .iter()
            .skip(1)
            .map(|a| {
                Ok(Arg {
                    name: a.name.clone(),
                    expr: Expr::Lit(self.eval(&a.expr, line.no, frame)?),
                })
            })
            .collect::<Result<_, Declined>>()?;
        let locals = self.bind(&callable, &target_name, &rest_args, line.no, frame)?;
        let mut inner = Frame {
            locals: Some(locals),
            function: false,
            call: Some(frame.call.unwrap_or(line.no)),
        };
        self.enter(line.no)?;
        if let Body::Lines(lines) = &callable.body {
            let lines: Vec<Line> = lines.iter().map(Owned::line).collect();
            self.exec(&lines, &mut inner, out)?;
        }
        self.depth -= 1;
        Ok(())
    }

    /// `text` with its variables, `!define`s and calls replaced.
    fn expand(
        &mut self,
        text: &str,
        no: usize,
        frame: &mut Frame,
        depth: usize,
    ) -> Result<String, Declined> {
        let mut out = String::with_capacity(text.len());
        let mut again = false;
        let mut at = 0;
        while let Some(c) = text[at..].chars().next() {
            let after = &text[at + c.len_utf8()..];
            let starts = match c {
                '$' | '%' => after.starts_with(|n: char| n.is_alphabetic() || n == '_'),
                _ => {
                    (c.is_alphabetic() || c == '_')
                        && !text[..at].ends_with(|p: char| p.is_alphanumeric() || p == '_')
                }
            };
            if !starts {
                out.push(c);
                at += c.len_utf8();
                continue;
            }
            let end = at
                + c.len_utf8()
                + after
                    .find(|n: char| !(n.is_alphanumeric() || n == '_'))
                    .unwrap_or(after.len());
            let name = &text[at..end];
            if text[end..].starts_with('(') && self.calls(name) {
                let close = closing_paren(text, end)
                    .ok_or_else(|| fail(no, format!("`{name}(` has no `)`")))?;
                let value =
                    self.call_in_text(name, &text[end + 1..close], no, frame, &mut again)?;
                out.push_str(&value);
                at = close + 1;
            } else {
                if let Some(mut value) = self.lookup(name, frame) {
                    let mut cur = end;
                    while matches!(value, Value::Object(_) | Value::Array(_)) {
                        if let Some(after_dot) = text[cur..].strip_prefix('.') {
                            let flen = after_dot
                                .find(|n: char| !(n.is_alphanumeric() || n == '_'))
                                .unwrap_or(after_dot.len());
                            if flen > 0
                                && let Ok(next_val) = value.field(&after_dot[..flen])
                            {
                                value = next_val;
                                cur += 1 + flen;
                                continue;
                            }
                        } else if let Some(after_br) = text[cur..].strip_prefix('[')
                            && let Some(close) = after_br.find(']')
                        {
                            let idx_text = &after_br[..close];
                            if let Ok(idx_val) = self.eval_text(idx_text, no, frame)
                                && let Ok(next_val) = value.index(&idx_val)
                            {
                                value = next_val;
                                cur += 1 + close + 1;
                                continue;
                            }
                        }
                        break;
                    }
                    out.push_str(&value.to_string());
                    at = cur;
                    if out.len() > MAX_TEXT {
                        return Err(fail(no, "a line grows too long in the preprocessor"));
                    }
                    continue;
                } else if let Some(define) = self.defines.get(name).filter(|d| d.params.is_none()) {
                    out.push_str(&define.body);
                    again = true;
                } else {
                    out.push_str(name);
                }
                at = end;
            }
            if out.len() > MAX_TEXT {
                return Err(fail(no, "a line grows too long in the preprocessor"));
            }
        }
        if again {
            if depth >= MAX_DEPTH {
                return Err(fail(no, "the `!define`s expand without end"));
            }
            return self.expand(&out, no, frame, depth + 1);
        }
        Ok(out)
    }

    /// Whether `name(` in a line is a call the preprocessor runs.
    fn calls(&self, name: &str) -> bool {
        name.starts_with('%')
            || self.callables.contains_key(name)
            || self.defines.get(name).is_some_and(|d| d.params.is_some())
    }

    fn call_in_text(
        &mut self,
        name: &str,
        raw: &str,
        no: usize,
        frame: &mut Frame,
        again: &mut bool,
    ) -> Result<String, Declined> {
        if let Some(callable) = self.callables.get(name).cloned() {
            if callable.procedure {
                return Err(fail(
                    no,
                    format!("the procedure `{name}` has to be alone on its line"),
                ));
            }
            let args = args_of(raw, callable.unquoted, no)?;
            return Ok(self.call(name, &args, no, frame)?.to_string());
        }
        if let Some(define) = self.defines.get(name).cloned() {
            *again = true;
            return macro_text(name, &define, raw, no);
        }
        let args = args_of(raw, false, no)?;
        Ok(self.call(name, &args, no, frame)?.to_string())
    }

    fn eval_text(&mut self, text: &str, no: usize, frame: &mut Frame) -> Result<Value, Declined> {
        let expr = expr::parse(text).map_err(|reason| fail(no, reason))?;
        self.eval(&expr, no, frame)
    }

    fn eval(&mut self, expr: &Expr, no: usize, frame: &mut Frame) -> Result<Value, Declined> {
        self.evals += 1;
        let value = if self.evals > MAX_EVAL {
            Err(fail(no, "an expression nests too deep in the preprocessor"))
        } else {
            self.eval_node(expr, no, frame)
        };
        self.evals -= 1;
        value
    }

    fn eval_node(&mut self, expr: &Expr, no: usize, frame: &mut Frame) -> Result<Value, Declined> {
        match expr {
            Expr::Lit(value) => Ok(value.clone()),
            Expr::Var(name) => self.eval_var(name, no, frame),
            Expr::Call(name, args) => self.call(name, args, no, frame),
            Expr::Array(items) => self.eval_array(items, no, frame),
            Expr::Object(entries) => self.eval_object(entries, no, frame),
            Expr::Field(target, key) => self.eval_field(target, key, no, frame),
            Expr::Index(target, idx) => self.eval_index(target, idx, no, frame),
            Expr::Neg(inner) => {
                let value = self.eval(inner, no, frame)?;
                negate_value(value, no)
            }
            Expr::Not(inner) => Ok(Value::from_bool(!self.eval(inner, no, frame)?.truthy())),
            Expr::Bin(..) => self.chain(expr, no, frame),
        }
    }

    #[inline(never)]
    fn eval_var(&self, name: &str, no: usize, frame: &Frame) -> Result<Value, Declined> {
        self.lookup(name, frame)
            .or_else(|| {
                self.defines
                    .get(name)
                    .filter(|d| d.params.is_none())
                    .map(|d| Value::Str(d.body.clone()))
            })
            .ok_or_else(|| fail(no, format!("`{name}` is not defined")))
    }

    #[inline(never)]
    fn eval_field(
        &mut self,
        target: &Expr,
        key: &str,
        no: usize,
        frame: &mut Frame,
    ) -> Result<Value, Declined> {
        let obj = self.eval(target, no, frame)?;
        obj.field(key).map_err(|reason| fail(no, reason))
    }

    #[inline(never)]
    fn eval_index(
        &mut self,
        target: &Expr,
        idx: &Expr,
        no: usize,
        frame: &mut Frame,
    ) -> Result<Value, Declined> {
        let col = self.eval(target, no, frame)?;
        let key = self.eval(idx, no, frame)?;
        col.index(&key).map_err(|reason| fail(no, reason))
    }

    #[inline(never)]
    fn eval_array(
        &mut self,
        items: &[Expr],
        no: usize,
        frame: &mut Frame,
    ) -> Result<Value, Declined> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(self.eval(item, no, frame)?);
        }
        Ok(Value::Array(out))
    }

    #[inline(never)]
    fn eval_object(
        &mut self,
        entries: &[(String, Expr)],
        no: usize,
        frame: &mut Frame,
    ) -> Result<Value, Declined> {
        let mut out = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            out.push((k.clone(), self.eval(v, no, frame)?));
        }
        Ok(Value::Object(out))
    }

    /// Operators from left to right, without going down the left side of
    /// the tree: `1 + 1 + …` is as deep as it is long.
    fn chain(&mut self, expr: &Expr, no: usize, frame: &mut Frame) -> Result<Value, Declined> {
        let mut rights = Vec::new();
        let mut first = expr;
        while let Expr::Bin(op, a, b) = first {
            rights.push((*op, b));
            first = a;
        }
        let mut value = self.eval(first, no, frame)?;
        for (op, b) in rights.into_iter().rev() {
            value = match op {
                Op::And => Value::from_bool(value.truthy() && self.eval(b, no, frame)?.truthy()),
                Op::Or => Value::from_bool(value.truthy() || self.eval(b, no, frame)?.truthy()),
                _ => {
                    let b = self.eval(b, no, frame)?;
                    let value = expr::binary(op, value, b).map_err(|reason| fail(no, reason))?;
                    if matches!(&value, Value::Str(s) if s.len() > MAX_TEXT) {
                        return Err(fail(no, "a value grows too long in the preprocessor"));
                    }
                    value
                }
            };
        }
        Ok(value)
    }

    /// Calls a function or a built-in and returns its value.
    fn call(
        &mut self,
        name: &str,
        args: &[Arg],
        no: usize,
        frame: &mut Frame,
    ) -> Result<Value, Declined> {
        if name.starts_with('%') {
            return self.builtin(name, args, no, frame);
        }
        let Some(callable) = self.callables.get(name).cloned() else {
            return Err(fail(no, format!("there is no function `{name}`")));
        };
        if callable.procedure {
            return Err(fail(no, format!("the procedure `{name}` returns nothing")));
        }
        let locals = self.bind(&callable, name, args, no, frame)?;
        let mut inner = Frame {
            locals: Some(locals),
            function: true,
            call: frame.call,
        };
        self.enter(no)?;
        let value = match &callable.body {
            Body::Return(text, line) => self.eval_text(text, *line, &mut inner)?,
            Body::Lines(lines) => {
                let lines: Vec<Line> = lines.iter().map(Owned::line).collect();
                match self.exec(&lines, &mut inner, &mut Out::default())? {
                    Flow::Return(value) => value,
                    Flow::Next => Value::Str(String::new()),
                }
            }
        };
        self.depth -= 1;
        if value.to_string().len() > MAX_TEXT {
            return Err(fail(no, format!("`{name}` returns too much text")));
        }
        Ok(value)
    }

    /// The parameters of a call, by position or by name, defaults filled in.
    fn bind(
        &mut self,
        callable: &Callable,
        name: &str,
        args: &[Arg],
        no: usize,
        frame: &mut Frame,
    ) -> Result<HashMap<String, Value>, Declined> {
        let params = &callable.params;
        let mut values: Vec<Option<Value>> = vec![None; params.len()];
        let mut next = 0;
        for arg in args {
            let slot = match &arg.name {
                Some(given) => params
                    .iter()
                    .position(|p| p.name == *given)
                    .ok_or_else(|| fail(no, format!("`{name}` has no parameter `{given}`")))?,
                None => {
                    next += 1;
                    next - 1
                }
            };
            if slot >= params.len() {
                return Err(fail(
                    no,
                    format!("`{name}` takes {} argument(s)", params.len()),
                ));
            }
            values[slot] = Some(self.eval(&arg.expr, no, frame)?);
        }
        let mut locals = HashMap::new();
        for (param, value) in params.iter().zip(values) {
            let value = match (value, &param.default) {
                (Some(value), _) => value,
                (None, Some(default)) => self.eval_text(default, no, frame)?,
                (None, None) => {
                    return Err(fail(no, format!("`{name}` needs `{}`", param.name)));
                }
            };
            locals.insert(param.name.clone(), value);
        }
        Ok(locals)
    }

    fn builtin(
        &mut self,
        name: &str,
        args: &[Arg],
        no: usize,
        frame: &mut Frame,
    ) -> Result<Value, Declined> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            if arg.name.is_some() {
                return Err(fail(no, format!("`{name}` takes no named arguments")));
            }
            values.push(self.eval(&arg.expr, no, frame)?);
        }
        let first = || values.first().map(Value::to_string).unwrap_or_default();
        Ok(match name {
            "%variable_exists" => Value::from_bool(self.lookup(&first(), frame).is_some()),
            "%function_exists" => {
                let wanted = first();
                Value::from_bool(self.callables.contains_key(&wanted) || builtin::knows(&wanted))
            }
            "%get_variable_value" => self
                .lookup(&first(), frame)
                .unwrap_or(Value::Str(String::new())),
            "%set_variable_value" => {
                let Some(value) = values.get(1).cloned() else {
                    return Err(fail(no, "`%set_variable_value` needs a name and a value"));
                };
                self.store(&first(), value, frame, None);
                Value::Str(String::new())
            }
            "%call_user_func" => {
                self.step(no)?;
                self.enter(no)?;
                let rest: Vec<Arg> = values
                    .iter()
                    .skip(1)
                    .map(|value| Arg {
                        name: None,
                        expr: Expr::Lit(value.clone()),
                    })
                    .collect();
                let value = self.call(&first(), &rest, no, frame);
                self.depth -= 1;
                value?
            }
            _ => builtin::call(name, &values).map_err(|reason| fail(no, reason))?,
        })
    }
}
