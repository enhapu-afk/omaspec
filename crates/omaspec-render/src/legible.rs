//! Words that do not read on the paper of a look, made to read. The colors
//! a file writes itself stay when a look is laid over it
//! ([`omaspec_uml::repaint`]); on paper of the other lightness the look's
//! words can then lie on a box of the file's that is as light as they
//! are. Once a picture is drawn, each text is measured against what lies
//! under it ([`crate::contrast`]), and where it reads below WCAG's 4.5:1:
//!
//! - a ground the file wrote (not one of the look's colors) is turned to
//!   the other side of the middle, its hue kept
//!   ([`omaspec_uml::repaint::Look::turn`]), at a lightness where every
//!   text on it reads; a light blue box under dark words on white is a
//!   dark blue one under light words on dark paper;
//! - else the words, where the file wrote their color.
//!
//! A line of the file's own color that reads below 3:1 on the paper is
//! turned the same way. What reads as it is stays as it is: a dark box
//! with white words of its own, the look's colors. Each color is turned
//! wherever it stands, in shapes for a ground and in words for words, so
//! one box keeps one color.

use std::collections::{HashMap, HashSet};

use omaspec_uml::Color;
use omaspec_uml::repaint::{Look, lightness};

use crate::contrast::{self, Kind, Rgb};

/// Least contrast of a text with what lies under it (WCAG AA).
const TEXT: f32 = 4.5;
/// Least contrast of a line with the paper.
const LINE: f32 = 3.0;

/// Words on a gradient that turned, by their color and what they say:
/// where each such text lies, and the color it takes there, if it turns.
type Said = HashMap<(Color, String), Vec<(Rect, Option<Color>)>>;

/// Where a text lies: `(x, y, width, height)`.
type Rect = (f32, f32, f32, f32);

/// `svg`, drawn from a source with `look` laid over it, with what does not
/// read turned to read; as it is when everything reads, or when it cannot
/// be measured.
pub fn repair(svg: &str, look: &Look) -> String {
    if !look.has_own() || !suspect(svg, look) {
        return svg.to_owned();
    }
    let Ok(pairs) = contrast::pairs(svg) else {
        return svg.to_owned();
    };
    let color = |(r, g, b): Rgb| Color(r, g, b);
    // The grounds of the file's that words do not read on; the colors of
    // the file's words that do not read on the look's grounds; the
    // file's lines that do not read on the paper. A gradient is no such
    // ground: it turns whole, or keeps its colors ([`turning`]), and a
    // plain fill of its first color is a ground of its own.
    let mut grounds: HashSet<Color> = HashSet::new();
    let mut words: HashMap<Color, Vec<Color>> = HashMap::new();
    let mut lines: HashSet<Color> = HashSet::new();
    for pair in &pairs {
        let (ink, on) = (color(pair.color), color(pair.on));
        match pair.kind {
            Kind::Text(_) if pair.ratio() < TEXT => {
                if pair.gradient.is_some() {
                    continue;
                }
                if look.owns(on) {
                    grounds.insert(on);
                } else if look.owns(ink) {
                    words.entry(ink).or_default().push(on);
                }
            }
            Kind::Line if pair.ratio() < LINE && look.owns(ink) => {
                lines.insert(ink);
            }
            _ => {}
        }
    }
    // A gradient of the file's on the paper's side is turned as a ground
    // under the look's words is: words on it are not measured.
    let turning = turning(svg, look);
    if grounds.is_empty() && words.is_empty() && lines.is_empty() && turning.is_empty() {
        return svg.to_owned();
    }
    // Every text on a ground that turns, so the ground reads under all.
    let mut on_ground: HashMap<Color, Vec<Color>> = HashMap::new();
    for pair in &pairs {
        if matches!(pair.kind, Kind::Text(_))
            && pair.gradient.is_none()
            && grounds.contains(&color(pair.on))
        {
            on_ground
                .entry(color(pair.on))
                .or_default()
                .push(color(pair.color));
        }
    }
    let mut fills: HashMap<Color, Color> = grounds
        .iter()
        .map(|&ground| {
            let inks = on_ground.get(&ground).map_or(&[][..], Vec::as_slice);
            (ground, reading(look, ground, inks, TEXT))
        })
        .collect();
    let inks: HashMap<Color, Color> = words
        .iter()
        .map(|(&ink, on)| {
            let on: Vec<Color> = on.iter().map(|c| *fills.get(c).unwrap_or(c)).collect();
            (ink, reading(look, ink, &on, TEXT))
        })
        .collect();
    // A ground under words that turn too reads against them as drawn.
    for (ground, fill) in &mut fills {
        let inks_on: Vec<Color> = on_ground
            .get(ground)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|ink| *inks.get(ink).unwrap_or(ink))
            .collect();
        if inks_on.iter().any(|ink| ink.contrast(*fill) < TEXT) {
            *fill = reading(look, *ground, &inks_on, TEXT);
        }
    }
    // A gradient's stops turn with it; a plain fill of one of its colors
    // keeps its color, where its words read on it.
    let dark = look.paper().is_dark();
    let mut stop_fills = fills.clone();
    for &stop in turning.values().flatten() {
        if stop.is_dark() != dark {
            stop_fills.entry(stop).or_insert_with(|| look.turn(stop));
        }
    }
    // Every text measured again on its ground as it is now: a gradient
    // that turned (all its stops), one kept as written, a plain fill as
    // turned. Words the drawer made dark for a gradient that turned, the
    // file's own dark words, words the drawer colored for a ground of no
    // one's that does not read under them, or that a turned ground could
    // not read under with all its words. Each text turns where it lies,
    // so the same words in the same color stay where they read (on white,
    // on a light circle, on a gradient kept for them).
    let mut each: Said = HashMap::new();
    for pair in &pairs {
        let Kind::Text(words) = &pair.kind else {
            continue;
        };
        let ink = color(pair.color);
        let on: Vec<Color> = match pair.gradient.as_ref().and_then(|id| turning.get(id)) {
            Some(stops) => stops
                .iter()
                .map(|c| *stop_fills.get(c).unwrap_or(c))
                .collect(),
            None if pair.gradient.is_some() => vec![color(pair.on)],
            None => vec![*fills.get(&color(pair.on)).unwrap_or(&color(pair.on))],
        };
        let reading_on = |c: Color| on.iter().filter(|&&g| c.contrast(g) >= TEXT).count();
        let now = *inks.get(&ink).unwrap_or(&ink);
        let turned = (reading_on(now) < on.len())
            .then(|| reading(look, ink, &on, TEXT))
            .filter(|&turned| reading_on(turned) > reading_on(now));
        each.entry((ink, normal(words)))
            .or_default()
            .push((pair.at, turned));
    }
    each.retain(|_, texts| texts.iter().any(|(_, turned)| turned.is_some()));
    let strokes: HashMap<Color, Color> = lines
        .iter()
        .map(|&ink| (ink, reading(look, ink, &[look.paper()], LINE)))
        .collect();
    recolored(svg, (&fills, &stop_fills), (&inks, &each), &strokes)
}

/// `words` as a picture shows them: each run of white space one space.
fn normal(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The file's gradients in `svg` that turn, by their id, with their stops'
/// colors: those with a stop on the side of the file's paper, where the
/// look's words would not read on them. A gradient turns whole or not at
/// all: one with a stop the file does not write (a class's header band
/// over its own fill) keeps its colors, as the words drawn on it were made
/// to read there; so does one whose words the drawer made read on it.
fn turning(svg: &str, look: &Look) -> HashMap<String, Vec<Color>> {
    let dark = look.paper().is_dark();
    let mut out = HashMap::new();
    let mut rest = svg;
    while let Some(open) = rest.find("<linearGradient") {
        let end = rest[open..]
            .find("</linearGradient>")
            .map_or(rest.len(), |at| open + at);
        let tag_end = rest[open..].find('>').map_or(end, |at| open + at);
        let id = value_str(&rest[open..tag_end], "id").unwrap_or_default();
        if id.ends_with("-read") {
            rest = &rest[end..];
            continue;
        }
        let mut colors = Vec::new();
        let mut inner = &rest[open..end];
        while let Some(at) = inner.find("<stop ") {
            let close = inner[at..].find('>').map_or(inner.len(), |c| at + c + 1);
            colors.extend(value(&inner[at..close], "stop-color"));
            inner = &inner[close..];
        }
        if colors.iter().all(|&color| look.owns(color))
            && colors.iter().any(|color| color.is_dark() != dark)
        {
            out.insert(id.to_owned(), colors);
        }
        rest = &rest[end..];
    }
    out
}

/// Whether `svg` holds a color of the file's that may not read:
/// a ground on the side of the file's paper (light on a dark look), or
/// words and lines on the side of the look's. Measuring a picture takes
/// far longer than drawing it, so only such a picture is measured.
fn suspect(svg: &str, look: &Look) -> bool {
    let dark = look.paper().is_dark();
    let mut rest = svg;
    while let Some(open) = rest.find('<') {
        let close = rest[open..]
            .find('>')
            .map_or(rest.len(), |at| open + at + 1);
        let tag = &rest[open..close];
        let words = tag.starts_with("<text") || tag.starts_with("<tspan");
        // A gradient's stops are grounds as a fill is.
        for (name, ground) in [("fill", !words), ("stroke", false), ("stop-color", true)] {
            if let Some(color) = value(tag, name)
                && look.owns(color)
                && (color.is_dark() == dark) != ground
            {
                return true;
            }
        }
        rest = &rest[close..];
    }
    false
}

/// The words of attribute `name` in `tag`.
fn value_str<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

/// The color the attribute `name` of `tag` names.
fn value(tag: &str, name: &str) -> Option<Color> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let len = tag[start..].find('"')?;
    omaspec_uml::parse_color(&tag[start..start + len])
        .ok()
        .flatten()
}

/// `color` turned to the other side, at the lightness nearest the turned
/// one at which it reads at `least` against each of `others`.
fn reading(look: &Look, color: Color, others: &[Color], least: f32) -> Color {
    let reads = |c: Color| others.iter().all(|other| other.contrast(c) >= least);
    let turned = look.turn(color);
    if reads(turned) {
        return turned;
    }
    let from = lightness(turned);
    (1..=40)
        .flat_map(|step| {
            let off = step as f32 * 0.025;
            [from - off, from + off]
        })
        .filter(|l| (0.0..=1.0).contains(l))
        .map(|l| look.at(color, l))
        .find(|&c| reads(c))
        .unwrap_or(turned)
}

/// `svg` with the `fill` of its shapes turned by `fills`, its gradients'
/// stops by `stops`, its words by `inks` (and, on a gradient that turned,
/// each where it lies by `each`), and the `stroke` of either by `strokes`.
fn recolored(
    svg: &str,
    (fills, stops): (&HashMap<Color, Color>, &HashMap<Color, Color>),
    (inks, each): (&HashMap<Color, Color>, &Said),
    strokes: &HashMap<Color, Color>,
) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    // Inside a gradient whose words the drawer made read on it: it keeps
    // every stop, also one whose color turns as a ground elsewhere, so it
    // is never turned by half.
    let mut kept = false;
    // Where a text stands: the groups' shifts around it, and its own place.
    let mut shifts: Vec<(f32, f32)> = Vec::new();
    let mut place = (0.0, 0.0);
    // The color the texts and spans around inherit: as written, and as
    // drawn now.
    let mut around: Vec<(Option<Color>, Option<Color>)> = Vec::new();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let close = rest[open..]
            .find('>')
            .map_or(rest.len(), |at| open + at + 1);
        let tag = &rest[open..close];
        let name = tag[1..]
            .split(|c: char| c.is_whitespace() || c == '>')
            .next()
            .unwrap_or_default();
        match name {
            "linearGradient" => {
                kept = value_str(tag, "id").is_some_and(|id| id.ends_with("-read"));
            }
            "/linearGradient" => kept = false,
            _ => {}
        }
        let closed = tag.ends_with("/>");
        let name = name.trim_end_matches('/');
        match name {
            "g" if !closed => shifts.push(shift(tag)),
            "/g" => {
                shifts.pop();
            }
            _ => {}
        }
        let words = matches!(name, "text" | "tspan");
        if words {
            let (dx, dy) = shifts
                .iter()
                .fold((0.0, 0.0), |(x, y), (a, b)| (x + a, y + b));
            let x = number(tag, "x").map_or(place.0, |x| x + dx);
            let y = number(tag, "y").map_or(place.1, |y| y + dy);
            place = (x, y);
        }
        if matches!(name, "/text" | "/tspan") {
            around.pop();
        }
        // Words by what they say and where they stand, else by their color;
        // a span without a color of its own inherits one.
        let tag = if words {
            let said = normal(&unescaped(
                rest[close..].split('<').next().unwrap_or_default(),
            ));
            let own_fill = value(tag, "fill");
            let (inherited, drawn_around) = around.last().copied().unwrap_or((None, None));
            let ink = own_fill.or(inherited);
            let turned = ink
                .and_then(|ink| each.get(&(ink, said)))
                .and_then(|texts| nearest(texts, place));
            let by_color = ink.map(|ink| *inks.get(&ink).unwrap_or(&ink));
            let drawn = turned.or(by_color);
            let tag = match (own_fill, turned) {
                (Some(own), Some(turned)) => {
                    attribute(tag, "fill", &HashMap::from([(own, turned)]))
                }
                (Some(_), None) => attribute(tag, "fill", inks),
                // Inherited: given its color where it differs from what it
                // would inherit now.
                (None, _) if drawn.is_some() && drawn != drawn_around => {
                    let at = 1 + name.len();
                    let color = drawn.expect("a color");
                    format!("{} fill=\"{color}\"{}", &tag[..at], &tag[at..])
                }
                (None, _) => tag.to_owned(),
            };
            if !closed {
                around.push((ink, drawn));
            }
            tag
        } else {
            attribute(tag, "fill", fills)
        };
        let tag = match name {
            "stop" if !kept => attribute(&tag, "stop-color", stops),
            _ => tag,
        };
        out.push_str(&attribute(&tag, "stroke", strokes));
        rest = &rest[close..];
    }
    out.push_str(rest);
    out
}

/// The color the text nearest `place` among `texts` takes, if it turns.
fn nearest(texts: &[(Rect, Option<Color>)], (x, y): (f32, f32)) -> Option<Color> {
    let off = |&((left, top, w, h), _): &(Rect, Option<Color>)| {
        let dx = (left - x).max(x - left - w).max(0.0);
        let dy = (top - y).max(y - top - h).max(0.0);
        dx * dx + dy * dy
    };
    texts
        .iter()
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .and_then(|(_, turned)| *turned)
}

/// The shift a group's `translate` gives what it holds.
fn shift(tag: &str) -> (f32, f32) {
    let Some(args) = value_str(tag, "transform")
        .and_then(|t| t.trim().strip_prefix("translate("))
        .and_then(|t| t.strip_suffix(')'))
    else {
        return (0.0, 0.0);
    };
    let mut parts = args
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f32>().unwrap_or(0.0));
    (parts.next().unwrap_or(0.0), parts.next().unwrap_or(0.0))
}

/// The first number of attribute `name` of `tag`.
fn number(tag: &str, name: &str) -> Option<f32> {
    value_str(tag, name)?
        .split(|c: char| c == ',' || c.is_whitespace())
        .find(|p| !p.is_empty())?
        .parse()
        .ok()
}

/// `text` with the entities an SVG writes in words read back.
fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// `tag` with its attribute `name` turned by `turns`, where it names a
/// color there.
fn attribute(tag: &str, name: &str, turns: &HashMap<Color, Color>) -> String {
    if turns.is_empty() {
        return tag.to_owned();
    }
    let key = format!(" {name}=\"");
    let Some(at) = tag.find(&key) else {
        return tag.to_owned();
    };
    let start = at + key.len();
    let Some(len) = tag[start..].find('"') else {
        return tag.to_owned();
    };
    let value = &tag[start..start + len];
    match omaspec_uml::parse_color(value)
        .ok()
        .flatten()
        .and_then(|c| turns.get(&c))
    {
        Some(turned) => format!("{}{turned}{}", &tag[..start], &tag[start + len..]),
        None => tag.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Language, Renderer};
    use omaspec_core::skin::{self, DARK, Pack};

    fn drawn(source: &str) -> String {
        let mut renderer = Renderer::new(&Config {
            java_fallback: false,
            ..Config::default()
        });
        renderer.render(source, Language::PlantUml).unwrap().svg
    }

    /// `code` with Omaspec's dark look laid over it.
    fn dark(code: &str) -> String {
        let (range, text) =
            skin::edit(code, Language::PlantUml, Some(Pack::Omarchy), &DARK).unwrap();
        format!("{}{text}{}", &code[..range.start], &code[range.end..])
    }

    const BOX: &str = "@startuml\nbox \"Backend\" #LightBlue\nparticipant A\nparticipant B\nend box\nA -> B : inside\n@enduml\n";

    #[test]
    fn a_light_box_of_the_file_s_turns_dark_under_light_words() {
        let svg = drawn(&dark(BOX));
        // The box is no longer light blue, and every text reads.
        assert!(!svg.contains("#ADD8E6"), "{svg}");
        for pair in contrast::pairs(&svg).unwrap() {
            if let Kind::Text(words) = &pair.kind {
                assert!(pair.ratio() >= TEXT, "{words}: {pair:?}");
            }
        }
        // Without a look, as written.
        assert!(drawn(BOX).contains("#ADD8E6"));
    }

    /// A gradient of the file's turns as a ground does (found in review,
    /// 2026-11-24).
    #[test]
    fn a_light_gradient_of_the_file_s_turns_dark() {
        let code =
            "@startuml\nstate Pink #pink\nstate Grad #pink-lightyellow\nPink --> Grad\n@enduml\n";
        let svg = drawn(&dark(code));
        assert!(!svg.contains("stop-color=\"#FFC0CB\""), "{svg}");
        assert!(!svg.contains("stop-color=\"#FFFFE0\""), "{svg}");
        assert!(svg.contains("<stop "), "{svg}");
    }

    /// A gradient with a stop the file does not write keeps its colors:
    /// its words were made to read there (a class's header band).
    #[test]
    fn a_gradient_turns_whole_or_not_at_all() {
        let code = "@startuml\nclass Plain #pink\nclass H #header:pink/lightyellow\n@enduml\n";
        let svg = drawn(&dark(code));
        let stops: Vec<&str> = svg
            .match_indices("stop-color=\"")
            .map(|(at, _)| &svg[at + 12..at + 19])
            .collect();
        assert_eq!(stops, ["#FFC0CB", "#FFFFE0"], "{svg}");
        // A class's gradient its words were made to read on stays.
        let svg = drawn(&dark("@startuml\nclass A #pink/lightyellow\n@enduml\n"));
        assert!(
            svg.contains("stop-color=\"#FFC0CB\"") && svg.contains("-read"),
            "{svg}"
        );
    }

    /// Found in review (2026-11-30): each text on a gradient that turned
    /// is turned where it lies, not every text of its color and words; a
    /// gradient kept for its words keeps them, though a gradient of its
    /// colors turned; a plain fill of a turned gradient's color keeps its
    /// color where its words read; words with a tab in them are found.
    #[test]
    fn each_text_reads_where_it_lies() {
        for code in [
            "@startuml\ncomponent C #pink/lightyellow\npackage P #pink/lightyellow {\n  component X\n}\n@enduml\n",
            "@startuml\nskinparam defaultFontColor #222222\nskinparam classBackgroundColor #pink/lightyellow\nclass A {\n id\n}\nclass B {\n id\n}\nclass C #white {\n id\n}\n@enduml\n",
            "@startuml\nskinparam classBackgroundColor #pink/lightyellow\nskinparam defaultFontColor #222222\nclass A\nabstract class X #white\nnote \"hello\" as N1 #pink\nnote \"hello\" as N2 #lightblue\nrectangle R #pink/lightyellow {\n class Q\n}\n@enduml\n",
            "@startuml\nskinparam defaultFontColor #222222\nskinparam classBackgroundColor #pink/lightyellow\nclass A {\n tab\there\n}\n@enduml\n",
        ] {
            let svg = drawn(&dark(code));
            for pair in contrast::pairs(&svg).unwrap() {
                if let Kind::Text(words) = &pair.kind {
                    assert!(pair.ratio() >= TEXT, "{code}: {words}: {pair:?}");
                }
            }
        }
    }

    /// Found in review (2026-11-30): the look's own words on a note of its
    /// own stay as they are, though a band of the file's color under some
    /// of them turned.
    #[test]
    fn the_look_s_words_on_its_own_ground_stay() {
        let code = "@startuml\nskinparam NoteBorderColor #444444\nparticipant Alice\nnote right of Alice\n This is <back:cadetblue><size:18>displayed</size></back>\n left of Alice.\nend note\n@enduml\n";
        let source = dark(code);
        let look = omaspec_uml::repaint::look_of(&source).expect("a dark look");
        let raw = omaspec_uml::render(&source).unwrap();
        let fixed = repair(&raw, &look);
        let fill = |svg: &str| {
            let at = svg.find("left of Alice.").expect("the words");
            let open = svg[..at].rfind("fill=\"").unwrap() + 6;
            svg[open..open + 7].to_owned()
        };
        assert_eq!(fill(&fixed), fill(&raw));
        // Each span is measured where it stands: all of them read.
        for pair in contrast::pairs(&fixed).unwrap() {
            if let Kind::Text(words) = &pair.kind {
                assert!(pair.ratio() >= TEXT, "{words}: {pair:?}");
            }
        }
    }

    /// Found in review (2026-11-29): words on a gradient that turned, or
    /// on a fill of one of its colors, kept the dark the drawer chose for
    /// the light ground, and the file's own dark words stayed dark. They
    /// read once it turned; the same color stays where it reads, as a
    /// class's letter on its light circle.
    #[test]
    fn the_words_on_a_ground_that_turned_read() {
        for code in [
            "@startuml\nskinparam classBackgroundColor #pink/lightyellow\nskinparam classFontColor red\nclass A {\n field\n}\n@enduml\n",
            "@startuml\nskinparam classBackgroundColor #pink/lightyellow\nskinparam defaultFontColor black\nclass A {\n field\n}\n@enduml\n",
            "@startuml\nskinparam classBackgroundColor pink/lightyellow\nskinparam classFontColor #333333\nclass A {\n field\n}\nclass B\n@enduml\n",
            "@startuml\nclass A #pink {\n field\n}\nrectangle R #pink/lightyellow {\n class B\n}\n@enduml\n",
            "@startuml\nactor U #pink/lightblue\nrectangle R #pink\nnode N #lightblue\nU --> R\n@enduml\n",
        ] {
            let svg = drawn(&dark(code));
            for pair in contrast::pairs(&svg).unwrap() {
                if let Kind::Text(words) = &pair.kind {
                    assert!(pair.ratio() >= TEXT, "{code}: {words}: {pair:?}");
                }
            }
        }
    }

    /// The stops of the gradients in `svg`, in their order.
    fn stops_of(svg: &str) -> Vec<&str> {
        svg.match_indices("stop-color=\"")
            .map(|(at, _)| &svg[at + 12..at + 19])
            .collect()
    }

    /// Found in review (2026-11-29): a box that holds others has words on
    /// its gradient the drawer did not measure (a line's label, an
    /// actor's name), so its gradient turns, and whole; a gradient of the
    /// skin's turns with the skin's words, also written without `#`.
    #[test]
    fn a_container_s_and_a_skin_s_gradient_turn_whole() {
        let svg = drawn(&dark(
            "@startuml\nrectangle R #pink/lightyellow {\n  [A]\n  [B]\n  A --> B : calls\n  :U:\n}\n@enduml\n",
        ));
        assert!(!svg.contains("-read"), "{svg}");
        let stops = stops_of(&svg);
        assert_eq!(stops.len(), 2, "{svg}");
        assert!(
            !stops.contains(&"#FFC0CB") && !stops.contains(&"#FFFFE0"),
            "{stops:?}"
        );
        for source in [
            "@startuml\nskinparam classBackgroundColor pink/lightyellow\nclass A\n@enduml\n",
            "@startuml\nskinparam classBackgroundColor #pink/lightyellow\nclass A\n@enduml\n",
        ] {
            let svg = drawn(&dark(source));
            let stops = stops_of(&svg);
            assert!(!svg.contains("-read") && stops.len() == 2, "{svg}");
            assert!(
                !stops.contains(&"#FFC0CB") && !stops.contains(&"#FFFFE0"),
                "{stops:?}"
            );
        }
    }

    /// A gradient kept as written keeps every stop, also one whose color
    /// turns as a ground elsewhere: it is never turned by half.
    #[test]
    fn a_kept_gradient_is_not_turned_by_half() {
        let svg = concat!(
            r##"<svg><defs><linearGradient id="g-read"><stop offset="0" stop-color="#FFC0CB"/>"##,
            r##"<stop offset="1" stop-color="#FFFFE0"/></linearGradient>"##,
            r##"<linearGradient id="g"><stop offset="0" stop-color="#FFC0CB"/></linearGradient></defs>"##,
            r##"<rect fill="#FFC0CB"/></svg>"##
        );
        let fills = HashMap::from([(Color(0xFF, 0xC0, 0xCB), Color(0x57, 0x26, 0x32))]);
        let out = recolored(
            svg,
            (&fills, &fills),
            (&HashMap::new(), &HashMap::new()),
            &HashMap::new(),
        );
        assert_eq!(stops_of(&out), ["#FFC0CB", "#FFFFE0", "#572632"], "{out}");
        assert!(out.contains(r##"<rect fill="#572632"/>"##), "{out}");
    }

    /// A span without a color of its own that turns where it lies is
    /// given its color; one that does not keeps what it inherited, though
    /// the text around it turned.
    #[test]
    fn a_span_that_inherits_its_color_turns_alone() {
        let light = Color(0xE3, 0xE5, 0xEA);
        let dark = Color(0x29, 0x2B, 0x2E);
        let at = (0.0, 0.0, 100.0, 20.0);
        let svg =
            r##"<svg><text x="10" y="15" fill="#E3E5EA">outer <tspan>inner</tspan></text></svg>"##;
        let each: Said = HashMap::from([((light, "inner".into()), vec![(at, Some(dark))])]);
        let none = HashMap::new();
        let out = recolored(svg, (&none, &none), (&none, &each), &none);
        assert!(
            out.contains(r##"<text x="10" y="15" fill="#E3E5EA">"##),
            "{out}"
        );
        assert!(out.contains(r##"<tspan fill="#292B2E">inner"##), "{out}");
        let each: Said = HashMap::from([((light, "outer".into()), vec![(at, Some(dark))])]);
        let out = recolored(svg, (&none, &none), (&none, &each), &none);
        assert!(out.contains(r##"fill="#292B2E">outer"##), "{out}");
        assert!(out.contains(r##"<tspan fill="#E3E5EA">inner"##), "{out}");
    }

    #[test]
    fn what_reads_stays() {
        // A dark box reads under the dark look's light words as it is.
        let source = dark(&BOX.replace("#LightBlue", "#08427B"));
        let look = omaspec_uml::repaint::look_of(&source).expect("a dark look");
        let svg = drawn(&source);
        assert!(svg.contains("#08427B"), "{svg}");
        assert_eq!(repair(&svg, &look), svg);
    }
}
