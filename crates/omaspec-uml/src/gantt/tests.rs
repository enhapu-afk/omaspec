//! Tests for Gantt Step 6 features: closed days, locales, resources,
//! notes, `<style>`, `Print between`, `same row as`, `then` lines,
//! label columns and the three-row calendar header/footbox.

use crate::Diagram as UmlDiagram;
use crate::gantt::{Diagram, LabelColumn, Language, Row};
use crate::svg::Align;

fn parse(source: &str) -> Diagram {
    match crate::parse(source).unwrap_or_else(|e| panic!("failed to parse:\n{source}\nerr: {e:?}"))
    {
        UmlDiagram::Gantt(d) => d,
        other => panic!("expected Gantt, got {other:?}"),
    }
}

#[test]
fn closed_weekdays_dates_ranges_and_reopen() {
    // 2020-07-03 is Friday; Sat 04 and Sun 05 closed, Tue 07 closed, Sat 04 reopened.
    let src = "\
@startgantt
Project starts 2020-07-03
saturday are closed
sunday are closed
2020-07-07 is closed
2020-07-04 is open
[A] requires 3 days
then [B] requires 2 days
@endgantt
";
    let d = parse(src);
    // Open days from Fri Jul 3: Jul 3 (day 0), Jul 4 (day 1, reopened), Jul 6 (day 3) -> A ends day 4 (Jul 7).
    // B starts on next open day = Jul 8 (day 5), lasts 2 days -> ends day 7 (Jul 10).
    let bars: Vec<_> = d
        .rows
        .iter()
        .filter_map(|r| match r {
            Row::Bar(b) => Some((b.key.as_str(), b.start, b.end)),
            _ => None,
        })
        .collect();
    assert_eq!(bars, [("A", 0, 4), ("B", 5, 7)]);
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("<svg"), "{svg}");
    assert!(svg.contains("July 2020"), "{svg}");
}

#[test]
fn localized_calendar_languages_and_footbox() {
    for (code, lang, month_snippet, wd_snippet) in [
        ("de", Language::De, "Juli 2020", "Mi"),
        ("ja", Language::Ja, "2020年7月", "水"),
        ("zh", Language::Zh, "2020年7月", "三"),
        ("ko", Language::Ko, "2020년 7월", "수"),
    ] {
        let src = format!(
            "@startgantt\nlanguage {code}\nProject starts 2020-07-01\n[Task] lasts 4 days\n@endgantt\n"
        );
        let d = parse(&src);
        assert_eq!(d.language, lang);
        assert!(d.calendar && d.show_footbox);
        let svg = crate::render(&src).unwrap();
        assert!(svg.contains(month_snippet), "{code}: {svg}");
        assert!(svg.contains(wd_snippet), "{code}: {svg}");
    }

    let hidden =
        "@startgantt\nhide footbox\nProject starts 2020-07-01\n[Task] lasts 4 days\n@endgantt\n";
    let d = parse(hidden);
    assert!(d.calendar && !d.show_footbox);
    let with_foot =
        crate::render("@startgantt\nProject starts 2020-07-01\n[Task] lasts 4 days\n@endgantt\n")
            .unwrap();
    let without_foot = crate::render(hidden).unwrap();
    assert!(without_foot.len() < with_foot.len());
}

#[test]
fn print_between_week_numbering_and_date_formats() {
    let src = "\
@startgantt
dateformat DD/MM/YYYY
Project starts 01/07/2020
Print between 05/07/2020 and 15/07/2020
[Long] requires 30 days
@endgantt
";
    let d = parse(src);
    assert_eq!(d.print_between, Some((4, 15)));
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("<svg"));

    let wk = "\
@startgantt
printscale weekly with week numbering from 10
Project starts 2020-07-01
[Sprint] requires 3 weeks
@endgantt
";
    let dw = parse(wk);
    assert_eq!(dw.week_numbering, Some(10));
    let wsvg = crate::render(wk).unwrap();
    assert!(
        wsvg.contains(">10</tspan>") && wsvg.contains(">11</tspan>"),
        "{wsvg}"
    );
}

#[test]
fn resources_off_days_same_row_notes_label_column_and_style() {
    let src = "\
@startgantt
<style>
ganttDiagram {
  task {
    BackGroundColor #AACCFF
    LineColor #112233
  }
  note {
    BackGroundColor #FFF3B0
  }
}
</style>
Project starts 2020-07-01
Label on last column and right-aligned
{Alice} is off on 2020-07-03
[Design] on {Alice:50%} {Bob} requires 3 days
note bottom
  Review API
  before coding
end note
[Verify] on {Alice} starts at [Design]'s end and requires 2 days
[Verify] displays on same row as [Design]
@endgantt
";
    let d = parse(src);
    assert_eq!(d.label_column, LabelColumn::Last);
    assert_eq!(d.label_align, Align::Right);
    assert_eq!(d.resource_off.len(), 1);
    let Row::Bar(design) = &d.rows[0] else {
        panic!("expected bar");
    };
    assert_eq!(design.resources.len(), 2);
    assert_eq!(design.resources[0].label(), "{Alice:50%}");
    assert!(design.note.is_some());
    let Row::Bar(verify) = &d.rows[1] else {
        panic!("expected bar");
    };
    assert_eq!(verify.same_row_as.as_deref(), Some("Design"));
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("#AACCFF"), "{svg}");
    assert!(svg.contains("#FFF3B0"), "{svg}");
    assert!(svg.contains("Review API"), "{svg}");
    assert!(svg.contains("{Alice:50%} {Bob}"), "{svg}");

    let hidden = "\
@startgantt
hide resources names
hide resources footbox
[T] on {Alice} requires 3 days
@endgantt
";
    let hsvg = crate::render(hidden).unwrap();
    assert!(!hsvg.contains("{Alice}"), "{hsvg}");
}

#[test]
fn starts_at_and_happens_at_draw_deps_and_start_end_duration_table() {
    let src = include_str!("../../../../examples/gallery/treehouse.puml");
    let d = parse(src);
    assert!(d.show_table);
    let deps_count: usize = d
        .rows
        .iter()
        .map(|row| match row {
            Row::Bar(bar) => bar.deps.len(),
            Row::Section { .. } => 0,
        })
        .sum();
    // 5 `starts at` links + 1 `happens at` milestone link.
    assert_eq!(deps_count, 6);
    let svg = crate::render(src).unwrap();
    for text in [
        ">Start<",
        ">End<",
        ">Duration<",
        ">May 4<",
        ">May 6<",
        ">3 days<",
    ] {
        assert!(svg.contains(text), "missing {text} in {svg}");
    }
    assert!(
        svg.matches("id=\"link-").count() >= 6,
        "expected dependency arrows in treehouse SVG"
    );

    // Mermaid Gantt keeps no Start/End/Duration table and no `after` arrows.
    let mmd = crate::gantt::from_mermaid(
        "gantt\n  dateFormat YYYY-MM-DD\n  A :a1, 2026-05-04, 3d\n  B :after a1, 2d\n",
    )
    .unwrap();
    assert!(!mmd.show_table);
    let msvg = crate::gantt::draw(&mmd).unwrap();
    assert!(!msvg.contains(">Duration<"), "{msvg}");
}
