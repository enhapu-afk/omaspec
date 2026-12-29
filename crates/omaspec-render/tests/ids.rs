//! Every kind Omaspec draws names its elements from the source, as ids and
//! classes (docs/adr/0037); a kind drawn as a whole says so at its root.

use omaspec_core::Language;
use omaspec_render::{Config, Engine, Renderer};

fn drawn(source: &str, language: Language) -> String {
    let mut renderer = Renderer::new(&Config {
        java_fallback: false,
        ..Config::default()
    });
    let out = renderer.render(source, language).unwrap();
    let native = match language {
        Language::Mermaid => Engine::NativeMermaid,
        Language::PlantUml => Engine::NativePlantUml,
    };
    assert_eq!(out.engine, native, "{source}");
    out.svg
}

/// What the group with the id `id` draws first in `svg`.
fn first_drawn<'a>(svg: &'a str, id: &str) -> &'a str {
    let own = format!(r#" id="{id}""#);
    let at = svg.find(&own).unwrap_or_else(|| panic!("{id}: {svg}"));
    let close = svg[at..].find('>').unwrap() + at + 1;
    &svg[close..]
}

/// `source` drawn has an element with each of `ids`, once, and its root
/// says it is drawn as a whole.
fn named(source: &str, language: Language, ids: &[&str]) {
    let svg = drawn(source, language);
    assert!(svg.contains(r#"data-omaspec="named""#), "{source}: {svg}");
    for id in ids {
        assert_eq!(
            svg.matches(&format!(r#" id="{id}""#)).count(),
            1,
            "{id} in {source}: {svg}"
        );
        assert!(svg.contains(&format!(r#"<g class="{id}""#)), "{id}");
    }
}

#[test]
fn an_er_diagram_names_its_entities_and_relations() {
    named(
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER ||--|{ LINE : holds\n",
        Language::Mermaid,
        &[
            "entity-CUSTOMER",
            "entity-ORDER",
            "link-CUSTOMER-ORDER-places",
        ],
    );
}

#[test]
fn a_c4_diagram_names_its_elements_and_relations() {
    named(
        "C4Context\n  title Bank\n  Person(customer, \"Customer\")\n  System_Boundary(b1, \"Bank\") {\n    System(bank, \"Banking\")\n  }\n  Rel(customer, bank, \"Uses\")\n",
        Language::Mermaid,
        &[
            "person-customer",
            "system-bank",
            "boundary-b1",
            "link-customer-bank-Uses",
            "title",
        ],
    );
}

#[test]
fn an_architecture_names_its_groups_services_and_edges() {
    named(
        "architecture-beta\n  group api(cloud)[API]\n  service db(database)[Database] in api\n  service server(server)[Server] in api\n  junction hub\n  db:L -- R:server\n  server:B --> T:hub\n",
        Language::Mermaid,
        &[
            "group-api",
            "service-db",
            "junction-hub",
            "link-db-server",
            "link-server-hub",
        ],
    );
}

#[test]
fn a_block_diagram_names_its_blocks_and_edges() {
    named(
        "block-beta\n  columns 2\n  a[\"Api\"] b[(\"Db\")]\n  a --> b\n",
        Language::Mermaid,
        &["block-a", "block-b", "link-a-b"],
    );
}

#[test]
fn a_kanban_names_its_columns_and_cards() {
    // By what the source calls them, by their words where it gives none.
    named(
        "kanban\n  todo[Todo]\n    t1[Write the docs]\n  [Done]\n    t2[Ship<br>today]\n",
        Language::Mermaid,
        &["column-todo", "card-t1", "column-Done", "card-t2"],
    );
}

#[test]
fn a_journey_names_its_sections_and_tasks() {
    named(
        "journey\n  title My day\n  section Morning\n    Make tea: 5: Me\n    Read: 3: Me\n",
        Language::Mermaid,
        &["section-Morning", "task-Make_20_tea", "task-Read", "title"],
    );
    // Its id on its card, not on the line drawn under it.
    let svg = drawn(
        "journey\n  section Morning\n    Make tea: 5: Me\n",
        Language::Mermaid,
    );
    assert!(!first_drawn(&svg, "task-Make_20_tea").starts_with("<line"));
}

#[test]
fn a_timeline_names_its_sections_periods_and_events() {
    named(
        "timeline\n  title Launch\n  section Early\n    2020 : Idea : Team\n    2021 : Launch\n",
        Language::Mermaid,
        &[
            "section-Early",
            "period-2020",
            "period-2021",
            "event-Idea",
            "event-Team",
            "event-Launch",
            "title",
        ],
    );
    // A period's id on its card, not on the stem drawn under it, across
    // and down.
    for source in [
        "timeline\n  2020 : Idea : Team\n",
        "timeline TD\n  2020 : Idea : Team\n",
    ] {
        let svg = drawn(source, Language::Mermaid);
        assert!(
            !first_drawn(&svg, "period-2020").starts_with("<line"),
            "{source}"
        );
    }
}

#[test]
fn a_flow_names_its_ports_blocks_and_wires() {
    named(
        "@startflow\nin sensor\nout valve\nblock Filter \"Filter\" {\n  in sensor\n  out room\n}\nsensor -> Filter.sensor\nFilter.room -> valve\n@endflow\n",
        Language::PlantUml,
        &[
            "input-sensor",
            "output-valve",
            "block-Filter",
            "link-sensor-Filter.sensor",
            "link-Filter.room-valve",
        ],
    );
}

#[test]
fn a_network_names_its_networks_servers_and_lines() {
    named(
        "@startnwdiag\nnwdiag {\n  network home {\n    router;\n    laptop;\n  }\n}\n@endnwdiag\n",
        Language::PlantUml,
        &[
            "network-home",
            "server-router",
            "server-laptop",
            "link-home-router",
            "link-home-laptop",
        ],
    );
}

#[test]
fn a_story_map_names_its_activities_steps_releases_and_stories() {
    named(
        "@startstorymap\nrelease Pilot : first\nactivity Enrol\n  step Sign up\n    * By email : Pilot\n@endstorymap\n",
        Language::PlantUml,
        &[
            "activity-Enrol",
            "step-Sign_20_up",
            "release-Pilot",
            "story-By_20_email",
        ],
    );
}

#[test]
fn a_timing_diagram_names_its_rows_notes_and_messages() {
    named(
        "@startuml\nconcise \"Program\" as P\nbinary \"Lock\" as L\n@0\nP is Idle\nL is low\n@5\nP is Wash\nP -> L : lock\nnote top of P : starts\n@enduml\n",
        Language::PlantUml,
        &[
            "concise-P",
            "binary-L",
            "link-P-L-lock",
            "note-concise-P-top-1",
        ],
    );
}

#[test]
fn a_gantt_chart_names_its_sections_tasks_and_links() {
    named(
        "@startgantt\n-- Plan --\n[Design] as [D] lasts 3 days\n[Build] as [B] lasts 4 days\n[D] -> [B]\n[Review] happens at [B]'s end\n@endgantt\n",
        Language::PlantUml,
        &[
            "section-Plan",
            "task-D",
            "task-B",
            "milestone-Review",
            "link-D-B",
        ],
    );
}

#[test]
fn a_capability_map_names_its_capabilities() {
    named(
        "@startcapabilities\nlevels Maturity : none, basic\n* Readers\n** Lending : basic\n@endcapabilities\n",
        Language::PlantUml,
        &["capability-Readers", "capability-Lending"],
    );
}

#[test]
fn a_flow_names_what_a_block_holds_by_the_block() {
    named(
        "@startflow\nin a\nblock Outer {\n  in a\n  block Inner {\n    in x\n  }\n  a -> Inner.x\n}\na -> Outer.a\n@endflow\n",
        Language::PlantUml,
        &[
            "block-Outer",
            "block-Inner",
            "link-a-Outer.a",
            "link-Outer.a-Outer.Inner.x",
        ],
    );
}

#[test]
fn a_timing_diagram_names_a_message_by_its_rows_keys() {
    // A row written by its label is named by its key; a note below is
    // counted apart from one above.
    named(
        "@startuml\nconcise \"Program\" as P\nbinary \"Lock\" as L\n@0\nP is Idle\nL is low\n@5\nProgram -> L : lock\nnote top of P : starts\nnote bottom of P : ends\n@enduml\n",
        Language::PlantUml,
        &[
            "link-P-L-lock",
            "note-concise-P-top-1",
            "note-concise-P-bottom-1",
        ],
    );
}

#[test]
fn a_mermaid_gantt_names_its_tasks_by_their_ids_or_their_words() {
    // A task without an id is named by its words, not by a count that
    // moves with the tasks before it.
    named(
        "gantt\n  dateFormat YYYY-MM-DD\n  section Plan\n  Build :b, 2026-01-05, 5d\n  Sketch : 2026-01-01, 4d\n  Freeze :vert, f, after b, 0d\n  Launch :milestone, l, after b, 0d\n",
        Language::Mermaid,
        &[
            "section-Plan",
            "task-b",
            "task-Sketch",
            "vert-f",
            "milestone-l",
        ],
    );
}

#[test]
fn the_charts_name_what_they_show() {
    for (source, ids) in [
        (
            "pie title Day\n  \"Sleep\" : 8\n  \"Work\" : 8\n",
            &["slice-Sleep", "slice-Work", "title"][..],
        ),
        (
            "sankey-beta\nSolar,Grid,60\nGrid,Homes,40\n",
            &[
                "node-Solar",
                "node-Grid",
                "link-Solar-Grid",
                "link-Grid-Homes",
            ][..],
        ),
        (
            "quadrantChart\n  quadrant-1 Do\n  Dark mode: [0.3, 0.6]\n",
            &["quadrant-1", "quadrant-4", "point-Dark_20_mode"][..],
        ),
        (
            "radar-beta\n  axis A, B, m[\"Math\"]\n  curve ada[\"Ada\"]{1, 2, 3}\n",
            &["axis-A", "axis-m", "curve-ada"][..],
        ),
        (
            "treemap-beta\n\"Team\"\n  \"Apps\": 3\n  \"Data\": 2\n",
            &["node-Team", "node-Apps", "node-Data"][..],
        ),
        (
            "packet-beta\n0-15: \"Source port\"\n16-31: \"Destination port\"\n",
            &["field-Source_20_port", "field-Destination_20_port"][..],
        ),
        (
            "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n  line [2, 1]\n",
            &["bar", "line"][..],
        ),
    ] {
        named(source, Language::Mermaid, ids);
    }
    named(
        "@startchart\nh-axis [Q1, Q2]\nbar \"Bread\" [3, 4]\nline \"Margin\" [1, 2]\n@endchart\n",
        Language::PlantUml,
        &["bar-Bread", "line-Margin"],
    );
}

#[test]
fn a_grammar_names_its_rules_and_a_marble_diagram_its_lanes() {
    named(
        "@startebnf\nvalue = object | number;\nnumber = digit, { digit };\n@endebnf\n",
        Language::PlantUml,
        &["rule-value", "rule-number"],
    );
    named(
        "@startregex\n/a+b/\n@endregex\n",
        Language::PlantUml,
        &["rule"],
    );
    named(
        "marble-beta\n  keys    : -a-b--|\n  results : ---r--|\n",
        Language::Mermaid,
        &["lane-keys", "lane-results"],
    );
    named(
        "ishikawa-beta\nSlow API\n  Code\n    N+1 queries\n",
        Language::Mermaid,
        &[
            "effect-Slow_20_API",
            "category-Code",
            "cause-N_2b_1_20_queries",
        ],
    );
}

#[test]
fn a_name_holds_when_what_the_source_calls_it_is_not_its_words() {
    // A timing message's end is a row's key before it is another's label.
    named(
        "@startuml\nconcise \"B\" as A\nconcise \"X\" as B\n@0\nA is on\nB is off\n@5\nB -> A : go\n@enduml\n",
        Language::PlantUml,
        &["link-B-A-go"],
    );
    // Two blocks of one name hold wires of their own names, by the way down.
    named(
        "@startflow\nblock A {\n  block Inner {\n    in x\n    out y\n    x -> y\n  }\n}\nblock B {\n  block Inner {\n    in x\n    out y\n    x -> y\n  }\n}\n@endflow\n",
        Language::PlantUml,
        &["link-A.Inner.x-A.Inner.y", "link-B.Inner.x-B.Inner.y"],
    );
    // A wire between two blocks inside one is named by the way down too.
    named(
        "@startflow\nblock A {\n  block C {\n    out o\n  }\n  block D {\n    in i\n  }\n  C.o -> D.i\n}\nblock B {\n  block C {\n    out o\n  }\n  block D {\n    in i\n  }\n  C.o -> D.i\n}\n@endflow\n",
        Language::PlantUml,
        &["link-A.C.o-A.D.i", "link-B.C.o-B.D.i"],
    );
    // A radar's axis without an id is named by its words.
    named(
        "radar-beta\n  axis [\"Math\"], [\"Art\"], C\n  curve [\"Ada\"]{1, 2, 3}\n",
        Language::Mermaid,
        &["axis-Math", "axis-Art", "axis-C", "curve-Ada"],
    );
    // A marble lane's id is on its name and marbles, not on a label's
    // ground.
    let svg = drawn(
        "marble-beta\n  keys : -a-|\n  label a \"press\"\n",
        Language::Mermaid,
    );
    assert!(first_drawn(&svg, "lane-keys").starts_with("<text"), "{svg}");
    // A chart's line of the legend is its series'.
    let svg = drawn(
        "@startchart\nlegend right\nh-axis [Q1, Q2]\nbar \"Bread\" [3, 4]\n@endchart\n",
        Language::PlantUml,
    );
    assert!(svg.matches(r#"<g class="bar-Bread""#).count() >= 2, "{svg}");
}

/// Returns the `data-source-line` value on the `<g ... id="{id}" ...>` group.
fn source_line_of(svg: &str, id: &str) -> Option<usize> {
    let needle = format!(r#" id="{id}""#);
    let at = svg.find(&needle)?;
    let start = svg[..at].rfind('<')?;
    let end = svg[at..].find('>')? + at;
    let tag = &svg[start..=end];
    let key = r#" data-source-line=""#;
    let pos = tag.find(key)? + key.len();
    let rest = &tag[pos..];
    let close = rest.find('"')?;
    rest[..close].parse().ok()
}

/// REQ-240 (plantuml#3173): PlantUML activity diagrams emit zero-based
/// `data-source-line` on every element group, disambiguating duplicate action
/// labels and textless shapes such as `fork` / `end fork` bars.
#[test]
fn activity_svg_carries_data_source_line_for_duplicates_and_textless_shapes() {
    let source = concat!(
        "@startuml\n",                // 0
        "start\n",                    // 1
        "partition Reading {\n",      // 2
        "  :Read a page;\n",          // 3
        "  note right: first read\n", // 4
        "  fork\n",                   // 5
        "    :Read a page;\n",        // 6
        "  fork again\n",             // 7
        "    if (ok?) then (yes)\n",  // 8
        "      :Keep;\n",             // 9
        "    else (no)\n",            // 10
        "      :Retry;\n",            // 11
        "    endif\n",                // 12
        "  end fork\n",               // 13
        "}\n",                        // 14
        "stop\n",                     // 15
        "@enduml\n",                  // 16
    );
    let svg = drawn(source, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "start"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "partition-Reading"), Some(2), "{svg}");
    assert_eq!(
        source_line_of(&svg, "action-Read_20_a_20_page"),
        Some(3),
        "{svg}"
    );
    assert_eq!(source_line_of(&svg, "note-first_20_read"), Some(4), "{svg}");
    assert_eq!(source_line_of(&svg, "bar"), Some(5), "{svg}");
    assert_eq!(
        source_line_of(&svg, "action-Read_20_a_20_page-2"),
        Some(6),
        "{svg}"
    );
    assert_eq!(source_line_of(&svg, "test-ok_3f_"), Some(8), "{svg}");
    assert_eq!(source_line_of(&svg, "label-yes"), Some(8), "{svg}");
    assert_eq!(source_line_of(&svg, "action-Keep"), Some(9), "{svg}");
    assert_eq!(source_line_of(&svg, "label-no"), Some(10), "{svg}");
    assert_eq!(source_line_of(&svg, "action-Retry"), Some(11), "{svg}");
    assert_eq!(source_line_of(&svg, "test"), Some(12), "{svg}");
    assert_eq!(source_line_of(&svg, "bar-2"), Some(13), "{svg}");
    assert_eq!(source_line_of(&svg, "stop"), Some(15), "{svg}");
}

/// REQ-240: Native drawers across diagram kinds emit `data-source-line`, and
/// fenced Mermaid blocks report line numbers in the enclosing source.
#[test]
fn data_source_line_covers_state_structure_sequence_er_flow_and_flowchart() {
    // State machine
    let state = "@startuml\nstate Idle\nstate Busy\n[*] --> Idle\nIdle --> Busy : go\nnote right of Idle : waiting\n@enduml\n";
    let svg = drawn(state, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "state-Idle"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "state-Busy"), Some(2), "{svg}");
    assert_eq!(
        source_line_of(&svg, "transition-start-Idle"),
        Some(3),
        "{svg}"
    );
    assert_eq!(
        source_line_of(&svg, "transition-Idle-Busy-go"),
        Some(4),
        "{svg}"
    );
    assert_eq!(
        source_line_of(&svg, "note-state-Idle-right-1"),
        Some(5),
        "{svg}"
    );

    // Structure / component diagram
    let comp = "@startuml\ncomponent Api\ncomponent Db\nApi --> Db : queries\n@enduml\n";
    let svg = drawn(comp, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "component-Api"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "component-Db"), Some(2), "{svg}");
    assert_eq!(
        source_line_of(&svg, "link-Api-Db-queries"),
        Some(3),
        "{svg}"
    );

    // Sequence diagram
    let seq = "@startuml\nparticipant Alice\nparticipant Bob\nAlice -> Bob : hi\nalt ok\n  Bob --> Alice : ack\nend\n@enduml\n";
    let svg = drawn(seq, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "participant-Alice"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "participant-Bob"), Some(2), "{svg}");
    assert_eq!(
        source_line_of(&svg, "message-Alice-Bob-hi"),
        Some(3),
        "{svg}"
    );
    assert_eq!(source_line_of(&svg, "alt-ok"), Some(4), "{svg}");
    assert_eq!(
        source_line_of(&svg, "message-Bob-Alice-ack"),
        Some(5),
        "{svg}"
    );

    // ER diagram
    let er = "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n";
    let svg = drawn(er, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "entity-CUSTOMER"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "entity-ORDER"), Some(1), "{svg}");
    assert_eq!(
        source_line_of(&svg, "link-CUSTOMER-ORDER-places"),
        Some(1),
        "{svg}"
    );

    // Signal flow diagram
    let flow = "@startflow\nin x\nblock Gain\nout y\nx -> Gain.in\nGain.out -> y\n@endflow\n";
    let svg = drawn(flow, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "input-x"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "block-Gain"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "output-y"), Some(3), "{svg}");

    // Mermaid flowchart inside a fenced Markdown block (offset = 1)
    let fenced = "```mermaid\nflowchart TD\n  subgraph Core\n    A[Start]\n    B\n  end\n  A -->|go| B\n```\n";
    let svg = drawn(fenced, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "subgraph-Core"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "node-A"), Some(3), "{svg}");
    assert_eq!(source_line_of(&svg, "node-B"), Some(4), "{svg}");
    assert_eq!(source_line_of(&svg, "link-A-B-go"), Some(6), "{svg}");
}

#[test]
fn data_source_line_covers_all_remaining_drawers_and_edge_cases() {
    // 1. Mermaid flowchart edge cases: @{ view: collapsed }, @{ label: ... },
    //    inline `%%` comment, `~~~` invisible link, multiline `@{...}`, one-line subgraph.
    let flow = concat!(
        "flowchart TD\n",                         // 0
        "  subgraph Core@{ view: collapsed }\n",  // 1
        "    Inner\n",                            // 2
        "  end\n",                                // 3
        "  A %% bare comment\n",                  // 4
        "  subgraph Box@{ label: \"My Box\" }\n", // 5
        "    B ~~~ C\n",                          // 6
        "  end\n",                                // 7
        "  M@{\n",                                // 8
        "    shape: cyl,\n",                      // 9
        "    label: \"Store\"\n",                 // 10
        "  } --> C\n",                            // 11
        "  subgraph One; D[Delta]; E\n",          // 12
        "  end\n",                                // 13
    );
    let svg = drawn(flow, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "node-Core"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "node-A"), Some(4), "{svg}");
    assert_eq!(source_line_of(&svg, "subgraph-Box"), Some(5), "{svg}");
    assert_eq!(source_line_of(&svg, "node-B"), Some(6), "{svg}");
    assert_eq!(source_line_of(&svg, "node-C"), Some(6), "{svg}");
    assert_eq!(source_line_of(&svg, "node-M"), Some(8), "{svg}");
    assert_eq!(source_line_of(&svg, "link-M-C"), Some(8), "{svg}");
    assert_eq!(source_line_of(&svg, "subgraph-One"), Some(12), "{svg}");
    assert_eq!(source_line_of(&svg, "node-D"), Some(12), "{svg}");
    assert_eq!(source_line_of(&svg, "node-E"), Some(12), "{svg}");

    // 2. Network diagram: server membership line differs from network line.
    let nw = concat!(
        "@startnwdiag\n",                        // 0
        "nwdiag {\n",                            // 1
        "  network dmz {\n",                     // 2
        "    address = \"10.0.0.x\"\n",          // 3
        "    web01 [address = \"10.0.0.1\"];\n", // 4
        "  }\n",                                 // 5
        "}\n",                                   // 6
        "@endnwdiag\n",                          // 7
    );
    let svg = drawn(nw, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "network-dmz"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "link-dmz-web01"), Some(4), "{svg}");

    // 3. Gantt dependency arrow uses the arrow line, not the target task's declaration line.
    let gantt = concat!(
        "@startgantt\n",           // 0
        "[Design] lasts 2 days\n", // 1
        "[Build] lasts 3 days\n",  // 2
        "[Design] -> [Build]\n",   // 3
        "@endgantt\n",             // 4
    );
    let svg = drawn(gantt, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "task-Design"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "task-Build"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "link-Design-Build"), Some(3), "{svg}");

    // 4. Activity swimlane borders carry their lane's line.
    let lanes = "@startuml\n|User|\nstart\n:Click;\n|Server|\n:Handle;\nstop\n@enduml\n";
    let svg = drawn(lanes, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "border"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "border-User"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "border-Server"), Some(4), "{svg}");

    // 5. State concurrent regions: composite state and each region's elements carry exact lines.
    let region = "@startuml\nstate Active {\n  [*] --> A\n  --\n  [*] --> B\n}\n@enduml\n";
    let svg = drawn(region, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "state-Active"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "start-Active.1"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "state-A"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "start-Active.2"), Some(4), "{svg}");
    assert_eq!(source_line_of(&svg, "state-B"), Some(4), "{svg}");

    // 6. PlantUML `@startchart` (plot) series carry their source lines.
    let plot = concat!(
        "@startchart\n",
        "h-axis [Q1, Q2]\n",
        "v-axis 0 --> 100\n",
        "bar \"Sales\" [40, 80]\n",
        "line \"Target\" [50, 70]\n",
        "legend right\n",
        "@endchart\n",
    );
    let svg = drawn(plot, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "bar-Sales"), Some(3), "{svg}");
    assert_eq!(source_line_of(&svg, "line-Target"), Some(4), "{svg}");

    // 7. All 6 Mermaid chart drawers (`packet`, `quadrant`, `radar`, `sankey`, `treemap`, `xy`).
    let packet = "packet-beta\ntitle UDP\n0-15: \"Src\"\n16-31: \"Dst\"\n";
    let svg = drawn(packet, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "title"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "field-Src"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "field-Dst"), Some(3), "{svg}");

    let quadrant = concat!(
        "quadrantChart\n",
        "  title Reach\n",
        "  x-axis Low --> High\n",
        "  y-axis Low --> High\n",
        "  quadrant-1 Expand\n",
        "  Campaign A: [0.7, 0.8]\n",
    );
    let svg = drawn(quadrant, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "title"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "quadrant-1"), Some(4), "{svg}");
    assert_eq!(
        source_line_of(&svg, "point-Campaign_20_A"),
        Some(5),
        "{svg}"
    );

    let radar = concat!(
        "radar-beta\n",
        "  title Scores\n",
        "  axis m[\"Math\"], s[\"Sci\"], e[\"Eng\"]\n",
        "  curve ada[\"Ada\"]{80, 90, 85}\n",
    );
    let svg = drawn(radar, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "title"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "axis-m"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "curve-ada"), Some(3), "{svg}");

    let sankey = "sankey-beta\nSolar,Grid,60\nGrid,Homes,55\n";
    let svg = drawn(sankey, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "node-Solar"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "link-Solar-Grid"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "node-Homes"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "link-Grid-Homes"), Some(2), "{svg}");

    let treemap = "treemap-beta\n\"Root\"\n  \"Alpha\": 40\n  \"Beta\": 60\n";
    let svg = drawn(treemap, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "node-Root"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "node-Alpha"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "node-Beta"), Some(3), "{svg}");

    let xy = concat!(
        "xychart-beta\n",
        "  title \"Sales\"\n",
        "  x-axis [jan, feb]\n",
        "  bar [10, 20]\n",
        "  line [15, 25]\n",
    );
    let svg = drawn(xy, Language::Mermaid);
    assert_eq!(source_line_of(&svg, "title"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "bar"), Some(3), "{svg}");
    assert_eq!(source_line_of(&svg, "line"), Some(4), "{svg}");

    // 8. EBNF and Regex (`railroad`).
    let ebnf = "@startebnf\nalpha = \"a\" ;\nbeta = \"b\" ;\n@endebnf\n";
    let svg = drawn(ebnf, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "rule-alpha"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "rule-beta"), Some(2), "{svg}");

    let regex = "@startregex\n[a-z]+\n@endregex\n";
    let svg = drawn(regex, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "rule"), Some(1), "{svg}");

    // 9. JSON (tree and nested) and YAML.
    let json = concat!(
        "@startjson\n",
        "{\n",
        "  \"name\": \"Ada\",\n",
        "  \"addr\": {\n",
        "    \"city\": \"London\"\n",
        "  }\n",
        "}\n",
        "@endjson\n",
    );
    let svg = drawn(json, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "json"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "json-addr"), Some(3), "{svg}");

    let json_nested = concat!(
        "@startjson\n",
        "skinparam jsonLayout nested\n",
        "{\n",
        "  \"addr\": {\n",
        "    \"city\": \"London\"\n",
        "  }\n",
        "}\n",
        "@endjson\n",
    );
    let svg = drawn(json_nested, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "json"), Some(2), "{svg}");
    assert_eq!(source_line_of(&svg, "json-addr"), Some(3), "{svg}");

    let yaml = concat!(
        "@startyaml\n",
        "name: Ada\n",
        "addr:\n",
        "  city: London\n",
        "@endyaml\n",
    );
    let svg = drawn(yaml, Language::PlantUml);
    assert_eq!(source_line_of(&svg, "json"), Some(1), "{svg}");
    assert_eq!(source_line_of(&svg, "json-addr"), Some(3), "{svg}");

    // 10. DSM table rendered from a fenced Mermaid block with frontmatter title.
    let fenced_dsm = "```mermaid\n---\ntitle: My DSM\n---\nflowchart LR\n  A --> B\n```\n";
    let table = omaspec_uml::table::Table {
        corner: "DSM".into(),
        columns: vec!["A".into()],
        rows: vec![],
        compact: false,
        frames: vec![],
    };
    let svg = omaspec_render::render_dsm_table(fenced_dsm, Language::Mermaid, None, &table)
        .unwrap()
        .svg;
    assert_eq!(source_line_of(&svg, "title"), Some(2), "{svg}");
}
