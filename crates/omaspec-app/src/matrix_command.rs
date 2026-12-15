//! `omaspec matrix`: a state machine as a state-event table
//! (`omaspec_model::matrix`) or a flowchart / component / structure diagram as
//! a square dependency matrix (`omaspec_model::Dsm`, REQ-207, REQ-208);
//! Markdown on standard output or into a `.md` file, a picture in the look of
//! the diagram (`.svg`, `.png`, `.pdf`), or JSON.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use omaspec_model::{Dsm, DsmOrder, Machine, Matrix, matrix};
use serde_json::{Value, json};

use crate::commands::{language, stdout};
use crate::files::{ensure_not_same, read_input, write_atomic};

pub fn run(file: &Path, output: Option<&Path>, json: bool, order: DsmOrder) -> Result<ExitCode> {
    let input = read_input(Some(file))?;
    let lang = language(&input, None);
    if let Some(m) = Machine::read(&input.text, lang) {
        let table = matrix(&m);
        if let Some(output) = output {
            write(
                &m,
                &table,
                (&input.text, lang),
                input.path.as_deref(),
                output,
            )?;
        }
        let mut out = stdout();
        if json {
            let mut report = report(&m, &table);
            report["file"] = json!(file.display().to_string());
            serde_json::to_writer_pretty(&mut out, &report)?;
            writeln!(out)?;
        } else if output.is_none() {
            write!(out, "{}", table.markdown(&m))?;
        }
        return Ok(ExitCode::SUCCESS);
    }

    let place = input
        .path
        .as_deref()
        .and_then(|p| omaspec_render::Place::of(p, None));
    let dsm_graph = omaspec_render::read_dsm(&input.text, lang, place.as_ref())
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let Some(graph) = dsm_graph else {
        bail!(
            "{} is no state machine, flowchart or structure diagram Omaspec reads, so it has no matrix",
            file.display()
        );
    };
    let dsm = Dsm::of(&graph, order);
    if let Some(output) = output {
        write_dsm(
            &dsm,
            (&input.text, lang),
            input.path.as_deref(),
            place.as_ref(),
            output,
        )?;
    }
    let mut out = stdout();
    if json {
        let mut report = dsm.report();
        report["file"] = json!(file.display().to_string());
        serde_json::to_writer_pretty(&mut out, &report)?;
        writeln!(out)?;
    } else if output.is_none() {
        write!(out, "{}", dsm.markdown())?;
    }
    Ok(ExitCode::SUCCESS)
}

/// The state-event table into `output`: Markdown for a .md, else a picture
/// ([`draw`]).
pub(crate) fn write(
    m: &Machine,
    table: &Matrix,
    (source, lang): (&str, omaspec_core::Language),
    file: Option<&Path>,
    output: &Path,
) -> Result<()> {
    ensure_not_same(file, output)?;
    let markdown = output
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    if markdown {
        return write_atomic(output, table.markdown(m).as_bytes());
    }
    draw(source, lang, file, output)
}

/// The dependency matrix `dsm` into `output`: Markdown for `.md`, else a
/// picture (`.svg`, `.png`, `.pdf`) in the diagram's look (REQ-207).
pub(crate) fn write_dsm(
    dsm: &Dsm,
    (source, lang): (&str, omaspec_core::Language),
    file: Option<&Path>,
    place: Option<&omaspec_render::Place>,
    output: &Path,
) -> Result<()> {
    use omaspec_render::export::{self, Format};
    ensure_not_same(file, output)?;
    let markdown = output
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    if markdown {
        return write_atomic(output, dsm.markdown().as_bytes());
    }
    let format = output
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(Format::from_extension)
        .filter(|format| matches!(format, Format::Svg | Format::Png | Format::Pdf))
        .with_context(|| format!("{} is no .md, .svg, .png or .pdf", output.display()))?;
    let table = dsm.table();
    let rendered = omaspec_render::render_dsm_table(source, lang, place, &table)
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let bytes = export::export(&rendered.svg, format, &export::Options::default())?;
    write_atomic(output, &bytes)?;
    Ok(())
}

/// The state machine `source` (at `file`) as a table, drawn in the look of
/// its states into `output`, a .svg, .png or .pdf.
pub(crate) fn draw(
    source: &str,
    lang: omaspec_core::Language,
    file: Option<&Path>,
    output: &Path,
) -> Result<()> {
    use omaspec_render::export::{self, Format};
    ensure_not_same(file, output)?;
    let format = output
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(Format::from_extension)
        .filter(|format| matches!(format, Format::Svg | Format::Png | Format::Pdf))
        .with_context(|| format!("{} is no .md, .svg, .png or .pdf", output.display()))?;
    let place = file.and_then(|file| omaspec_render::Place::of(file, None));
    let rendered = omaspec_render::render_table(source, lang, place.as_ref())
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    let bytes = export::export(&rendered.svg, format, &export::Options::default())?;
    write_atomic(output, &bytes)?;
    Ok(())
}

/// The state-event table as the JSON report and the MCP tool give it: the
/// states, the events, and every cell with what it fires, one-based lines.
pub(crate) fn report(m: &Machine, table: &Matrix) -> Value {
    let name = |s: usize| match m.states[s].name.as_str() {
        "" => "[*]".to_owned(),
        name => name.to_owned(),
    };
    let mut cells = Vec::new();
    for (row, &state) in table.states.iter().enumerate() {
        for (column, event) in table.events.iter().enumerate() {
            let cell = &table.cells[row][column];
            let ways: Vec<Value> = cell
                .ways
                .iter()
                .map(|&t| {
                    let t = &m.transitions[t];
                    json!({
                        "to": name(t.to),
                        "guard": t.trigger.guard,
                        "action": t.trigger.action,
                        "line": t.line + 1,
                    })
                })
                .collect();
            let mut said = json!({
                "state": name(state),
                "event": event,
                "kind": cell.kind.name(),
                "transitions": ways,
            });
            if let Some(from) = cell.from {
                said["from"] = json!(name(from));
            }
            cells.push(said);
        }
    }
    json!({
        "states": table.states.iter().map(|&s| name(s)).collect::<Vec<_>>(),
        "events": table.events,
        "cells": cells,
    })
}
