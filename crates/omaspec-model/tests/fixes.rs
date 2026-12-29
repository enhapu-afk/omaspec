//! Every rule that can say its fix says it, and each fix applied makes
//! its finding go away without bringing an error (ROADMAP, "Findings with
//! their fix"; [`omaspec_core::lint::RULES`]).

use omaspec_core::Language::{self, Mermaid, PlantUml};
use omaspec_core::lint::{Finding, Options, RULES, Severity, fix_all, rule_of, share};

/// For each rule whose findings carry a fix, diagrams that bring one.
const EXAMPLES: &[(&str, Language, bool, &str)] = &[
    ("missing-end", PlantUml, false, "@startuml\nA -> B : hi\n"),
    // The first of two diagrams ends before the second, its block too.
    (
        "missing-end",
        PlantUml,
        false,
        "@startuml\nA -> B : hi\nalt ok\n  B -> A : yes\n@startuml\nC -> D : hi\n@enduml\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\nA -> B : hi\nalt ok\n  B -> A : yes\n@enduml\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\nA -> B : hi\ngroup Talk {\n  loop again\n    B -> A : yes\n@enduml\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\n|Desk|\nstart\ngroup Talk {\n  if (ok?) then (yes)\n    :go;\n@enduml\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\nstart\nif (ok?) then (yes)\n  :go;\nelse (no)\n  :wait;\n@enduml\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\nA -> B : hi\nnote over A\n  a note\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\nstart\ngroup Talk\n  :hi;\n  partition Inner {\n    :yes;\nstop\n@enduml\n",
    ),
    (
        "unclosed-block",
        PlantUml,
        false,
        "@startuml\nstart\nwhile (more?)\n  fork\n    :a;\n  fork again\n    :b;\n@enduml\n",
    ),
    (
        "unclosed-block",
        Mermaid,
        false,
        "sequenceDiagram\n  A->>B: hi\n  loop every minute\n    B->>A: tick\n",
    ),
    (
        "unknown-head",
        Mermaid,
        false,
        "sequenceDiagam\n  A->>B: hi\n",
    ),
    (
        "declared-twice",
        PlantUml,
        false,
        "@startuml\nparticipant Alice\nparticipant Bob\nparticipant Alice\nAlice -> Bob : hi\n@enduml\n",
    ),
    (
        "declared-twice",
        Mermaid,
        false,
        "sequenceDiagram\n  participant Alice\n  participant Bob\n  participant Alice\n  Alice->>Bob: hi\n",
    ),
    (
        "undeclared-participant",
        PlantUml,
        false,
        "@startuml\nparticipant Alice\nparticipant Bob\nAlcie -> Bob : hi\nAlice -> Bob : yes\n@enduml\n",
    ),
    (
        "undeclared-node",
        PlantUml,
        true,
        "@startuml\ncomponent Auth\ncomponent Billing\nAuth --> Billng\n@enduml\n",
    ),
    (
        "undeclared-node",
        Mermaid,
        true,
        "flowchart TD\n  Auth[Auth]\n  Billing[Billing]\n  Auth --> Billng\n",
    ),
    (
        "lane-spelling",
        PlantUml,
        false,
        "@startuml\n|Sales|\nstart\n:order;\n|sales |\n:pay;\n|Sales|\n:ship;\nstop\n@enduml\n",
    ),
    (
        "dead-end",
        PlantUml,
        false,
        "@startuml\n[*] --> Idle\nIdle --> Busy : go\n@enduml\n",
    ),
    (
        "dead-end",
        Mermaid,
        false,
        "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy : go\n",
    ),
    (
        "transition-twice",
        PlantUml,
        false,
        "@startuml\n[*] --> Idle\nIdle --> Busy : go\nBusy --> Idle : done\nIdle --> Busy : go\n@enduml\n",
    ),
    (
        "stale-entry",
        PlantUml,
        false,
        "@startuml\n[*] --> Idle\nIdle --> Busy : go\nBusy --> Idle : done\n' lines by hand (Omaspec)\n' Idle -> Busy at 0.5 -0.4\n' Idle -> Busy at 0.6 -0.4\n@enduml\n",
    ),
    (
        "unknown-icon",
        PlantUml,
        false,
        "@startuml\nA -> B : <&camera> a picture\n@enduml\n",
    ),
    (
        "unknown-task",
        Mermaid,
        false,
        "gantt\n  dateFormat HH:mm\n  Prep :prep, 08:00, until shipp\n  Ship :ship, 10:00, 1h\n",
    ),
    (
        "faint-color",
        PlantUml,
        false,
        "@startuml\nskinparam stateBackgroundColor #EEEEEE\nskinparam stateFontColor #DDDDDD\n[*] --> Idle\nIdle --> [*]\n@enduml\n",
    ),
    (
        "faint-color",
        Mermaid,
        false,
        "flowchart LR\n  A --> B\n  classDef soft fill:#f9f9f9,stroke:#333,color:#eeeeee;\n  class A soft\n",
    ),
    (
        "unseen-character",
        PlantUml,
        false,
        "@startuml\nA -> B : h\u{200b}i\n@enduml\n",
    ),
    (
        "not-mermaid-js",
        Mermaid,
        false,
        "SequenceDiagram\n  A->>B: hi\n",
    ),
    (
        "not-mermaid-js",
        Mermaid,
        false,
        "flowchart TD\n  A[a|b] --> B\n",
    ),
    (
        "swapped-axes",
        PlantUml,
        false,
        "@startchart\norientation horizontal\nh-axis [\"Video\\n1080p60\", \"Idle\"]\nv-axis 0 --> 60 spacing 10\nbar [41.9, 12.0]\n@endchart\n",
    ),
    (
        "swapped-axes",
        PlantUml,
        false,
        "@startchart\norientation horizontal\n  /' a— '/ h-axis [A, B]\nbar [10, 20]\n@endchart\n",
    ),
    (
        "swapped-axes",
        PlantUml,
        false,
        "@startchart\norientation horizontal\nv-axis 0 --> 50\ntitle \"Power\u{200b} Budget\"\nh-axis [A, B]\nbar [10, 20]\n@endchart\n",
    ),
];

fn findings_for(text: &str, lang: Language, require_declared: bool) -> Vec<Finding> {
    omaspec_model::findings_with_options(
        text,
        lang,
        &omaspec_model::Specs::default(),
        Options { require_declared },
    )
}

/// The fixes made as a reader of `lint --json` or MCP `lint` is told to:
/// from the last line up, several at one line in the order of their
/// findings, each as it comes.
fn by_hand(text: &str, findings: &[Finding]) -> String {
    let mut fixes: Vec<_> = findings.iter().filter_map(|f| f.fix.as_ref()).collect();
    fixes.sort_by_key(|f| std::cmp::Reverse(f.line));
    fixes
        .iter()
        .fold(text.to_owned(), |text, fix| fix.apply(&text))
}

fn count(findings: &[Finding], code: &str) -> usize {
    findings.iter().filter(|f| f.code == code).count()
}

fn errors(findings: &[Finding]) -> usize {
    findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count()
}

/// Each example's finding carries a fix; made, the finding is gone, and
/// no error comes that was not there. All of them made at once do the
/// same.
#[test]
fn each_fix_makes_its_finding_go_away() {
    for &(code, lang, require_declared, text) in EXAMPLES {
        let before = findings_for(text, lang, require_declared);
        let fixes: Vec<&Finding> = before
            .iter()
            .filter(|f| f.code == code && f.fix.is_some())
            .collect();
        assert!(!fixes.is_empty(), "{code}: no fix in {before:#?}\n{text}");
        for finding in fixes {
            let fixed = finding.fix.as_ref().unwrap().apply(text);
            let after = findings_for(&fixed, lang, require_declared);
            assert!(
                count(&after, code) < count(&before, code),
                "{code}: still found after the fix\n{fixed}\n{after:#?}"
            );
            assert!(
                errors(&after) <= errors(&before),
                "{code}: an error came with the fix\n{fixed}\n{after:#?}"
            );
            assert!(
                after
                    .iter()
                    .all(|f| before.iter().any(|b| b.code == f.code)),
                "{code}: a new kind of finding came with the fix\n{fixed}\n{after:#?}"
            );
        }
        let (all, made) = fix_all(text, &before);
        assert!(made > 0, "{code}");
        assert_eq!(
            by_hand(text, &before),
            all,
            "{code}: made by hand otherwise"
        );
        let after = findings_for(&all, lang, require_declared);
        assert_eq!(
            count(&after, code),
            0,
            "{code}: left by fix_all\n{all}\n{after:#?}"
        );
    }
}

/// Every rule that says it carries a fix has an example above, and no
/// finding of a rule that says it never does carries one.
#[test]
fn the_rules_say_which_carry_a_fix() {
    for rule in RULES.iter().filter(|r| r.fixed()) {
        assert!(
            EXAMPLES.iter().any(|(code, _, _, _)| *code == rule.code),
            "{} has no example of its fix",
            rule.code
        );
    }
    for &(code, lang, require_declared, text) in EXAMPLES {
        assert!(rule_of(code).is_some_and(|r| r.fixed()), "{code}");
        for finding in findings_for(text, lang, require_declared) {
            let rule =
                rule_of(finding.code).unwrap_or_else(|| panic!("{} is in no rule", finding.code));
            assert!(
                finding.fix.is_none() || rule.fixed(),
                "{} carries a fix, though its rule says none",
                finding.code
            );
        }
    }
    let (fixed, all) = share();
    assert!(fixed * 3 >= all, "{fixed} of {all}");
    // The guide names them, and how many they are.
    let guide = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide/reference.md"),
    )
    .unwrap();
    let said = format!("These carry their fix where it is sure, {fixed} of the {all} rules:");
    let at = guide
        .find(&said)
        .unwrap_or_else(|| panic!("the guide does not say: {said}"));
    let paragraph = guide[at..].split("\n\n").next().unwrap();
    for rule in RULES {
        assert_eq!(
            paragraph.contains(&format!("`{}`", rule.code)),
            rule.fixed(),
            "{} in the guide's list of rules with a fix",
            rule.code
        );
    }
}

/// Under `--require-declared`, an undeclared typo or unknown target state must
/// not ALSO receive a `dead-end` or `unreachable-state` autofix that would
/// mutate the typoed state (adding `Paused --> [*]` or `B_typo --> [*]`).
#[test]
fn require_declared_state_machine_does_not_collide_with_dead_end_autofix() {
    let text = concat!(
        "@startuml\n",
        "state Idle\n",
        "state Paused\n",
        "[*] --> Idle\n",
        "Idle --> Pausd : pause\n",
        "Paused --> Idle : resume\n",
        "Idle --> B_typo : oops\n",
        "@enduml\n",
    );
    let found = findings_for(text, Language::PlantUml, true);
    let codes: Vec<(usize, &str)> = found.iter().map(|f| (f.line, f.code)).collect();
    assert_eq!(
        codes,
        [
            (2, "unreachable-state"),
            (4, "undeclared-node"),
            (6, "undeclared-node"),
        ],
        "{found:#?}"
    );
    assert!(
        !found.iter().any(|f| f.code == "dead-end"),
        "undeclared targets must not get dead-end autofixes: {found:#?}"
    );
    let (fixed, made) = fix_all(text, &found);
    assert_eq!(made, 1, "{fixed}");
    assert!(fixed.contains("Idle --> Paused : pause"), "{fixed}");
    assert!(
        !fixed.contains("--> [*]"),
        "must not inject end transitions: {fixed}"
    );
    let after = findings_for(&fixed, Language::PlantUml, true);
    assert_eq!(
        after.iter().map(|f| (f.line, f.code)).collect::<Vec<_>>(),
        [(6, "undeclared-node")],
        "{after:#?}"
    );
}
