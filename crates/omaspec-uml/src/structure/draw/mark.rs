//! The marks of visibility before a class's members and its name, as
//! PlantUML draws them: a circle for public (`+`), a square for private
//! (`-`), a diamond for protected (`#`), a triangle for package private
//! (`~`); empty before a field, filled before a method and a class's
//! name. `skinparam classAttributeIconSize 0` writes the signs instead.

use crate::color::Color;
use crate::common::Text;
use crate::svg::{Canvas, Layer, Stroke};

/// How well a mark's outline reads on its box, as a line must.
const READS: f32 = 3.0;

/// A member's mark, in its colors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mark {
    sign: char,
    stroke: Color,
    fill: Option<Color>,
    size: f32,
}

/// The sign before `text` and the words after it (`+name`, `- name`),
/// where one of the four stands there before words.
pub(super) fn split(text: &Text) -> Option<(char, Text)> {
    let sign = crate::structure::sign_of(&text.value)?;
    let rest = &text.value[1..];
    let words = rest.trim_start();
    if words.is_empty() {
        return None;
    }
    let skipped = text.value.len() - words.len();
    Some((
        sign,
        Text {
            value: words.to_owned(),
            line: text.line,
            col: text.col.map(|col| col + skipped),
        },
    ))
}

/// Whether `text` is a separator with its title (`-- section --`, `..
/// dots ..`, `__ under __`, `== heading ==`): the members on either side
/// are blocks of their own.
pub(super) fn titled_rule(text: &str) -> bool {
    let text = text.trim();
    ["--", "..", "__", "=="]
        .iter()
        .any(|rule| text.len() > 4 && text.starts_with(rule) && text.ends_with(rule))
}

impl Mark {
    /// The mark of `sign`, `filled` before a method or a name, `size`
    /// large, in PlantUML's colors; its outline the light one where the
    /// dark one would not read on `grounds`, the box's fills.
    pub(super) fn new(sign: char, filled: bool, grounds: &[Color], size: f32) -> Mark {
        let (dark, light) = match sign {
            '+' => (0x038048, 0x84BE84),
            '-' => (0xC82930, 0xF24D5C),
            '#' => (0xB38D22, 0xFFFF44),
            _ => (0x1963A0, 0x4177AF),
        };
        let (dark, light) = (Color::hex(dark), Color::hex(light));
        // The outline that reads on every ground: the dark one, else the
        // light one, else whichever reads better moved toward black or
        // white until it reads.
        let least = |color: Color| {
            grounds
                .iter()
                .map(|&ground| color.contrast(ground))
                .fold(f32::INFINITY, f32::min)
        };
        let stroke = match (least(dark) >= READS, least(light) >= READS) {
            (true, _) => dark,
            (false, true) => light,
            (false, false) => {
                let better = if least(dark) >= least(light) {
                    dark
                } else {
                    light
                };
                let ground = grounds[0];
                let toward = if ground.is_dark() {
                    Color::WHITE
                } else {
                    Color::BLACK
                };
                better.legible_on(ground, toward, READS)
            }
        };
        Mark {
            sign,
            stroke,
            fill: filled.then_some(light),
            size,
        }
    }

    /// The room it takes before a member's words.
    pub(super) fn room(&self) -> f32 {
        self.size + 4.0
    }

    /// The room it takes before a class's name, closer to it, as
    /// PlantUML draws it.
    pub(super) fn before_name(&self) -> f32 {
        self.size - 1.0
    }

    /// Where its middle stands across a line drawn from `y` whose
    /// baseline lies `ascent` below: a little above the baseline, as
    /// PlantUML draws it.
    pub(super) fn middle(&self, y: f32, ascent: f32) -> f32 {
        y + ascent - self.size * 0.36
    }

    /// Paints the mark around `(cx, cy)`.
    pub(super) fn paint(&self, canvas: &mut Canvas, (cx, cy): (f32, f32)) {
        let size = self.size;
        let stroke = Some(Stroke::new(self.stroke, 1.0));
        let half = size / 2.0 - 1.0;
        match self.sign {
            '+' => {
                let r = size / 2.0 - 2.0;
                canvas.ellipse(Layer::Front, (cx, cy), (r, r), self.fill, stroke);
            }
            '-' => {
                let s = size / 2.0 - 2.0;
                let square = [
                    (cx - s, cy - s),
                    (cx + s, cy - s),
                    (cx + s, cy + s),
                    (cx - s, cy + s),
                ];
                canvas.polygon(Layer::Front, &square, self.fill, stroke);
            }
            '#' => {
                let diamond = [
                    (cx, cy - half),
                    (cx + half, cy),
                    (cx, cy + half),
                    (cx - half, cy),
                ];
                canvas.polygon(Layer::Front, &diamond, self.fill, stroke);
            }
            _ => {
                let h = size / 2.0 - 2.0;
                let triangle = [(cx, cy - h), (cx + half, cy + h), (cx - half, cy + h)];
                canvas.polygon(Layer::Front, &triangle, self.fill, stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The size PlantUML draws the marks at.
    const SIZE: f32 = 10.0;

    /// A sign before words is split off them, the words keeping where
    /// they stand on their line; a sign alone is words.
    #[test]
    fn the_sign_is_split_off() {
        let text = |value: &str| Text {
            value: value.to_owned(),
            line: 3,
            col: Some(2),
        };
        let (sign, rest) = split(&text("+ name : String")).unwrap();
        assert_eq!(
            (sign, rest.value.as_str(), rest.col),
            ('+', "name : String", Some(4))
        );
        assert!(split(&text("-")).is_none());
        assert!(split(&text("name")).is_none());
        // As PlantUML tells a sign: before more than one character, and
        // not the sign again.
        for words in ["+a", "-- section --", "~~wave~~", "++x"] {
            assert!(split(&text(words)).is_none(), "{words}");
        }
        assert!(split(&text("+bc")).is_some());
    }

    /// An empty mark's outline reads on a dark box.
    #[test]
    fn an_outline_reads_on_a_dark_box() {
        let dark = Color::hex(0x1A1B26);
        for sign in ['+', '-', '#', '~'] {
            let mark = Mark::new(sign, false, &[dark], SIZE);
            assert!(mark.stroke.contrast(dark) >= 3.0, "{sign}");
        }
    }

    /// Drawn: a mark before each member with a sign, its words without
    /// it, and the signs written at `classAttributeIconSize 0`.
    #[test]
    fn members_are_drawn_with_their_marks_or_their_signs() {
        let source = "class A {\n  +name\n  -secret()\n  plain\n}\n";
        let svg = crate::render(&format!("@startuml\n{source}@enduml\n")).unwrap();
        assert!(
            svg.contains(">name</tspan>") && !svg.contains(">+name<"),
            "{svg}"
        );
        assert!(svg.contains("rx=\"3\""), "{svg}");
        assert!(svg.contains("fill=\"#F24D5C\""), "{svg}");
        let svg = crate::render(&format!(
            "@startuml\nskinparam classAttributeIconSize 0\n{source}@enduml\n"
        ))
        .unwrap();
        assert!(svg.contains(">+name</tspan>"), "{svg}");
        assert!(!svg.contains("#F24D5C"), "{svg}");
    }

    /// A class's mark stands before its name without its circle too; the
    /// members of a block without a sign keep to the edge.
    #[test]
    fn a_class_without_its_circle_and_a_block_without_signs() {
        let svg = crate::render("@startuml\nhide circle\n-class Priv\n@enduml\n").unwrap();
        assert!(svg.contains("fill=\"#F24D5C\""), "{svg}");
        let svg =
            crate::render("@startuml\nclass A {\n  +alpha\n  __ under __\n  plain\n}\n@enduml\n")
                .unwrap();
        let x = |word: &str| -> f32 {
            let at = svg.find(&format!(">{word}</tspan>")).unwrap();
            let tspan = &svg[svg[..at].rfind("<tspan").unwrap()..at];
            let start = tspan.find(" x=\"").unwrap() + 4;
            tspan[start..].split('"').next().unwrap().parse().unwrap()
        };
        assert!(x("plain") < x("alpha") - 5.0, "{svg}");
    }

    /// Where separators part the members, one sign indents its whole
    /// block, fields and methods alike, and a separator's title stays in
    /// the middle; without them, the fields and the methods apart.
    #[test]
    fn a_block_between_separators_is_indented_whole() {
        let x = |source: &str, word: &str| -> f32 {
            let svg = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap();
            let at = svg.find(&format!(">{word}</tspan>")).unwrap();
            let tspan = &svg[svg[..at].rfind("<tspan").unwrap()..at];
            let start = tspan.find(" x=\"").unwrap() + 4;
            tspan[start..].split('"').next().unwrap().parse().unwrap()
        };
        let parted = "class A {\n  +field1\n  plain()\n  --\n  x\n}";
        assert_eq!(x(parted, "plain()"), x(parted, "field1"));
        assert!(x(parted, "x") < x(parted, "field1") - 5.0);
        let apart = "class A {\n  +field1\n  plain()\n}";
        assert!(x(apart, "plain()") < x(apart, "field1") - 5.0);
        let titled = |sign: &str| format!("class A {{\n  a\n  -- top --\n  {sign}b\n}}");
        assert_eq!(x(&titled("+"), "top"), x(&titled(""), "top"));
    }

    /// The rules among the members, titled or not, take the box's border
    /// color, as PlantUML draws them.
    #[test]
    fn rules_among_members_take_the_border_color() {
        let svg = crate::render(
            "@startuml\nskinparam classBorderColor Red\nskinparam classAttributeFontColor Green\nclass A {\n  x\n  -- plain --\n  y\n  == Big ==\n  z\n  __ under __\n  w\n}\n@enduml\n",
        )
        .unwrap();
        assert!(!svg.contains("stroke=\"#008000\""), "{svg}");
        assert!(!svg.contains("stroke-width=\"2\""), "{svg}");
    }

    /// `#header:pink` fills a class's name band, down to the rule under
    /// it; a package takes none, an object is refused, as in PlantUML.
    #[test]
    fn a_header_color_fills_the_name_band() {
        let svg = crate::render("@startuml\nclass A #header:pink {\n  x\n}\n@enduml\n").unwrap();
        assert!(svg.contains("fill=\"#FFC0CB\""), "{svg}");
        let svg =
            crate::render("@startuml\nclass C\npackage P #header:pink {\n  class D\n}\n@enduml\n")
                .unwrap();
        assert!(!svg.contains("#FFC0CB"), "{svg}");
        let err = crate::render("@startuml\nobject o #header:pink\n@enduml\n").unwrap_err();
        assert!(err.refused, "{err:?}");
        // A component, a line, `header:none` take none; the key in any case.
        for source in [
            "[c] #header:pink",
            "class A\nA --> B #header:pink",
            "class A #header:none",
        ] {
            let svg = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap();
            assert!(!svg.contains("#FFC0CB"), "{source}: {svg}");
        }
        let svg = crate::render("@startuml\nclass A #HEADER:pink\n@enduml\n").unwrap();
        assert!(svg.contains("fill=\"#FFC0CB\""), "{svg}");
        // The name reads on the band, the members on the body.
        let svg = crate::render("@startuml\nclass A #back:navy;header:yellow {\n  x\n}\n@enduml\n")
            .unwrap();
        let color = |word: &str| {
            let at = svg.find(&format!(">{word}</tspan>")).unwrap();
            let tspan = &svg[svg[..at].rfind("<tspan").unwrap()..at];
            let start = tspan.find(" fill=\"").unwrap() + 7;
            tspan[start..start + 7].to_owned()
        };
        assert_eq!(color("A"), "#000000", "{svg}");
        assert_ne!(color("x"), "#000000", "{svg}");
        // Its shadow kept; on another box of a class diagram left to
        // PlantUML, which errors there.
        let svg = crate::render(
            "@startuml\nskinparam shadowing true\nclass A #header:pink {\n  x\n}\n@enduml\n",
        )
        .unwrap();
        assert!(svg.contains("opacity="), "{svg}");
        let err =
            crate::render("@startuml\nallowmixing\nclass A\ncomponent C #header:pink\n@enduml\n")
                .unwrap_err();
        assert!(!err.refused, "{err:?}");
        // A circle, a diamond in a class diagram take none, as in PlantUML.
        for source in [
            "class A\ncircle C #header:pink\nA -- C",
            "class A\ndiamond D #header:pink\nA -- D",
        ] {
            let svg = crate::render(&format!("@startuml\n{source}\n@enduml\n")).unwrap();
            assert!(!svg.contains("#FFC0CB"), "{source}: {svg}");
        }
        // A state's style keys in any case.
        crate::render("@startuml\n[*] --> S\nstate S #Back:Pink;Line:Red\n@enduml\n").unwrap();
    }
}
