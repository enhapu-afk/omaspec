//! The `%` built-ins that need nothing from outside the diagram. Those that
//! read the clock, the environment, files or chance (`%date`, `%getenv`,
//! `%load_json`, `%random`, …) are not here, so they decline.

use super::expr::Value;

/// The pure built-ins, by name.
const NAMES: [&str; 22] = [
    "%strlen",
    "%substr",
    "%strpos",
    "%upper",
    "%lower",
    "%intval",
    "%string",
    "%boolval",
    "%not",
    "%true",
    "%false",
    "%chr",
    "%ord",
    "%dec2hex",
    "%hex2dec",
    "%newline",
    "%size",
    "%splitstr",
    "%splitstr_regex",
    "%get_all_theme",
    "%get_all_stdlib",
    "%json_key_exists",
];

/// Whether `name` is a pure built-in.
pub fn knows(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Runs the pure built-in `name`; the error says what is wrong.
pub fn call(name: &str, args: &[Value]) -> Result<Value, String> {
    let arity = |counts: &[usize]| {
        if counts.contains(&args.len()) {
            Ok(())
        } else {
            let wanted: Vec<String> = counts.iter().map(usize::to_string).collect();
            Err(format!(
                "`{name}` takes {} argument(s), not {}",
                wanted.join(" or "),
                args.len()
            ))
        }
    };
    let number = |value: &Value| {
        value
            .number()
            .ok_or_else(|| format!("`{name}` needs a number, not `{value}`"))
    };
    Ok(match name {
        "%strlen" => {
            arity(&[1])?;
            Value::Int(count(&args[0].to_string()))
        }
        "%size" => {
            arity(&[1])?;
            match &args[0] {
                Value::Array(items) => Value::Int(i64::try_from(items.len()).unwrap_or(i64::MAX)),
                Value::Object(entries) => {
                    Value::Int(i64::try_from(entries.len()).unwrap_or(i64::MAX))
                }
                other => Value::Int(count(&other.to_string())),
            }
        }
        "%substr" => {
            arity(&[2, 3])?;
            let text = args[0].to_string();
            let start = usize::try_from(number(&args[1])?).unwrap_or(0);
            let chars = text.chars().skip(start);
            Value::Str(match args.get(2) {
                Some(len) => chars
                    .take(usize::try_from(number(len)?).unwrap_or(0))
                    .collect(),
                None => chars.collect(),
            })
        }
        "%strpos" => {
            arity(&[2])?;
            let (text, part) = (args[0].to_string(), args[1].to_string());
            Value::Int(text.find(&part).map_or(-1, |at| count(&text[..at])))
        }
        "%upper" => {
            arity(&[1])?;
            Value::Str(args[0].to_string().to_uppercase())
        }
        "%lower" => {
            arity(&[1])?;
            Value::Str(args[0].to_string().to_lowercase())
        }
        "%intval" => {
            arity(&[1])?;
            Value::Int(number(&args[0])?)
        }
        "%string" => {
            arity(&[1])?;
            Value::Str(args[0].to_string())
        }
        "%boolval" => {
            arity(&[1])?;
            Value::from_bool(match &args[0] {
                Value::Int(n) => *n != 0,
                Value::Str(s) => {
                    s.eq_ignore_ascii_case("true") || s.trim().parse::<i64>().is_ok_and(|n| n != 0)
                }
                Value::Array(a) => !a.is_empty(),
                Value::Object(o) => !o.is_empty(),
            })
        }
        "%not" => {
            arity(&[1])?;
            Value::from_bool(!args[0].truthy())
        }
        "%true" => {
            arity(&[0])?;
            Value::Int(1)
        }
        "%false" => {
            arity(&[0])?;
            Value::Int(0)
        }
        "%chr" => {
            arity(&[1])?;
            let code = number(&args[0])?;
            let c = u32::try_from(code)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| format!("`{code}` is no character"))?;
            Value::Str(c.to_string())
        }
        "%ord" => {
            arity(&[1])?;
            let c = args[0]
                .to_string()
                .chars()
                .next()
                .ok_or_else(|| "`%ord` needs a character".to_owned())?;
            Value::Int(i64::from(u32::from(c)))
        }
        "%dec2hex" => {
            arity(&[1])?;
            Value::Str(format!("{:x}", number(&args[0])?))
        }
        "%hex2dec" => {
            arity(&[1])?;
            let text = args[0].to_string();
            Value::Int(
                i64::from_str_radix(text.trim(), 16)
                    .map_err(|_| format!("`{text}` is no hexadecimal number"))?,
            )
        }
        "%newline" => {
            arity(&[0])?;
            Value::Str("\n".into())
        }
        "%splitstr" => {
            arity(&[2])?;
            let text = args[0].to_string();
            let sep = args[1].to_string();
            if text.is_empty() {
                Value::Array(Vec::new())
            } else if sep.is_empty() {
                Value::Array(text.chars().map(|c| Value::Str(c.to_string())).collect())
            } else {
                Value::Array(text.split(&sep).map(|p| Value::Str(p.to_owned())).collect())
            }
        }
        "%splitstr_regex" => {
            arity(&[2])?;
            let text = args[0].to_string();
            let pat = args[1].to_string();
            Value::Array(
                split_regex(&text, &pat)
                    .into_iter()
                    .map(Value::Str)
                    .collect(),
            )
        }
        "%get_all_theme" => {
            arity(&[0])?;
            Value::Array(vec![Value::Str("plain".into())])
        }
        "%get_all_stdlib" => {
            arity(&[0])?;
            Value::Array(vec![
                Value::Str("C4".into()),
                Value::Str("archimate".into()),
            ])
        }
        "%json_key_exists" => {
            arity(&[2])?;
            let key = args[1].to_string();
            let exists = matches!(&args[0], Value::Object(entries) if entries.iter().any(|(k, _)| k == &key));
            Value::from_bool(exists)
        }
        _ => return Err(format!("the built-in `{name}` is not supported yet")),
    })
}

/// Lightweight regex splitter supporting `|`, character classes `[...]`,
/// `\s`/`\d`/`\w`, escapes `\.`, and `+`/`*`/`?` quantifiers without adding
/// an external regex dependency to `omaspec-uml`.
fn split_regex(text: &str, pattern: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let alts: Vec<Vec<Atom>> = split_alts(pattern).into_iter().map(parse_atoms).collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        if let Some(len) = alts
            .iter()
            .filter_map(|seq| match_seq(&chars[i..], seq))
            .filter(|&len| len > 0)
            .max()
        {
            out.push(chars[start..i].iter().collect());
            i += len;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(chars[start..].iter().collect());
    out
}

#[derive(Clone)]
enum Matcher {
    Any,
    Literal(char),
    Space,
    Digit,
    Word,
    Class { negated: bool, chars: Vec<char> },
}

impl Matcher {
    fn matches(&self, c: char) -> bool {
        match self {
            Matcher::Any => c != '\n',
            Matcher::Literal(ch) => c == *ch,
            Matcher::Space => c.is_whitespace(),
            Matcher::Digit => c.is_ascii_digit(),
            Matcher::Word => c.is_alphanumeric() || c == '_',
            Matcher::Class { negated, chars } => chars.contains(&c) ^ *negated,
        }
    }
}

#[derive(Clone)]
struct Atom {
    matcher: Matcher,
    min: usize,
    max: usize,
}

fn split_alts(pattern: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_class = false;
    let mut esc = false;
    let mut start = 0;
    for (i, c) in pattern.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        match c {
            '\\' => esc = true,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '|' if !in_class => {
                parts.push(&pattern[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&pattern[start..]);
    parts
}

fn parse_atoms(pat: &str) -> Vec<Atom> {
    let chars: Vec<char> = pat.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let matcher = match chars[i] {
            '\\' if i + 1 < chars.len() => {
                i += 1;
                match chars[i] {
                    's' => Matcher::Space,
                    'd' => Matcher::Digit,
                    'w' => Matcher::Word,
                    other => Matcher::Literal(other),
                }
            }
            '[' => {
                i += 1;
                let negated = chars.get(i) == Some(&'^');
                if negated {
                    i += 1;
                }
                let mut set = Vec::new();
                while i < chars.len() && chars[i] != ']' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                        match chars[i] {
                            's' => set.extend([' ', '\t', '\n', '\r']),
                            'd' => set.extend('0'..='9'),
                            'w' => {
                                set.extend('a'..='z');
                                set.extend('A'..='Z');
                                set.extend('0'..='9');
                                set.push('_');
                            }
                            other => set.push(other),
                        }
                    } else if i + 2 < chars.len() && chars[i + 1] == '-' && chars[i + 2] != ']' {
                        for c in chars[i]..=chars[i + 2] {
                            set.push(c);
                        }
                        i += 2;
                    } else {
                        set.push(chars[i]);
                    }
                    i += 1;
                }
                Matcher::Class {
                    negated,
                    chars: set,
                }
            }
            '.' => Matcher::Any,
            c => Matcher::Literal(c),
        };
        i += 1;
        let (min, max) = match chars.get(i) {
            Some('+') => {
                i += 1;
                (1, usize::MAX)
            }
            Some('*') => {
                i += 1;
                (0, usize::MAX)
            }
            Some('?') => {
                i += 1;
                (0, 1)
            }
            _ => (1, 1),
        };
        out.push(Atom { matcher, min, max });
    }
    out
}

fn match_seq(chars: &[char], atoms: &[Atom]) -> Option<usize> {
    let Some((first, rest)) = atoms.split_first() else {
        return Some(0);
    };
    let mut count = 0;
    while count < first.max && count < chars.len() && first.matcher.matches(chars[count]) {
        count += 1;
    }
    for take in (first.min..=count).rev() {
        if let Some(tail) = match_seq(&chars[take..], rest) {
            return Some(take + tail);
        }
    }
    None
}

fn count(text: &str) -> i64 {
    i64::try_from(text.chars().count()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> Value {
        Value::Str(text.into())
    }

    #[test]
    fn strings_numbers_and_arity() {
        assert_eq!(call("%strlen", &[s("héllo")]), Ok(Value::Int(5)));
        assert_eq!(
            call("%substr", &[s("abcdef"), Value::Int(2), Value::Int(3)]),
            Ok(s("cde"))
        );
        assert_eq!(call("%substr", &[s("abc"), Value::Int(9)]), Ok(s("")));
        assert_eq!(call("%strpos", &[s("äbc"), s("c")]), Ok(Value::Int(2)));
        assert_eq!(call("%strpos", &[s("abc"), s("x")]), Ok(Value::Int(-1)));
        assert_eq!(call("%upper", &[s("a")]), Ok(s("A")));
        assert_eq!(call("%intval", &[s(" 42 ")]), Ok(Value::Int(42)));
        assert!(call("%intval", &[s("x")]).is_err());
        assert_eq!(call("%boolval", &[s("TRUE")]), Ok(Value::Int(1)));
        assert_eq!(call("%dec2hex", &[Value::Int(255)]), Ok(s("ff")));
        assert_eq!(call("%hex2dec", &[s("ff")]), Ok(Value::Int(255)));
        assert_eq!(call("%chr", &[Value::Int(65)]), Ok(s("A")));
        assert_eq!(call("%ord", &[s("A")]), Ok(Value::Int(65)));
        assert!(call("%upper", &[]).is_err());
        assert!(call("%date", &[]).is_err());
        assert!(knows("%newline") && !knows("%getenv"));
    }
}
