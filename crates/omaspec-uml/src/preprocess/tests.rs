use super::syntax::split_args;
use super::*;
use crate::source::body;

/// Files by path; a path in a folder resolves against the including
/// file's folder, as a real one would.
struct Files(Vec<(&'static str, &'static str)>);

impl Includes for Files {
    fn read(&self, path: &str, from: Option<&str>) -> Result<Included, String> {
        let dir = from.and_then(|f| f.rsplit_once('/')).map(|(dir, _)| dir);
        let key = match dir {
            Some(dir) => format!("{dir}/{path}"),
            None => path.to_owned(),
        };
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, text)| Included {
                key: key.clone(),
                text: (*text).to_owned(),
            })
            .ok_or_else(|| format!("`{path}` is not there"))
    }
}

fn with_files(source: &str, files: Files) -> Result<Vec<(usize, String)>, Declined> {
    let lines = body(source).unwrap().1;
    Ok(run(&lines, Some(&files))?
        .expect("the preprocessor ran")
        .into_iter()
        .map(|line| (line.no, line.text))
        .collect())
}

#[test]
fn the_same_lines_give_what_they_gave_before() {
    let lines = |source: &str| -> Result<Vec<(usize, String)>, Declined> {
        let lines = body(source).unwrap().1;
        Ok(run(&lines, None)?
            .expect("the preprocessor ran")
            .into_iter()
            .map(|line| (line.no, line.text))
            .collect())
    };
    let a = "!$x = 1\nA -> B : $x";
    assert_eq!(lines(a).unwrap(), [(1, "A -> B : 1".into())]);
    assert_eq!(lines(a).unwrap(), [(1, "A -> B : 1".into())]);
    // Another text, or the same text a line further down, runs again.
    assert_eq!(
        lines("!$x = 2\nA -> B : $x").unwrap(),
        [(1, "A -> B : 2".into())]
    );
    assert_eq!(
        lines(&format!("\n{a}")).unwrap(),
        [(2, "A -> B : 1".into())]
    );
    // A loop that never ends declines each time, the second at once.
    let endless = "!$i = 1\n!while $i > 0\nA -> B\n!endwhile";
    let first = lines(endless).unwrap_err();
    let started = std::time::Instant::now();
    assert_eq!(lines(endless).unwrap_err(), first);
    assert!(started.elapsed() < std::time::Duration::from_millis(50));
    // With files to include, nothing is kept: a file may change.
    let files = || Files(vec![("x.puml", "!$x = 3")]);
    let source = "!include x.puml\nA -> B : $x";
    assert_eq!(
        with_files(source, files()).unwrap(),
        [(1, "A -> B : 3".into())]
    );
    let changed = Files(vec![("x.puml", "!$x = 4")]);
    assert_eq!(
        with_files(source, changed).unwrap(),
        [(1, "A -> B : 4".into())]
    );
}

#[test]
fn includes_run_in_place_and_carry_the_include_line() {
    let files = || {
        Files(vec![
            (
                "common.puml",
                "@startuml\n' shared\n!$server = \"Api\"\n!procedure $hello($to)\nUser -> $to : hello\n!endprocedure\n!include parts/more.puml\n@enduml",
            ),
            ("parts/more.puml", "participant $server"),
            ("bad.puml", "!if 1"),
        ])
    };
    let source = "A -> B\n!include common.puml\n!include common.puml\n$hello($server)";
    assert_eq!(
        with_files(source, files()).unwrap(),
        [
            (0, "A -> B".into()),
            (1, "participant Api".into()),
            (3, "User -> Api : hello".into()),
        ]
    );
    // `!include_many` takes it again, `!include_once` declines.
    let many = with_files(
        "!include common.puml\n!include_many parts/more.puml",
        files(),
    );
    assert_eq!(many.unwrap().len(), 2);
    let once = "!include_once parts/more.puml\n!include_once parts/more.puml";
    let err = with_files(once, files()).unwrap_err();
    assert_eq!(err.line, Some(1));
    assert!(err.reason.contains("already included"), "{}", err.reason);
    // What declines inside names the file, on the `!include` line.
    let err = with_files("A -> B\n!include bad.puml", files()).unwrap_err();
    assert_eq!(err.line, Some(1));
    assert!(err.reason.contains("in `bad.puml`"), "{}", err.reason);
    let err = with_files("!include nope.puml", files()).unwrap_err();
    assert!(err.reason.contains("not there"), "{}", err.reason);
    let err = with_files("!include common.puml!2", files()).unwrap_err();
    assert!(
        err.reason.contains("one diagram of a file"),
        "{}",
        err.reason
    );
    // Without a folder, `!include` cannot read anything.
    let err = declined("!include common.puml");
    assert!(
        err.reason.contains("save the diagram first"),
        "{}",
        err.reason
    );
    // The standard library is not there, with a folder or without.
    for err in [
        declined("!include <awslib/AWSCommon>"),
        with_files("!include <awslib/AWSCommon>", files()).unwrap_err(),
    ] {
        assert_eq!(err.reason, library_missing("<awslib/AWSCommon>"));
    }
}

#[test]
fn deep_evaluation_ends_and_long_chains_run() {
    let function = |body: &str| {
        format!(
            "!function $f($n)\n!if $n <= 0\n!return 0\n!endif\n!return {body}\n!endfunction\nA -> B : $f(60)"
        )
    };
    // A chain runs in a loop, so sixty calls in chains of 990 run.
    let chain = function(&format!("$f($n - 1){}", " + 1".repeat(990)));
    assert_eq!(texts(&chain), ["A -> B : 59400"]);
    // Signs around the call add up across the calls, and end.
    let signs = function(&format!("{}$f($n - 1)", "-".repeat(98)));
    let err = declined(&signs);
    assert!(err.reason.contains("nests too deep"), "{}", err.reason);
}

#[test]
fn including_itself_ends() {
    let files = Files(vec![("loop.puml", "!include_many loop.puml")]);
    let err = with_files("!include_many loop.puml", files).unwrap_err();
    assert!(err.reason.contains("nests too deep"), "{}", err.reason);
}

/// The lines after preprocessing, with their line numbers.
fn run_on(source: &str) -> Vec<(usize, String)> {
    let lines = body(source).unwrap().1;
    run(&lines, None)
        .unwrap_or_else(|err| panic!("{err:?}"))
        .expect("the preprocessor ran")
        .into_iter()
        .map(|line| (line.no, line.text))
        .collect()
}

fn texts(source: &str) -> Vec<String> {
    run_on(source).into_iter().map(|(_, text)| text).collect()
}

fn declined(source: &str) -> Declined {
    let lines = body(source).unwrap().1;
    run(&lines, None).expect_err("should decline")
}

#[test]
fn leaves_plain_diagrams_alone() {
    let lines = body("A -> B : 50% $5\nnote over A : (x)").unwrap().1;
    assert_eq!(run(&lines, None), Ok(None));
}

#[test]
fn variables_and_conditions() {
    let source = "!$who = \"Alice\"\n!$n = 2\n!$n ?= 5\n!if $n > 1 && $who == 'Alice'\n$who -> Bob : $n times\n!elseif %true()\nnever\n!else\nnever\n!endif\n!ifndef $missing\nBob -> $who\n!endif";
    assert_eq!(texts(source), ["Alice -> Bob : 2 times", "Bob -> Alice"]);
}

#[test]
fn old_defines_and_macros() {
    let source = "!define SERVER Web\n!define CALL(a, b=\"ok\") a -> SERVER : b\n!define JOIN(x) x##_id\nCALL(User)\nCALL(Admin, done)\nJOIN(user)\n!undef SERVER\nSERVER\n!ifdef CALL\nyes\n!endif";
    assert_eq!(
        texts(source),
        [
            "User -> Web : ok",
            "Admin -> Web : done",
            "user_id",
            "SERVER",
            "yes"
        ]
    );
}

#[test]
fn procedures_write_lines_on_the_call_line() {
    let source = "!procedure $msg($from, $to = \"Bob\")\n  $from -> $to : hi\n  $to --> $from\n!endprocedure\n\n$msg(\"Alice\")\n$msg(\"Carol\", $to = \"Dave\")";
    assert_eq!(
        run_on(source),
        [
            (5, "Alice -> Bob : hi".into()),
            (5, "Bob --> Alice".into()),
            (6, "Carol -> Dave : hi".into()),
            (6, "Dave --> Carol".into()),
        ]
    );
}

#[test]
fn functions_loops_and_built_ins() {
    let source = "!function $twice($x) !return $x * 2\n!function $label($name)\n!$upper = %upper($name)\n!return $upper + \" (\" + %strlen($name) + \")\"\n!endfunction\n!unquoted function $raw($text) !return $text\n!$i = 0\n!while $i < 3\nstep $i is $twice($i)\n!$i = $i + 1\n!endwhile\ntitle $label(\"shop\")\nA -> B : $raw(not quoted)\nline%newline()next";
    assert_eq!(
        texts(source),
        [
            "step 0 is 0",
            "step 1 is 2",
            "step 2 is 4",
            "title SHOP (4)",
            "A -> B : not quoted",
            "line",
            "next"
        ]
    );
}

#[test]
fn variables_in_procedures_are_local_unless_global() {
    let source = "!$count = 0\n!procedure $add()\n!$count = $count + 1\n!$seen = 1\n!endprocedure\n$add()\n$add()\ncount $count\n!if %variable_exists(\"$seen\")\nleaked\n!endif";
    assert_eq!(texts(source), ["count 2"]);
}

#[test]
fn plain_theme_keeps_colors_set_before_it() {
    let lines = texts("!$BGCOLOR = \"#123456\"\n!theme plain\nA -> B");
    assert!(
        lines
            .iter()
            .any(|l| l == "skinparam BackgroundColor #123456"),
        "{lines:?}"
    );
    assert!(lines.iter().any(|l| l == "FontSize 22"), "{lines:?}");
    assert!(lines.iter().any(|l| l == "A -> B"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("$BGCOLOR")), "{lines:?}");

    let drawn = |source: &str| {
        crate::parse(source).and_then(|d| match d {
            crate::Diagram::State(d) => crate::state::draw(&d),
            crate::Diagram::Sequence(d) => crate::sequence::draw(&d),
            crate::Diagram::Activity(d) => crate::activity::draw(&d),
            other => panic!("unexpected {other:?}"),
        })
    };
    let state = drawn("@startuml\n!theme plain\ntitle Hello\n[*] --> Idle\n@enduml").unwrap();
    assert!(state.contains("font-size=\"22\""), "{state}");
    assert!(!state.contains("#FEFFDD"), "{state}");
    assert!(state.contains("#FFFFFF"), "{state}");
    let tinted =
        drawn("@startuml\n!$BGCOLOR = \"#123456\"\n!theme plain\n[*] --> Idle\n@enduml").unwrap();
    assert!(tinted.contains("#123456"), "{tinted}");
    drawn("@startuml\n!theme plain\nA -> B : hi\n@enduml").unwrap();
    drawn("@startuml\n!theme plain\nstart\n:go;\nstop\n@enduml").unwrap();

    let table = drawn(
        "@startuml\n[*] --> Idle\nnote right of Idle\n|= a |= b |\n| 1 | 2 |\nend note\nlegend\n|= a |= b |\n| 1 | 2 |\nendlegend\n@enduml",
    )
    .unwrap();
    for word in ["a", "b", "1", "2"] {
        assert!(
            table.contains(&format!(">{word}<")),
            "{word} missing in {table}"
        );
    }
    assert!(table.contains("<line "), "{table}");
}

/// `!pragma teoz true` goes before every `&` in PlantUML: it is read
/// and changes nothing, one engine draws both ways here.
#[test]
fn the_teoz_pragma_is_taken() {
    for value in ["true", "false", "ON"] {
        let source = format!("@startuml\n!pragma teoz {value}\nA -> B\n& B -> C\n@enduml");
        assert!(crate::render(&source).is_ok(), "{value}");
    }
}

/// `!pragma layout …` names PlantUML's layout engine, which Omaspec
/// does without: it changes nothing here.
#[test]
fn the_layout_pragma_is_taken() {
    for engine in ["smetana", "elk"] {
        let source = format!("@startuml\n!pragma layout {engine}\nclass A\n@enduml");
        assert!(crate::render(&source).is_ok(), "{engine}");
    }
}

/// `!pragma useVerticalIf` is handed on to the diagram, which every
/// type takes; without a value it is off, as in PlantUML.
#[test]
fn the_vertical_if_pragma_is_handed_on() {
    for value in [" on", " off", " TRUE", ""] {
        for body in ["A -> B", "start\n:a;\nstop", "class A", "[*] --> A"] {
            let source = format!("@startuml\n!pragma useVerticalIf{value}\n{body}\n@enduml");
            assert!(crate::render(&source).is_ok(), "{value}: {body}");
        }
    }
}

#[test]
fn declines_what_it_cannot_do_and_names_the_line() {
    for (source, line, part) in [
        ("A -> B\n!include common.puml", 1, "!include"),
        ("!includeurl https://example.com/x.puml", 0, "!includeurl"),
        ("!import lib.zip", 0, "!import"),
        ("!theme cerulean", 0, "!theme"),
        ("!pragma svgLinkTarget _top", 0, "!pragma"),
        ("!pragma teoz perhaps", 0, "!pragma"),
        ("!pragma useIntermediatePackages maybe", 0, "on or off"),
        ("!pragma useVerticalIf on please", 0, "on or off"),
        ("title %date()", 0, "%date"),
        ("!if $nope\n!endif", 0, "`$nope` is not defined"),
        ("!if 1\nA -> B", 0, "`!endif`"),
        ("!else", 0, "has no start"),
        ("!while 1\n!endwhile", 0, "too long"),
        (
            "!function $f($x) !return $f($x)\nA : $f(1)",
            0,
            "nests too deep",
        ),
        (
            format!("{}{}", "!if 1\n".repeat(100), "!endif\n".repeat(100)).as_str(),
            64,
            "nests too deep",
        ),
        (
            "!$s = \"ab\"\n!while 1\n!$s = $s + $s\n!endwhile",
            2,
            "too long",
        ),
        ("!define A B\n!define B A\nA", 2, "without end"),
        (
            "!procedure $p($-->x)\nx\n!endprocedure",
            0,
            "`$-->x` is no parameter name",
        ),
        ("!define F(a-b) a-b", 0, "`a-b` is no parameter name"),
        (
            "!procedure $p()\nx\n!endprocedure\nA : $p()",
            3,
            "alone on its line",
        ),
        ("!assert 1 == 2 : \"wrong\"", 0, "wrong"),
    ] {
        let err = declined(&format!("@startuml\n{source}\n@enduml"));
        assert_eq!(err.line, Some(line + 1), "{source}: {err:?}");
        assert!(err.reason.contains(part), "{source}: {}", err.reason);
    }
}

#[test]
fn splits_arguments_and_finds_parentheses() {
    assert_eq!(
        split_args(" \"a, b\" , f(1, 2), 'c,d' "),
        ["\"a, b\"", "f(1, 2)", "'c,d'"]
    );
    assert_eq!(split_args("  "), Vec::<&str>::new());
    assert_eq!(whole_call("$p(\"x)\", 1)"), Some(("$p", "\"x)\", 1")));
    assert_eq!(whole_call("$p(1) more"), None);
    assert_eq!(closing_paren("f(don't)", 1), Some(7));
}

#[test]
fn call_user_func_while_returns_and_budgets_stay_bounded() {
    let chain = vec!["\"%call_user_func\""; 100].join(", ");
    let err = declined(&format!("@startuml\nA : %call_user_func({chain})\n@enduml"));
    assert!(err.reason.contains("nests too deep"), "{}", err.reason);

    // Returning from inside `!while` leaves the depth as it was.
    let loop_fn = concat!(
        "@startuml\n",
        "!function $find()\n!while 1\n!return \"ok\"\n!endwhile\n!endfunction\n",
        "!$i = 0\n!while $i < 80\n!$v = $find()\n!$i = $i + 1\n!endwhile\n",
        "A -> B : $v\n@enduml",
    );
    assert!(crate::render(loop_fn).is_ok());

    // Total written text cannot grow past MAX_OUT_BYTES.
    let flood = concat!(
        "@startuml\n!$s = \"abcd\"\n!$i = 0\n",
        "!while $i < 16\n!$s = $s + $s\n!$i = $i + 1\n!endwhile\n",
        "!$j = 0\n!while $j < 200\nA -> B : $s\n!$j = $j + 1\n!endwhile\n@enduml",
    );
    let err = declined(flood);
    assert!(err.reason.contains("too much text"), "{}", err.reason);

    // Parameterized `!define` checks MAX_TEXT while expanding.
    let body = vec!["x"; 2000].join(" ");
    let arg = "a".repeat(1000);
    let err = declined(&format!(
        "@startuml\n!define M(x) {body}\nM({arg})\n@enduml"
    ));
    assert!(err.reason.contains("grows too long"), "{}", err.reason);
}

#[test]
fn foreach_json_splitstr_and_invoke_procedure_work() {
    // Multi-line JSON object + !foreach + property access + %json_key_exists + %size
    let src = concat!(
        "@startuml\n",
        "!$data = {\n",
        "  \"title\": \"Flow\",\n",
        "  \"steps\": [\n",
        "    {\"from\": \"Alice\", \"to\": \"Bob\", \"msg\": \"hi\"},\n",
        "    {\"from\": \"Bob\", \"to\": \"Carol\", \"msg\": \"yo\"}\n",
        "  ]\n",
        "}\n",
        "!assert %json_key_exists($data, \"steps\")\n",
        "!assert %size($data.steps) == 2\n",
        "title $data.title\n",
        "!foreach $s in $data.steps\n",
        "$s.from -> $s.to : $s.msg\n",
        "!endfor\n",
        "@enduml\n",
    );
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("Flow"), "{svg}");
    assert!(svg.contains("Alice"), "{svg}");
    assert!(svg.contains("Carol"), "{svg}");

    // %splitstr, %splitstr_regex, %get_all_theme, %get_all_stdlib, %invoke_procedure
    let src = concat!(
        "@startuml\n",
        "!procedure $send($a, $b, $m)\n",
        "$a -> $b : $m\n",
        "!endprocedure\n",
        "!$parts = %splitstr(\"A,B,C\", \",\")\n",
        "!assert %size($parts) == 3\n",
        "!$words = %splitstr_regex(\"one  two;three\", \"[\\s;]+\")\n",
        "!assert %size($words) == 3\n",
        "!assert %size(%get_all_theme()) >= 1\n",
        "!assert %size(%get_all_stdlib()) >= 2\n",
        "!$proc = \"$send\"\n",
        "%invoke_procedure($proc, $parts[0], $parts[1], $words[2])\n",
        "@enduml\n",
    );
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("three"), "{svg}");

    // SVG sprite and sizeless hex sprite end-to-end rendering
    let src = concat!(
        "@startuml\n",
        "sprite $badge <svg viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"6\" fill=\"#E68E0D\"/></svg>\n",
        "sprite $dot {\n",
        "0FF0\n",
        "F00F\n",
        "}\n",
        "Alice -> Bob : <$badge> and <$dot>\n",
        "@enduml\n",
    );
    let svg = crate::render(src).unwrap();
    assert!(svg.contains("<circle cx=\"8\" cy=\"8\" r=\"6\""), "{svg}");
    assert!(svg.contains("<rect "), "{svg}");
}
