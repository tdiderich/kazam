//! CLI adapters for existing visual components. Page rendering stays the source
//! of truth for SVG diagrams; terminal diagrams favor readable relationships.

mod measurements;

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use anyhow::{bail, Context, Result};
use unicode_width::UnicodeWidthChar;

use crate::{
    render::{charts, components, esc},
    types::{Component, OrgPerson, PipelineItem, VennSet, VennView},
};

use super::{clean, Format};

const LIMIT: usize = 240;

pub(super) fn supports(kind: &str) -> bool {
    matches!(
        kind,
        "sankey"
            | "venn"
            | "org_chart"
            | "architecture"
            | "pipeline"
            | "graph"
            | "radar"
            | "quadrant"
            | "gauge"
    )
}

pub(super) fn render(c: &Component, format: Format, width: usize, ascii: bool) -> Result<String> {
    let (title, size, kind) = match c {
        Component::Sankey {
            title,
            height,
            flows,
            ..
        } => {
            if flows.iter().any(|flow| {
                flow.source == flow.target
                    || !flow.value.is_finite()
                    || !(0.0..=1e100).contains(&flow.value)
            }) {
                bail!("Sankey flows need distinct endpoints and finite nonnegative values");
            }
            (title, height, "Sankey")
        }
        Component::Venn {
            title,
            sets,
            overlaps,
            ..
        } => {
            if sets.len() > 3 {
                bail!("Venn diagrams support up to three sets");
            }
            let mut regions = HashSet::new();
            for overlap in overlaps {
                let mut region = overlap.sets.clone();
                region.sort_unstable();
                if !(2..=3).contains(&region.len())
                    || region.iter().any(|&i| i >= sets.len())
                    || region.windows(2).any(|pair| pair[0] == pair[1])
                    || !regions.insert(region)
                {
                    bail!(
                        "Venn overlaps must identify a unique region of two or three distinct sets"
                    );
                }
            }
            (title, &None, "Venn")
        }
        Component::OrgChart { title, .. } => (title, &None, "Org chart"),
        Component::Architecture { title, height, .. } => (title, height, "Architecture"),
        Component::Graph { title, height, .. } => (title, height, "Graph"),
        Component::Pipeline { title, height, .. } => (title, height, "Pipeline"),
        Component::Radar {
            title,
            height,
            axes,
            curves,
            max,
            ..
        } => {
            measurements::validate_radar(axes, curves, *max)?;
            if height.is_some_and(|v| v < 128) {
                bail!("radar height must be at least 128 pixels");
            }
            (title, height, "Radar")
        }
        Component::Quadrant {
            title,
            height,
            quadrants,
            points,
            ..
        } => {
            measurements::validate_quadrant(quadrants, points)?;
            (title, height, "Quadrant")
        }
        Component::Gauge {
            title, items, max, ..
        } => {
            measurements::validate_gauge(items, *max)?;
            (title, &None, "Gauge")
        }
        _ => bail!("unsupported diagram component"),
    };
    if size.is_some_and(|h| !(80..=1600).contains(&h)) {
        bail!("diagram height must be between 80 and 1600 pixels");
    }
    let n = match c {
        Component::Sankey { flows, .. } => flows.len(),
        Component::Venn { sets, overlaps, .. } => sets.len() + overlaps.len(),
        Component::OrgChart { people, .. } => count_people(people)?,
        Component::Architecture {
            nodes, connections, ..
        } => nodes.len() + connections.len(),
        Component::Graph {
            nodes,
            edges,
            groups,
            ..
        } => nodes.len() + edges.len() + groups.len(),
        Component::Pipeline {
            stages,
            inputs,
            outputs,
            context,
            ..
        } => {
            stages.iter().map(|s| s.capabilities.len()).sum::<usize>()
                + stages.len()
                + inputs.len()
                + outputs.len()
                + context.len()
        }
        Component::Radar { axes, curves, .. } => {
            axes.len() + curves.iter().map(|c| c.values.len()).sum::<usize>()
        }
        Component::Quadrant { points, .. } => points.len(),
        Component::Gauge { items, .. } => items.len(),
        _ => unreachable!(),
    };
    if n > LIMIT {
        bail!("viz supports up to {LIMIT} entries per diagram");
    }
    match c {
        Component::Sankey { flows, .. } => {
            reject_cycles(flows.iter().map(|f| (f.source.as_str(), f.target.as_str())))?;
        }
        Component::Architecture {
            nodes, connections, ..
        } => {
            let ids: HashSet<_> = nodes.iter().map(|n| n.id.as_str()).collect();
            if ids.len() != nodes.len()
                || connections
                    .iter()
                    .any(|c| !ids.contains(c.from.as_str()) || !ids.contains(c.to.as_str()))
            {
                bail!("architecture needs unique node identifiers and known connection endpoints");
            }
            reject_cycles(connections.iter().map(|e| (e.from.as_str(), e.to.as_str())))?;
        }
        Component::Graph { nodes, .. }
            if nodes.iter().any(|n| {
                n.row.is_some_and(|i| i >= LIMIT as u32)
                    || n.column.is_some_and(|i| i >= LIMIT as u32)
            }) =>
        {
            bail!("graph row and column indexes must be smaller than {LIMIT}");
        }
        _ => {}
    }
    let name = title.as_deref().filter(|s| !s.is_empty()).unwrap_or(kind);
    if n == 0 {
        return Ok(match format {
            Format::Terminal => format!("{}\nNo data\n", clean(name)),
            Format::Svg => wrap_svg(name, 640.0, 70.0, r#"<text x="20" y="40">No data</text>"#),
        });
    }
    match format {
        Format::Terminal => Ok(terminal(c, name, width, ascii)),
        Format::Svg => svg(c, name),
    }
}

// The page renderers lay out these two variants as directed acyclic
// flows. Reject cycles before entering their layout loops.
fn reject_cycles<'a>(edges: impl Iterator<Item = (&'a str, &'a str)>) -> Result<()> {
    let mut indegree = HashMap::<&str, usize>::new();
    let mut links = HashMap::<&str, Vec<&str>>::new();
    for (from, to) in edges {
        indegree.entry(from).or_default();
        *indegree.entry(to).or_default() += 1;
        links.entry(from).or_default().push(to);
    }
    let mut ready: Vec<_> = indegree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(&id, _)| id)
        .collect();
    let mut seen = 0;
    while let Some(id) = ready.pop() {
        seen += 1;
        if let Some(targets) = links.get(id) {
            for &target in targets {
                let degree = indegree.get_mut(target).unwrap();
                *degree -= 1;
                if *degree == 0 {
                    ready.push(target);
                }
            }
        }
    }
    if seen != indegree.len() {
        bail!(
            "layout does not support cycles in this diagram; use type: graph for a general graph"
        );
    }
    Ok(())
}

fn count_people(people: &[OrgPerson]) -> Result<usize> {
    let mut stack: Vec<(&OrgPerson, usize)> = people.iter().map(|p| (p, 0)).collect();
    let mut n = 0;
    while let Some((person, depth)) = stack.pop() {
        n += 1;
        if depth > 24 {
            bail!("org charts can be nested at most 24 levels for viz");
        }
        if n > LIMIT {
            bail!("viz supports up to {LIMIT} people per org chart");
        }
        stack.extend(person.reports.iter().map(|report| (report, depth + 1)));
    }
    Ok(n)
}

/// Wrap literal labels, rather than cutting off an edge, a count, or a name.
fn line(out: &mut String, s: &str, width: usize) {
    let mut columns = 0;
    for c in clean(s).chars() {
        let w = c.width().unwrap_or(0);
        if columns + w > width {
            out.push('\n');
            columns = 0;
        }
        out.push(c);
        columns += w;
    }
    out.push('\n');
}

fn terminal(c: &Component, name: &str, width: usize, ascii: bool) -> String {
    let mut out = String::new();
    line(&mut out, name, width);
    let arrow = if ascii { "->" } else { "→" };
    let connector = if ascii { "|" } else { "│" };
    match c {
        Component::Sankey { flows, .. } => {
            let max = flows.iter().map(|f| f.value).fold(0.0_f64, f64::max);
            for flow in flows {
                line(
                    &mut out,
                    &format!("{} {arrow} {}  {}", flow.source, flow.target, flow.value),
                    width,
                );
                if flow.value > 0.0 {
                    let size = ((flow.value / max * (width - 2) as f64).round() as usize).max(1);
                    let bar = if ascii { "#" } else { "█" };
                    let _ = writeln!(&mut out, "  {}", bar.repeat(size));
                }
            }
        }
        Component::Venn { sets, overlaps, .. } => {
            venn_regions(&mut out, sets, width, ascii);
            for (i, set) in sets.iter().enumerate() {
                line(
                    &mut out,
                    &format!("{}  {}", char::from(b'A' + i as u8), set.label),
                    width,
                );
            }
            let meet = if ascii { " & " } else { " ∩ " };
            for overlap in overlaps {
                let indices = overlap
                    .sets
                    .iter()
                    .map(|&i| char::from(b'A' + i as u8).to_string())
                    .collect::<Vec<_>>()
                    .join(meet);
                let label = overlap
                    .label
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("overlap");
                line(&mut out, &format!("{indices}: {label}"), width);
            }
        }
        Component::OrgChart { people, .. } => {
            for p in people {
                org_terminal(&mut out, p, &[], None, width, ascii);
            }
        }
        Component::Architecture {
            nodes, connections, ..
        } => {
            for edge in connections {
                let from = nodes
                    .iter()
                    .find(|n| n.id == edge.from)
                    .map_or(edge.from.as_str(), |n| &n.label);
                let to = nodes
                    .iter()
                    .find(|n| n.id == edge.to)
                    .map_or(edge.to.as_str(), |n| &n.label);
                edge_line(&mut out, from, to, edge.label.as_deref(), arrow, width);
            }
            for n in nodes {
                if n.detail.is_some() || !connections.iter().any(|e| e.from == n.id || e.to == n.id)
                {
                    node_line(&mut out, &n.label, n.detail.as_deref(), width);
                }
            }
        }
        Component::Graph {
            nodes,
            edges,
            groups,
            ..
        } => {
            let label = |endpoint: &str| -> String {
                if let Some(n) = nodes.iter().find(|n| n.id == endpoint) {
                    return n.label.clone();
                }
                if let Some((id, port)) = endpoint.split_once(':') {
                    if let Some(n) = nodes.iter().find(|n| n.id == id) {
                        return format!("{}:{port}", n.label);
                    }
                }
                endpoint.to_string()
            };
            for edge in edges {
                edge_line(
                    &mut out,
                    &label(&edge.from),
                    &label(&edge.to),
                    edge.label.as_deref(),
                    arrow,
                    width,
                );
            }
            for group in groups {
                let name = group.label.as_deref().unwrap_or(&group.id);
                let parent = group.parent.as_deref().map(|p| {
                    groups
                        .iter()
                        .find(|g| g.id == p)
                        .and_then(|g| g.label.as_deref())
                        .unwrap_or(p)
                });
                let header =
                    parent.map_or_else(|| format!("[{name}]"), |p| format!("[{p} / {name}]"));
                line(&mut out, &header, width);
                for n in nodes
                    .iter()
                    .filter(|n| n.group.as_deref() == Some(&group.id))
                {
                    node_line(&mut out, &n.label, n.detail.as_deref(), width);
                }
            }
            for n in nodes
                .iter()
                .filter(|n| !groups.iter().any(|g| n.group.as_deref() == Some(&g.id)))
            {
                if n.detail.is_some()
                    || !edges.iter().any(|e| {
                        [&e.from, &e.to].iter().any(|s| {
                            s.as_str() == n.id
                                || s.split_once(':').is_some_and(|(id, _)| id == n.id)
                        })
                    })
                {
                    node_line(&mut out, &n.label, n.detail.as_deref(), width);
                }
            }
        }
        Component::Pipeline {
            inputs,
            stages,
            outputs,
            context,
            ..
        } => {
            let items = |out: &mut String, name: &str, entries: &[PipelineItem]| {
                if !entries.is_empty() {
                    line(out, name, width);
                    for item in entries {
                        node_line(out, &item.label, item.detail.as_deref(), width);
                    }
                }
            };
            items(&mut out, "[Inputs]", inputs);
            for stage in stages {
                line(&mut out, if ascii { "  v" } else { "  ↓" }, width);
                node_line(&mut out, &stage.label, stage.detail.as_deref(), width);
                for capability in &stage.capabilities {
                    let label = capability.detail.as_ref().map_or_else(
                        || capability.label.clone(),
                        |d| format!("{}: {d}", capability.label),
                    );
                    line(&mut out, &format!("  {connector} {label}"), width);
                }
            }
            if !outputs.is_empty() {
                line(&mut out, if ascii { "  v" } else { "  ↓" }, width);
                items(&mut out, "[Outputs]", outputs);
            }
            items(&mut out, "[Context]", context);
        }
        Component::Radar {
            axes, curves, max, ..
        } => {
            measurements::radar(&mut out, axes, curves, *max, width, ascii);
        }
        Component::Quadrant {
            x_axis,
            y_axis,
            quadrants,
            points,
            ..
        } => {
            measurements::quadrant(&mut out, x_axis, y_axis, quadrants, points, width, ascii);
        }
        Component::Gauge { items, max, .. } => {
            measurements::gauge(&mut out, items, *max, width, ascii);
        }
        _ => unreachable!(),
    }
    out
}

fn node_line(out: &mut String, label: &str, detail: Option<&str>, width: usize) {
    let s = detail.map_or_else(|| format!("  [{label}]"), |d| format!("  [{label}] {d}"));
    line(out, &s, width);
}

fn edge_line(
    out: &mut String,
    from: &str,
    to: &str,
    label: Option<&str>,
    arrow: &str,
    width: usize,
) {
    let s = label.filter(|l| !l.is_empty()).map_or_else(
        || format!("[{from}] {arrow} [{to}]"),
        |l| format!("[{from}] -({l}){arrow} [{to}]"),
    );
    line(out, &s, width);
}

fn org_terminal(
    out: &mut String,
    person: &OrgPerson,
    ancestors_last: &[bool],
    parent: Option<(&str, bool)>,
    width: usize,
    ascii: bool,
) {
    let (pipe, elbow, branch) = if ascii {
        ("|  ", "\\- ", "+- ")
    } else {
        ("│  ", "└─ ", "├─ ")
    };
    let mut prefix = String::new();
    if let Some((parent_name, last)) = parent {
        if (ancestors_last.len() + 1) * 3 > width / 2 {
            let arrow = if ascii { "->" } else { "→" };
            prefix = format!("{parent_name} {arrow} ");
        } else {
            for &was_last in ancestors_last {
                prefix.push_str(if was_last { "   " } else { pipe });
            }
            prefix.push_str(if last { elbow } else { branch });
        }
    }
    let tag = person
        .tags
        .iter()
        .map(|t| t.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let title = person
        .title
        .as_ref()
        .map_or(String::new(), |t| format!(": {t}"));
    let tag = if tag.is_empty() {
        tag
    } else {
        format!(" [{tag}]")
    };
    line(out, &format!("{prefix}{}{title}{tag}", person.name), width);
    let mut next = ancestors_last.to_vec();
    if let Some((_, last)) = parent {
        next.push(last);
    }
    for (i, child) in person.reports.iter().enumerate() {
        org_terminal(
            out,
            child,
            &next,
            Some((&person.name, i + 1 == person.reports.len())),
            width,
            ascii,
        );
    }
}

fn venn_regions(out: &mut String, sets: &[VennSet], width: usize, ascii: bool) {
    let centers: &[(f64, f64)] = match sets.len() {
        1 => &[(0.0, 0.0)],
        2 => &[(-0.54, 0.0), (0.54, 0.0)],
        _ => &[(-0.54, -0.32), (0.54, -0.32), (0.0, 0.58)],
    };
    let height = if sets.len() == 3 { 11 } else { 8 };
    let columns = width.min(32);
    let symbols = if ascii {
        [' ', 'A', 'B', '+', 'C', '*', '=', '@']
    } else {
        [' ', '░', '▒', '▓', '▧', '▨', '▩', '█']
    };
    for y in 0..height {
        let mut row = String::new();
        for x in 0..columns {
            let x = (x as f64 / (columns - 1) as f64 - 0.5) * 3.3;
            let y = (y as f64 / (height - 1) as f64 - 0.5) * if height == 11 { 3.25 } else { 2.4 };
            let mut region = 0;
            for (i, &(cx, cy)) in centers.iter().enumerate() {
                if (x - cx).powi(2) + (y - cy).powi(2) <= 1.0 {
                    region |= 1 << i;
                }
            }
            row.push(symbols[region]);
        }
        let _ = writeln!(out, "{}", row.trim_end());
    }
    if sets.len() == 1 {
        line(out, &format!("{} A", symbols[1]), width);
    } else if sets.len() == 2 {
        line(
            out,
            &format!("{} A   {} B   {} AB", symbols[1], symbols[2], symbols[3]),
            width,
        );
    } else {
        line(
            out,
            &format!(
                "{} A   {} B   {} C   {} AB",
                symbols[1], symbols[2], symbols[4], symbols[3]
            ),
            width,
        );
        line(
            out,
            &format!("{} AC  {} BC  {} ABC", symbols[5], symbols[6], symbols[7]),
            width,
        );
    }
}

/// Use only the markup emitted by Kazam's existing diagram renders. Never
/// copy arbitrary SVG/HTML from the source YAML into an exported document.
fn svg(c: &Component, name: &str) -> Result<String> {
    let rendered = match c {
        Component::Sankey {
            title,
            height,
            flows,
            colors,
            palette,
            ..
        } => charts::with_palette(*palette, || {
            charts::render_sankey(title, *height, flows, colors)
        }),
        Component::Venn { sets, overlaps, .. } => {
            if sets.is_empty() {
                return Ok(wrap_svg(
                    name,
                    640.0,
                    70.0,
                    r#"<text x="20" y="40">No data</text>"#,
                ));
            }
            components::venn(sets, overlaps, Some(name), VennView::Venn)
        }
        Component::OrgChart { people, .. } => return Ok(org_svg(name, people)),
        Component::Architecture {
            title,
            height,
            direction,
            nodes,
            connections,
            ..
        } => charts::render_architecture(title, *height, *direction, nodes, connections),
        Component::Graph {
            title,
            height,
            direction,
            nodes,
            edges,
            groups,
            row_labels,
            ..
        } => charts::render_graph(title, *height, *direction, nodes, edges, groups, row_labels),
        Component::Pipeline {
            title,
            height,
            inputs,
            stages,
            outputs,
            context,
            ..
        } => charts::render_pipeline(title, *height, inputs, stages, outputs, context),
        Component::Radar {
            title,
            height,
            axes,
            curves,
            max,
            palette,
            ..
        } => charts::with_palette(*palette, || {
            charts::render_radar(title, *height, axes, curves, *max)
        }),
        Component::Quadrant {
            title,
            height,
            x_axis,
            y_axis,
            quadrants,
            points,
            palette,
            ..
        } => charts::with_palette(*palette, || {
            charts::render_quadrant(title, *height, x_axis, y_axis, quadrants, points)
        }),
        Component::Gauge {
            items,
            columns,
            max,
            ..
        } => {
            return measurements::gauge_svg(name, items, *columns, *max);
        }
        _ => unreachable!(),
    };
    let start = rendered
        .html
        .find(if matches!(c, Component::Venn { .. }) {
            "<svg class=\"c-venn-svg\""
        } else {
            "<svg viewBox="
        })
        .context("diagram did not produce an SVG plot")?;
    let plot = &rendered.html[start..];
    let end_tag = plot
        .find("</svg>")
        .context("diagram has an incomplete SVG plot")?;
    let open_end = plot
        .find('>')
        .context("diagram has an incomplete SVG header")?;
    let opening = &plot[..open_end];
    let vb = opening
        .split_once("viewBox=\"")
        .and_then(|(_, tail)| tail.split_once('"'))
        .map(|(v, _)| v)
        .context("diagram SVG has no view box")?;
    let bounds = vb
        .split_ascii_whitespace()
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()?;
    let [_, _, width, height] = bounds.as_slice() else {
        bail!("diagram SVG has an invalid view box")
    };
    if !width.is_finite() || !height.is_finite() || *width <= 0.0 || *height <= 0.0 {
        bail!("diagram SVG has invalid dimensions");
    }
    let inner = &plot[open_end + 1..end_tag];
    let inner = standalone_colors(inner);
    let description = if let Component::Sankey { flows, .. } = c {
        let labels: Vec<_> = flows
            .iter()
            .map(|f| format!("{} → {}: {}", clean(&f.source), clean(&f.target), f.value))
            .collect();
        format!("<desc>{}</desc>", esc(&labels.join("\n")))
    } else {
        String::new()
    };
    let nested = format!(
        r#"<svg x="0" y="44" width="{width}" height="{height}" viewBox="{vb}">{description}{inner}</svg>"#
    );
    Ok(wrap_svg(name, *width, height + 44.0, &nested))
}

/// Resolve theme tokens as literal colors for older SVG readers and PDF
/// converters as well as browsers. Standalone output uses a light palette.
fn standalone_colors(s: &str) -> String {
    let mut out = s.to_string();
    for (from, to) in [
        ("var(--text-rgb)", "17,24,39"),
        ("var(--bg)", "#ffffff"),
        ("var(--bg,#121113)", "#ffffff"),
        ("var(--text)", "#111827"),
        ("var(--text-muted)", "#475569"),
        ("var(--teal)", "#0f766e"),
        ("var(--green)", "#15803d"),
        ("var(--yellow)", "#a16207"),
        ("var(--red)", "#b91c1c"),
        ("var(--chart-1)", "#0f766e"),
        ("var(--chart-2)", "#15803d"),
        ("var(--chart-3)", "#a16207"),
        ("var(--chart-4)", "#b91c1c"),
        ("var(--chart-5)", "#4338ca"),
        ("var(--chart-6)", "#475569"),
    ] {
        // Replace only in markup, never in user-supplied character data.
        let mut safe = String::new();
        let mut rest = out.as_str();
        while let Some((literal, tag)) = rest.split_once('<') {
            safe.push_str(literal);
            safe.push('<');
            if let Some((attrs, suffix)) = tag.split_once('>') {
                safe.push_str(&attrs.replace(from, to));
                safe.push('>');
                rest = suffix;
            } else {
                rest = tag;
                break;
            }
        }
        safe.push_str(rest);
        out = safe;
    }
    // YAML can contain escaped control characters even though SVG XML cannot.
    out.chars().filter(|&c| matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')).collect()
}

fn wrap_svg(name: &str, width: f64, height: f64, body: &str) -> String {
    let name = esc(&clean(name));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-labelledby="diagram-title">
<title id="diagram-title">{name}</title>
<style>
text{{fill:#111827;font:14px system-ui,sans-serif}}
.heading{{font-weight:650;font-size:20px}}
.c-quadrant-cross{{stroke:#64748b;stroke-width:1}}
.c-quadrant-zone-label,.c-chart-axis{{fill:#475569;font-size:12px}}
.c-gauge-value{{font-size:13px;font-weight:650}}
.c-chart-empty,.c-arch-node-detail,.c-arch-edge-label,.c-sankey-value{{fill:#475569;font-size:12px}}
.c-sankey-label,.c-arch-node-label{{font-weight:600}}
.c-sankey-chip{{fill:white;fill-opacity:.90;stroke:#e2e8f0}}
.c-venn-circle{{fill:#0f766e;fill-opacity:.16;stroke:#0f766e;stroke-width:1.8}}
.c-venn-circle-green{{fill:#15803d;stroke:#15803d}}
.c-venn-circle-yellow{{fill:#a16207;stroke:#a16207}}
.c-venn-circle-red{{fill:#b91c1c;stroke:#b91c1c}}
.c-venn-label{{font-weight:650}}
</style>
<rect width="100%" height="100%" fill="white"/>
<text class="heading" x="18" y="29">{name}</text>
{body}
</svg>
"##
    )
}

fn org_svg(name: &str, people: &[OrgPerson]) -> String {
    let mut body = String::new();
    let mut row = 0;
    let mut width = 660.0_f64;
    fn visit(
        out: &mut String,
        p: &OrgPerson,
        row: &mut u32,
        depth: u32,
        parent: Option<(u32, u32)>,
        width: &mut f64,
    ) {
        let x = 18 + depth * 20;
        let y = 60 + *row * 42;
        *row += 1;
        let label = clean(&p.name);
        let detail = p
            .title
            .iter()
            .map(String::as_str)
            .chain(p.tags.iter().map(|t| t.label.as_str()))
            .map(clean)
            .collect::<Vec<_>>()
            .join(" · ");
        let widest = label.chars().count().max(detail.chars().count()) as f64;
        let card_w = (widest.mul_add(8.5, 24.0)).max(180.0);
        *width = width.max(f64::from(x) + card_w + 18.0);
        if let Some((px, py)) = parent {
            let track = x - 7;
            let mid = y + 17;
            let _ = write!(
                out,
                r##"<path d="M {px} {py} H {track} V {mid} H {x}" fill="none" stroke="#94a3b8" stroke-width="1.5"/>"##
            );
        }
        let color = p.color.hex();
        let label = esc(&label);
        let detail = esc(&detail);
        let _ = write!(
            out,
            r##"<rect x="{x}" y="{y}" width="{card_w}" height="34" rx="5" fill="#f8fafc" stroke="#cbd5e1"/><rect x="{x}" y="{y}" width="4" height="34" rx="2" fill="{color}"/><text x="{}" y="{}" font-weight="600">{label}</text>"##,
            x + 11,
            y + if detail.is_empty() { 22 } else { 14 }
        );
        if !detail.is_empty() {
            let _ = write!(
                out,
                r#"<text x="{}" y="{}" class="c-arch-node-detail">{detail}</text>"#,
                x + 11,
                y + 28
            );
        }
        for report in &p.reports {
            visit(out, report, row, depth + 1, Some((x + 9, y + 34)), width);
        }
    }
    for person in people {
        visit(&mut body, person, &mut row, 0, None, &mut width);
    }
    wrap_svg(name, width, f64::from(68 + row * 42), &body)
}
