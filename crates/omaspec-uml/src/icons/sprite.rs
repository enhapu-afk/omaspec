//! PlantUML's sprites: small gray pictures a diagram defines
//! (`sprite $bolt [16x16/16] { … }`) and puts into its text (`<$bolt>`,
//! `<$bolt*2>`, `<$bolt,color=red>`). They are drawn in the text's color,
//! each pixel as dark as its level says (`0` is the page), so they read in
//! any theme as the words do.
//!
//! The definitions are taken out after the preprocessor has run, and each
//! use is written into the text with its pixels
//! (`<$:16x16:00F…>`), so a label carries its sprite wherever it is
//! measured and drawn. The forms read are those of `-encodesprite`: 16
//! levels a hex digit for each pixel, 8 levels two rows to a character and
//! 4 levels three, and each of them compressed (`z`, raw deflate of a byte
//! a pixel, in PlantUML's 64 letters). SVG and color sprites decline.

use std::collections::HashMap;

use crate::Declined;
use crate::preprocess::Owned;
use crate::source::Line;

/// PlantUML's letters for six bits, in order.
const LETTERS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
/// The most pixels a sprite may have.
const MAX_PIXELS: usize = 256 * 256;
/// The most inline sprite hex bytes expanded across one diagram.
const MAX_INLINED: usize = 8 << 20;

/// A sprite's pixels: how dark each is, 0 (the page) to 15 (the ink),
/// or an inline SVG sprite (`svg` carries its viewBox and sanitized body).
#[derive(Debug, Clone, PartialEq)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub levels: Vec<u8>,
    pub svg: Option<SvgSprite>,
}

/// An SVG sprite (`sprite $name <svg ...>...</svg>`).
#[derive(Debug, Clone, PartialEq)]
pub struct SvgSprite {
    pub view: (f32, f32),
    pub body: String,
}

impl Sprite {
    /// How a use carries it in the text: `16x16:` and a hex digit a pixel,
    /// or `svg:WxH:VWxVH:<hex-utf8-body>` for an SVG sprite.
    fn inline(&self) -> String {
        if let Some(svg) = &self.svg {
            let mut hex = String::with_capacity(svg.body.len() * 2);
            for b in svg.body.as_bytes() {
                use std::fmt::Write as _;
                let _ = write!(hex, "{b:02x}");
            }
            let vw = (svg.view.0.round() as usize).max(1);
            let vh = (svg.view.1.round() as usize).max(1);
            return format!("svg:{}x{}:{vw}x{vh}:{hex}", self.width, self.height);
        }
        let hex: String = self
            .levels
            .iter()
            .map(|&v| char::from_digit(u32::from(v.min(15)), 16).unwrap_or('0'))
            .collect();
        format!("{}x{}:{hex}", self.width, self.height)
    }

    /// The sprite a use carries (`16x16:00F…` or `svg:…`), as [`Self::inline`] wrote it.
    pub fn read_inline(text: &str) -> Option<Sprite> {
        if let Some(rest) = text.strip_prefix("svg:") {
            let mut parts = rest.splitn(3, ':');
            let (size, view, hex) = (parts.next()?, parts.next()?, parts.next()?);
            let (w, h) = size.split_once('x')?;
            let (vw, vh) = view.split_once('x')?;
            let (width, height): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
            let (vw, vh): (usize, usize) = (vw.parse().ok()?, vh.parse().ok()?);
            if width == 0 || height == 0 || vw == 0 || vh == 0 || !hex.len().is_multiple_of(2) {
                return None;
            }
            let mut bytes = Vec::with_capacity(hex.len() / 2);
            let raw = hex.as_bytes();
            for pair in raw.chunks_exact(2) {
                let hi = (pair[0] as char).to_digit(16)? as u8;
                let lo = (pair[1] as char).to_digit(16)? as u8;
                bytes.push((hi << 4) | lo);
            }
            let body = String::from_utf8(bytes).ok()?;
            return Some(Sprite {
                width,
                height,
                levels: Vec::new(),
                svg: Some(SvgSprite {
                    view: (vw as f32, vh as f32),
                    body,
                }),
            });
        }
        let (size, hex) = text.split_once(':')?;
        let (w, h) = size.split_once('x')?;
        let (width, height): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
        if width == 0 || height == 0 || width.checked_mul(height)? != hex.len() {
            return None;
        }
        let levels: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        Some(Sprite {
            width,
            height,
            levels,
            svg: None,
        })
    }
}

/// The sprites a diagram defines, by name.
pub(crate) type Sprites = HashMap<String, Sprite>;

/// `lines` without their sprite definitions, each use of one written with
/// its pixels, and the sprites; `None` when they define none and use none.
pub(crate) fn take(lines: &[Line]) -> Result<Option<(Vec<Owned>, Sprites)>, Declined> {
    let defines = |line: &Line| head(line.text).is_some();
    if !lines
        .iter()
        .any(|line| defines(line) || line.text.contains('$'))
    {
        return Ok(None);
    }
    let mut sprites: HashMap<String, Sprite> = HashMap::new();
    let mut out: Vec<Owned> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        let Some((name, rest)) = head(line.text) else {
            out.push(Owned::from(*line));
            i += 1;
            continue;
        };
        let at = |reason: String| Declined::at(line.no, reason);
        if rest.starts_with('<') {
            let mut raw = rest.to_owned();
            while !svg_closed(&raw) {
                i += 1;
                let Some(next) = lines.get(i) else {
                    return Err(at(format!("SVG sprite `${name}` has no closing `</svg>`")));
                };
                raw.push('\n');
                raw.push_str(next.text);
            }
            let sprite =
                parse_svg_sprite(&raw).map_err(|why| at(format!("SVG sprite `${name}`: {why}")))?;
            sprites.insert(name.to_owned(), sprite);
            i += 1;
            continue;
        }
        // Hex sprite without explicit `[WxH/16]`: infer size from its rows.
        if let Some(first) = rest.strip_prefix('{') {
            let mut rows: Vec<String> = Vec::new();
            let push = |text: &str, rows: &mut Vec<String>| {
                let text = text.trim();
                let (row, closed) = match text.strip_suffix('}') {
                    Some(before) => (before.trim(), true),
                    None => (text, false),
                };
                if !row.is_empty() {
                    rows.push(row.to_owned());
                }
                closed
            };
            let mut closed = push(first, &mut rows);
            while !closed {
                i += 1;
                let Some(next) = lines.get(i) else {
                    return Err(at(format!("sprite `${name}` has no closing `}}`")));
                };
                closed = push(next.text, &mut rows);
            }
            let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
            let height = rows.len();
            if width == 0 || height == 0 || width.checked_mul(height).is_none_or(|n| n > MAX_PIXELS)
            {
                return Err(at(format!("sprite `${name}` has no pixels")));
            }
            let form = Form {
                width,
                height,
                levels: 16,
                compressed: false,
            };
            let sprite = form
                .rows(&rows)
                .map_err(|why| at(format!("sprite `${name}`: {why}")))?;
            sprites.insert(name.to_owned(), sprite);
            i += 1;
            continue;
        }
        let Some((form, data)) = rest
            .strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .map(|(form, data)| (form.trim(), data.trim()))
        else {
            return Err(at(format!(
                "sprite `${name}` needs its size and levels, as `[16x16/16]`"
            )));
        };
        let form = Form::read(form).ok_or_else(|| {
            at(format!(
                "`[{form}]`: a sprite is `[WxH/16]`, `/8` or `/4`, `z` when compressed; color sprites are not supported yet"
            ))
        })?;
        let sprite = if let Some(first) = data.strip_prefix('{') {
            // Rows up to the closing brace, on the lines below or here.
            let mut rows: Vec<String> = Vec::new();
            // Whether the row text closes the braces; its pixels kept.
            let push = |text: &str, rows: &mut Vec<String>| {
                let text = text.trim();
                let (row, closed) = match text.strip_suffix('}') {
                    Some(before) => (before.trim(), true),
                    None => (text, false),
                };
                if !row.is_empty() {
                    rows.push(row.to_owned());
                }
                closed
            };
            let mut closed = push(first, &mut rows);
            while !closed {
                i += 1;
                let Some(next) = lines.get(i) else {
                    return Err(at(format!("sprite `${name}` has no closing `}}`")));
                };
                closed = push(next.text, &mut rows);
            }
            form.rows(&rows)
        } else {
            form.packed(data)
        }
        .map_err(|why| at(format!("sprite `${name}`: {why}")))?;
        sprites.insert(name.to_owned(), sprite);
        i += 1;
    }
    let mut inlined = 0usize;
    for line in &mut out {
        if line.text.contains('$') {
            line.text = uses(&line.text, &sprites, &mut inlined)
                .map_err(|why| Declined::at(line.no, why))?;
        }
    }
    Ok(Some((out, sprites)))
}

/// The name a `sprite` line defines and what follows it: `sprite $name`,
/// or a name without `$` when its size (`[`) or an SVG follows, as
/// PlantUML reads it. `sprite -> Engine` is a message from `sprite`.
fn head(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("sprite")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    let (dollar, rest) = match rest.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .unwrap_or(rest.len());
    let (name, after) = rest.split_at(end);
    let after = after.trim_start();
    let defines =
        dollar || after.starts_with('[') || after.starts_with("<svg") || after.starts_with('{');
    (!name.is_empty() && defines).then_some((name, after))
}

/// `text` with each `<$name…>`, `<#color$name…>` and sprite stereotype
/// (`<<$name…>>`, `<<#color$name…>>`) carrying its sprite; a stereotype with
/// words beside it (`<<$name Service>>`) stays as written.
pub(crate) fn uses(text: &str, sprites: &Sprites, inlined: &mut usize) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // A color before the name: `#red`, `#ff0000`.
        let color = after.strip_prefix('#').map_or(0, |c| {
            1 + c
                .find(|ch: char| !ch.is_ascii_alphanumeric())
                .unwrap_or(c.len())
        });
        if let Some(inner) = after.strip_prefix('<') {
            if let Some((stereo, tail)) = inner.split_once(">>")
                && let Some(expanded) = expand_stereo(stereo, sprites, inlined)?
            {
                out.push_str("<<");
                out.push_str(&expanded);
                out.push_str(">>");
                rest = tail;
                continue;
            }
            out.push_str("<<");
            rest = inner;
            continue;
        }
        let Some(named) = after[color..].strip_prefix('$') else {
            out.push('<');
            rest = after;
            continue;
        };
        let end = named
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')))
            .unwrap_or(named.len());
        let name = &named[..end];
        if name.is_empty() {
            out.push('<');
            rest = after;
            continue;
        }
        let Some(sprite) = sprites.get(name) else {
            // PlantUML's own: ArchiMate's icons stay as written.
            if name.starts_with("archimate/") {
                out.push('<');
                out.push_str(&after[..color]);
                out.push('$');
                out.push_str(name);
                rest = &named[end..];
                continue;
            }
            return Err(format!("`<${name}>`: no sprite of that name is defined"));
        };
        let encoded = sprite.inline();
        *inlined = inlined.saturating_add(encoded.len());
        if *inlined > MAX_INLINED {
            return Err("sprites expand past 8 MB in this diagram".into());
        }
        out.push('<');
        out.push_str(&after[..color]);
        out.push_str("$:");
        out.push_str(&encoded);
        rest = &named[end..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Expands the inside of `<<…>>` when it names a sprite alone (with an
/// optional `#color` before it and `*scale`, `,…` or `{…}` options after
/// it); returns `Ok(None)` when words follow or it is no sprite.
fn expand_stereo(
    stereo: &str,
    sprites: &Sprites,
    inlined: &mut usize,
) -> Result<Option<String>, String> {
    let trimmed = stereo.trim();
    let color = trimmed.strip_prefix('#').map_or(0, |c| {
        1 + c
            .find(|ch: char| !ch.is_ascii_alphanumeric())
            .unwrap_or(c.len())
    });
    let Some(named) = trimmed[color..].strip_prefix('$') else {
        return Ok(None);
    };
    let end = named
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')))
        .unwrap_or(named.len());
    let name = &named[..end];
    if name.is_empty() {
        return Ok(None);
    }
    let opts = &named[end..];
    let only_options = opts.is_empty()
        || (opts.starts_with('{') && opts.ends_with('}') && !opts[1..opts.len() - 1].contains('{'))
        || ((opts.starts_with('*') || opts.starts_with(','))
            && !opts.contains(char::is_whitespace));
    if !only_options {
        return Ok(None);
    }
    if name.starts_with("archimate/") {
        return Ok(None);
    }
    let Some(sprite) = sprites.get(name) else {
        return Err(format!("`<<${name}>>`: no sprite of that name is defined"));
    };
    let encoded = sprite.inline();
    *inlined = inlined.saturating_add(encoded.len());
    if *inlined > MAX_INLINED {
        return Err("sprites expand past 8 MB in this diagram".into());
    }
    Ok(Some(format!("{}$:{encoded}{opts}", &trimmed[..color])))
}

/// How a sprite's pixels are written.
#[derive(Debug, Clone, Copy)]
struct Form {
    width: usize,
    height: usize,
    /// 16, 8 or 4 levels of gray.
    levels: u8,
    compressed: bool,
}

impl Form {
    /// `16x16/16`, `32x32/8z`.
    fn read(text: &str) -> Option<Form> {
        let (size, levels) = text.split_once('/')?;
        let (w, h) = size.split_once('x')?;
        let (width, height): (usize, usize) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        let (levels, compressed) = match levels.trim().strip_suffix('z') {
            Some(levels) => (levels, true),
            None => (levels.trim(), false),
        };
        let levels: u8 = levels.parse().ok().filter(|l| matches!(l, 4 | 8 | 16))?;
        (width > 0 && height > 0 && width.checked_mul(height).is_some_and(|n| n <= MAX_PIXELS))
            .then_some(Form {
                width,
                height,
                levels,
                compressed,
            })
    }

    /// The pixels written as rows between braces.
    fn rows(self, rows: &[String]) -> Result<Sprite, String> {
        if self.compressed {
            return self.packed(&rows.concat());
        }
        let mut levels = vec![0u8; self.width * self.height];
        // Rows of pixels that one line of text holds, and the bits of each.
        let (stacked, bits) = match self.levels {
            16 => (1, 4),
            8 => (2, 3),
            _ => (3, 2),
        };
        for (n, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate().take(self.width) {
                let value = if self.levels == 16 {
                    c.to_digit(16)
                        .ok_or_else(|| format!("`{c}` is no hex digit"))?
                } else {
                    letter(c).ok_or_else(|| format!("`{c}` is no letter of a sprite"))?
                };
                for k in 0..stacked {
                    let y = n * stacked + k;
                    if y >= self.height {
                        break;
                    }
                    let shift = bits * (stacked - 1 - k);
                    let v = (value >> shift) & ((1 << bits) - 1);
                    levels[y * self.width + x] = self.to_16(v as u8);
                }
            }
        }
        Ok(Sprite {
            width: self.width,
            height: self.height,
            levels,
            svg: None,
        })
    }

    /// The pixels compressed: PlantUML's letters, six bits each, into
    /// bytes, inflated to a byte a pixel. A stream cut short leaves the
    /// rest of the pixels as the page.
    fn packed(self, data: &str) -> Result<Sprite, String> {
        if !self.compressed {
            return Err("its rows go between `{` and `}`".into());
        }
        let mut bits: u32 = 0;
        let mut held = 0;
        let mut bytes = Vec::with_capacity(data.len() * 3 / 4 + 1);
        for c in data.chars().filter(|c| !c.is_whitespace()) {
            let v = letter(c).ok_or_else(|| format!("`{c}` is no letter of a sprite"))?;
            bits = (bits << 6) | v;
            held += 6;
            if held >= 8 {
                held -= 8;
                bytes.push((bits >> held) as u8);
                bits &= (1 << held) - 1;
            }
        }
        let size = self.width * self.height;
        let raw = match miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, size) {
            Ok(raw) => raw,
            Err(err) if !err.output.is_empty() => err.output,
            Err(_) => return Err("its data cannot be read".into()),
        };
        let mut levels: Vec<u8> = raw.iter().map(|&v| self.to_16(v)).collect();
        levels.resize(size, 0);
        Ok(Sprite {
            width: self.width,
            height: self.height,
            levels,
            svg: None,
        })
    }

    /// A level of this form on the scale of 16.
    fn to_16(self, v: u8) -> u8 {
        let top = self.levels - 1;
        ((u32::from(v.min(top)) * 15 + u32::from(top) / 2) / u32::from(top)) as u8
    }
}

/// Whether `raw` already closes its `<svg ...>` element (self-closing or `</svg>`).
fn svg_closed(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("</svg>") {
        return true;
    }
    if let Some(gt) = raw.find('>') {
        return raw[..gt].trim_end().ends_with('/');
    }
    false
}

/// Parses a PlantUML SVG sprite (`<svg ...>...</svg>`), checking basic safety
/// so untrusted scripts or external references are rejected at parse time.
fn parse_svg_sprite(raw: &str) -> Result<Sprite, String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("<svg") {
        return Err("must start with `<svg`".into());
    }
    for bad in [
        "<script",
        "<foreignobject",
        "<image",
        "javascript:",
        "href=",
        "url(",
    ] {
        if lower.contains(bad) {
            return Err(format!("`{bad}` is not allowed in an SVG sprite"));
        }
    }
    let open_end = trimmed.find('>').ok_or("`<svg` tag is not closed")?;
    let tag = &trimmed[4..open_end];
    let self_closing = tag.trim_end().ends_with('/');
    let body = if self_closing {
        String::new()
    } else {
        let close = lower
            .rfind("</svg>")
            .ok_or("missing closing `</svg>` tag")?;
        trimmed[open_end + 1..close].trim().to_owned()
    };
    let (mut vw, mut vh) = (16.0_f32, 16.0_f32);
    if let Some(vb) = attr_value(tag, "viewbox") {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            vw = nums[2];
            vh = nums[3];
        }
    }
    let w = attr_value(tag, "width")
        .and_then(parse_px)
        .filter(|&v| v > 0.0)
        .unwrap_or(vw);
    let h = attr_value(tag, "height")
        .and_then(parse_px)
        .filter(|&v| v > 0.0)
        .unwrap_or(vh);
    Ok(Sprite {
        width: (w.round() as usize).clamp(1, 256),
        height: (h.round() as usize).clamp(1, 256),
        levels: Vec::new(),
        svg: Some(SvgSprite {
            view: (vw, vh),
            body,
        }),
    })
}

fn parse_px(value: &str) -> Option<f32> {
    value
        .trim()
        .trim_end_matches("px")
        .trim()
        .parse::<f32>()
        .ok()
}

fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut at = 0;
    while let Some(pos) = lower[at..].find(name) {
        let start = at + pos;
        let before_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
        let after = start + name.len();
        if before_ok {
            let rest = tag[after..].trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim_start();
                if let Some(q) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
                    let inner = &rest[1..];
                    if let Some(end) = inner.find(q) {
                        return Some(&inner[..end]);
                    }
                }
            }
        }
        at = after;
    }
    None
}

fn letter(c: char) -> Option<u32> {
    LETTERS
        .iter()
        .position(|&l| l as char == c)
        .map(|p| p as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dot over a bar, as `plantuml -encodesprite` writes it.
    const DOT16: &str = "sprite $dot [16x16/16] {\n0000000000000000\n0000000000000000\n00000039F9300000\n00002FFFFFFF2000\n0002FFFFFFFFF200\n000FFFFFFFFFFF00\n003FFFFFFFFFFF30\n009FFFFFFFFFFF90\n00FFFFFFFFFFFFF0\n009FFFFFFFFFFF90\n003FFFFFFFFFFF30\n000FFFFFFFFFFF00\n0002FFFFFFFFF200\n0044444444444400\n0044444444444400\n0000000000000000\n}";

    fn lines(text: &str) -> Vec<Owned> {
        let raw: Vec<Line> = text
            .lines()
            .enumerate()
            .map(|(no, text)| Line {
                no,
                text: text.trim(),
                at: 0,
                indent: 0,
                blank_before: 0,
            })
            .collect();
        take(&raw).unwrap().unwrap().0
    }

    fn sprite_of(text: &str) -> Sprite {
        let out = lines(&format!("{text}\nA : <$dot>"));
        let used = &out.last().unwrap().text;
        let inline = used
            .strip_prefix("A : <$:")
            .unwrap()
            .strip_suffix('>')
            .unwrap();
        Sprite::read_inline(inline).unwrap()
    }

    #[test]
    fn every_form_of_a_sprite_reads_the_same_picture() {
        let dot = sprite_of(DOT16);
        assert_eq!((dot.width, dot.height), (16, 16));
        assert_eq!(dot.levels[2 * 16 + 8], 15);
        assert_eq!(dot.levels[0], 0);
        assert_eq!(dot.levels[13 * 16 + 3], 4);
        // Compressed, the stream cut short as PlantUML writes it.
        let z = sprite_of(
            "sprite $dot [16x16/16z] Oo0AC7FoSpB3UKpy4C04vw88y2C0M2yI7sG69nAV4w8S0T3bCVIZQi1cFmiImE1Z",
        );
        assert_eq!(z, dot);
        // Eight levels, two rows to a letter; four, three.
        let eight = sprite_of(
            "sprite $dot [16x16/8z] Oo0ACBAmip0YUEmGm0ZdeWYm8m126g601OdF0b6E0EZo6FfHDM2pdma9OF0n",
        );
        assert_eq!(eight.levels[2 * 16 + 8], 15);
        assert_eq!(eight.levels[2 * 16 + 7], 9, "4 of 7");
        let rows = sprite_of("sprite $dot [16x16/8] {\n0000000000000000\n000017Fd_dF71000\n}");
        assert_eq!(rows.levels[2 * 16 + 7], 9);
        assert_eq!(rows.levels[3 * 16 + 5], 15);
        let four = sprite_of("sprite $dot [16x16/4] {\n0000000232000000\n0003F_______F300\n}");
        assert_eq!(four.levels[2 * 16 + 8], 15);
        assert_eq!(four.levels[5 * 16 + 3], 15);
        assert_eq!(four.levels[3 * 16 + 3], 0);
    }

    #[test]
    fn a_definition_is_taken_out_and_its_uses_carry_it() {
        let out = lines(&format!(
            "{DOT16}\nrectangle \"<$dot*2> Power\" as p <<$dot>>\nrectangle \"C\" <<$dot Service>>\nA -> B : <#red$dot>"
        ));
        assert!(out.iter().all(|line| !line.text.starts_with("sprite")));
        let card = &out[out.len() - 3].text;
        assert!(card.starts_with("rectangle \"<$:16x16:0000"), "{card}");
        assert!(card.contains("*2> Power\""), "{card}");
        assert!(
            card.contains("<<$:16x16:0000"),
            "sprite stereotype expands: {card}"
        );
        assert!(
            out[out.len() - 2].text.ends_with("<<$dot Service>>"),
            "stereotype with words stays: {}",
            out[out.len() - 2].text
        );
        assert!(out.last().unwrap().text.contains("<#red$:16x16:"));
        // Keeps the lines of what follows.
        assert_eq!(out.last().unwrap().no, 20);
        let raw = [Line {
            no: 0,
            text: "A : <$nothing>",
            at: 0,
            indent: 0,
            blank_before: 0,
        }];
        let err = take(&raw).unwrap_err();
        assert!(err.reason.contains("no sprite"), "{}", err.reason);
        let svg_ok = [
            Line {
                no: 0,
                text: "sprite $s <svg viewBox=\"0 0 24 24\"><circle cx=\"12\" cy=\"12\" r=\"10\"/></svg>",
                at: 0,
                indent: 0,
                blank_before: 0,
            },
            Line {
                no: 1,
                text: "A -> B : <$s>",
                at: 0,
                indent: 0,
                blank_before: 0,
            },
        ];
        let (out, map) = take(&svg_ok).unwrap().unwrap();
        assert!(map["s"].svg.is_some());
        assert!(
            out[0].text.contains("<$:svg:24x24:24x24:"),
            "{}",
            out[0].text
        );
        let svg_bad = [Line {
            no: 0,
            text: "sprite $s <svg><script>alert(1)</script></svg>",
            at: 0,
            indent: 0,
            blank_before: 0,
        }];
        assert!(take(&svg_bad).unwrap_err().reason.contains("not allowed"));
        // Hex sprite without explicit `[WxH/16]`.
        let nosize = sprite_of("sprite $dot {\n0FF0\nF00F\n}");
        assert_eq!((nosize.width, nosize.height), (4, 2));
        assert_eq!(nosize.levels[1], 15);
        assert_eq!(nosize.levels[4], 15);
        // A participant named `sprite` sends a message.
        assert_eq!(head("sprite -> Engine : draw"), None);
        assert_eq!(head("sprite dot [2x2/16] {"), Some(("dot", "[2x2/16] {")));
        // Overflowing dimensions never wrap into a 1-pixel sprite or panic.
        assert_eq!(Sprite::read_inline("274177x67280421310721:F"), None);
        assert!(Form::read("274177x67280421310721/16").is_none());
        let _ = crate::render("@startuml\nA -> B : <$:274177x67280421310721:F>\n@enduml");
    }
}
