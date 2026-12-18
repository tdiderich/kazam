//! Agent-facing capability inventory and pipeable worked examples.
use crate::types::ChartKind;
use anyhow::{bail, Context, Result};
use clap::ValueEnum;
use serde::Serialize;
use std::fmt::Write as _;

#[derive(Serialize)]
struct Entry {
    id: &'static str,
    #[serde(rename = "type")]
    component_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
    question: &'static str,
    input: &'static str,
    formats: [&'static str; 2],
    page_html: bool,
    #[serde(skip)]
    yaml: &'static str,
}

macro_rules! entry {
    ($id:literal, $type:literal, $kind:expr, $question:literal, $input:literal) => {
        Entry {
            id: $id,
            component_type: $type,
            kind: $kind,
            question: $question,
            input: $input,
            formats: ["terminal", "svg"],
            page_html: true,
            yaml: include_str!(concat!("examples/", $id, ".yaml")),
        }
    };
}
macro_rules! chart {
    ($id:literal, $q:literal, $input:literal) => {
        entry!($id, "chart", Some($id), $q, $input)
    };
}
macro_rules! diagram {
    ($id:literal, $q:literal, $input:literal) => {
        entry!($id, $id, None, $q, $input)
    };
}
fn chart_entry(kind: ChartKind) -> Entry {
    match kind {
        ChartKind::Bar => chart!(
            "bar",
            "Which categories are larger or smaller?",
            "data: [{label, value}] or series; use nonnegative values for page parity"
        ),
        ChartKind::Timeseries => chart!(
            "timeseries",
            "How does a metric change over time or ordered stages?",
            "data: [{label, value}] or series; leave missing measurements out"
        ),
        ChartKind::Pie => chart!(
            "pie",
            "How do nonnegative categories make up a whole?",
            "data: [{label, value}]"
        ),
        ChartKind::Scatter => chart!(
            "scatter",
            "Do paired numeric values relate, cluster, or have outliers?",
            "points: [{x, y, label?}]"
        ),
        ChartKind::Histogram => chart!(
            "histogram",
            "How are raw numeric observations distributed?",
            "observations and strictly increasing bin_edges"
        ),
    }
}
fn diagram_entry(id: &str) -> Option<Entry> {
    Some(match id {
        "sankey" => diagram!(
            "sankey",
            "How much moves between sources and destinations?",
            "flows: [{source, target, value}]"
        ),
        "venn" => diagram!(
            "venn",
            "What do two or three named sets share?",
            "sets and overlaps"
        ),
        "org_chart" => diagram!(
            "org_chart",
            "Who reports to whom?",
            "people with nested reports"
        ),
        "architecture" => diagram!(
            "architecture",
            "Which systems and layers connect?",
            "nodes, optional layers, and connections"
        ),
        "graph" => diagram!(
            "graph",
            "What depends on what, or how are nodes related?",
            "nodes and edges"
        ),
        "pipeline" => diagram!(
            "pipeline",
            "What stages turn inputs into outputs?",
            "inputs, stages, and outputs"
        ),
        "radar" => diagram!(
            "radar",
            "How do profiles compare across common dimensions?",
            "axes, curves, and optional max"
        ),
        "quadrant" => diagram!(
            "quadrant",
            "Where do ideas fall on two decision axes?",
            "x_axis, y_axis, quadrants, and points"
        ),
        "gauge" => diagram!(
            "gauge",
            "How close is a value to its range limit?",
            "items with values and max"
        ),
        "tree" => diagram!(
            "tree",
            "What are the branches of a hierarchy?",
            "nodes with nested children"
        ),
        "timeline" => diagram!(
            "timeline",
            "What milestones are finished, active, or upcoming?",
            "ordered items with names and status"
        ),
        "sequence" => diagram!(
            "sequence",
            "How should someone walk through parts of a page in order?",
            "target and steps; page embedding requires matching component IDs"
        ),
        _ => return None,
    })
}
fn entries() -> Result<Vec<Entry>> {
    let mut entries: Vec<_> = ChartKind::value_variants()
        .iter()
        .copied()
        .map(chart_entry)
        .collect();
    for id in super::diagrams::KINDS.iter().chain(super::ordered::KINDS) {
        entries.push(diagram_entry(id).with_context(|| {
            format!("missing catalog entry for supported visualization {id:?}")
        })?);
    }
    Ok(entries)
}
pub(super) fn list(json: bool) -> Result<String> {
    let entries = entries()?;
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&entries)?));
    }
    let mut out = String::from("Pick a Kazam visualization (page HTML, terminal, or SVG):\n\n");
    for e in entries {
        let _ = writeln!(out, "  {:<14} {}", e.id, e.question);
        let _ = write!(out, "                 type: {}", e.component_type);
        if let Some(kind) = e.kind {
            let _ = write!(out, " / kind: {kind}");
        }
        let _ = writeln!(out, " · {}", e.input);
    }
    out.push_str("\nStart with YAML: kazam viz --example KIND\nTry it:          kazam viz --example bar | kazam viz -\nExport SVG:      kazam viz --example bar | kazam viz - --format svg > chart.svg\nJSON inventory:  kazam viz --list --json\n");
    Ok(out)
}
pub(super) fn example(id: &str) -> Result<&'static str> {
    let Some(entry) = entries()?.into_iter().find(|e| e.id == id) else {
        bail!("unknown visualization {id:?}; run kazam viz --list for supported kinds");
    };
    Ok(entry.yaml)
}
