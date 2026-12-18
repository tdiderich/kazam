//! Static snapshots of existing ordered page components. Native page HTML
//! remains interactive; these outputs show authored order and relationships.

use std::fmt::Write as _;

use anyhow::{bail, Result};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{
    render::esc,
    types::{Component, SeqStep, TimelineStatus, TreeNode},
};

use super::{clean, Format};

const MAX_ROWS: usize = 240;
const MAX_DEPTH: usize = 24;
const MAX_LINES: usize = 1600;
const SVG_WIDTH: usize = 960;
const LINE_HEIGHT: usize = 20;

struct Row {
    depth: usize,
    parent: Option<usize>,
    text: String,
}

pub(super) const KINDS: &[&str] = &["tree", "timeline", "sequence"];

pub(super) fn supports(kind: &str) -> bool {
    KINDS.contains(&kind)
}

pub(super) fn render(c: &Component, format: Format, width: usize, ascii: bool) -> Result<String> {
    let mut rows = Vec::new();
    let title = match c {
        Component::Tree { nodes, .. } => {
            flatten_tree(nodes, &mut rows)?;
            "Tree".to_owned()
        }
        Component::Timeline { items, .. } => {
            check_count(items.len())?;
            for (index, item) in items.iter().enumerate() {
                let status = match item.status {
                    TimelineStatus::Completed => "completed",
                    TimelineStatus::Active => "active",
                    TimelineStatus::Upcoming => "upcoming",
                };
                rows.push(ordered_row(
                    index,
                    format!("{}. {} [{status}]", index + 1, item.name),
                ));
            }
            "Timeline".to_owned()
        }
        Component::Sequence { target, steps, .. } => {
            check_count(steps.len())?;
            if matches!(format, Format::Terminal) {
                return terminal_sequence(target, steps, width);
            }
            for (index, step) in steps.iter().enumerate() {
                let mut text = format!("Step {}", index + 1);
                if !step.highlight.is_empty() {
                    let _ = write!(text, " [highlights: {}]", step.highlight.join(", "));
                }
                if let Some(note) = &step.note {
                    let _ = write!(text, ": {note}");
                }
                rows.push(ordered_row(index, text));
            }
            format!("Sequence: {target}")
        }
        _ => bail!("unsupported ordered visualization"),
    };
    let title = clean(&title);
    match format {
        Format::Terminal => terminal(&title, &rows, width, ascii),
        Format::Svg => svg(&title, &rows),
    }
}

fn check_count(count: usize) -> Result<()> {
    if count > MAX_ROWS {
        bail!("viz supports up to {MAX_ROWS} entries per ordered visualization");
    }
    Ok(())
}

fn ordered_row(index: usize, text: String) -> Row {
    Row {
        depth: 0,
        parent: index.checked_sub(1),
        text: clean(&text),
    }
}

fn flatten_tree(nodes: &[TreeNode], rows: &mut Vec<Row>) -> Result<()> {
    let mut stack: Vec<_> = nodes.iter().rev().map(|node| (node, 0, None)).collect();
    while let Some((node, depth, parent)) = stack.pop() {
        check_count(rows.len() + 1)?;
        if depth > MAX_DEPTH {
            bail!("trees can be nested at most {MAX_DEPTH} levels for viz");
        }
        let n = rows.len();
        let mut text = format!("{} [{}]", node.label, node.status.label());
        for (field, value) in [
            ("owner", &node.owner),
            ("due", &node.due),
            ("original due", &node.original_due),
        ] {
            if let Some(v) = value {
                let _ = write!(text, "; {field}: {v}");
            }
        }
        if let Some(note) = &node.note {
            let _ = write!(text, "; {note}");
        }
        rows.push(Row {
            depth,
            parent,
            text: clean(&text),
        });
        stack.extend(
            node.children
                .iter()
                .rev()
                .map(|child| (child, depth + 1, Some(n))),
        );
    }
    Ok(())
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut columns = 0;
    for word in text.split_whitespace() {
        if !line.is_empty() {
            if columns + 1 + word.width() > width {
                lines.push(std::mem::take(&mut line));
                columns = 0;
            } else {
                line.push(' ');
                columns += 1;
            }
        }
        for ch in word.chars() {
            let cells = ch.width().unwrap_or(0);
            if columns + cells > width {
                lines.push(std::mem::take(&mut line));
                columns = 0;
            }
            line.push(ch);
            columns += cells;
        }
    }
    lines.push(line);
    lines
}

fn check_lines(n: usize) -> Result<()> {
    if n > MAX_LINES {
        bail!("visualization text exceeds {MAX_LINES} rendered lines");
    }
    Ok(())
}

fn terminal_sequence(target: &str, steps: &[SeqStep], width: usize) -> Result<String> {
    let mut out = String::new();
    let mut line_count = 0;
    let mut row = |indent: &str, text: &str| -> Result<()> {
        let lines = wrap(&clean(text), width - indent.len());
        line_count += lines.len();
        check_lines(line_count)?;
        for line in lines {
            let _ = writeln!(out, "{indent}{line}");
        }
        Ok(())
    };

    row("", "Sequence")?;
    if steps.is_empty() {
        row("", "No data")?;
    } else {
        row("", "")?;
        for (index, step) in steps.iter().enumerate() {
            row("", &format!("Step {}", index + 1))?;
            if let Some(note) = step.note.as_deref().filter(|note| !note.trim().is_empty()) {
                row("  ", note)?;
            }
        }
    }
    row("", "")?;
    row("", "Target:")?;
    row("  ", target)?;
    if steps.iter().any(|step| !step.highlight.is_empty()) {
        row("", "Highlights:")?;
        for (index, step) in steps.iter().enumerate() {
            if !step.highlight.is_empty() {
                row(
                    "  ",
                    &format!("{}: {}", index + 1, step.highlight.join(", ")),
                )?;
            }
        }
    }
    Ok(out)
}

fn terminal(title: &str, rows: &[Row], width: usize, ascii: bool) -> Result<String> {
    let title_lines = wrap(title, width);
    let mut line_count = title_lines.len();
    check_lines(line_count)?;
    let mut out = title_lines.join("\n");
    out.push('\n');
    if rows.is_empty() {
        out.push_str("No data\n");
        return Ok(out);
    }
    for row in rows {
        let max_indent = width / 8;
        let indent = "  ".repeat(row.depth.min(max_indent));
        let marker = match (row.depth > 0, ascii) {
            (true, true) => "|- ",
            (true, false) => "├─ ",
            (false, true) => "*  ",
            (false, false) => "●  ",
        };
        let text = if row.depth > max_indent {
            format!("[depth {}] {}", row.depth, row.text)
        } else {
            row.text.clone()
        };
        let lines = wrap(&text, width - indent.len() - 3);
        line_count += lines.len();
        check_lines(line_count)?;
        for (i, line) in lines.iter().enumerate() {
            let leader = if i == 0 { marker } else { "   " };
            let _ = writeln!(out, "{indent}{leader}{line}");
        }
    }
    Ok(out)
}

fn svg(title: &str, rows: &[Row]) -> Result<String> {
    let title_lines = wrap(title, 89);
    let mut line_count = title_lines.len();
    check_lines(line_count)?;
    let mut body = String::new();
    let mut y = 31;
    for line in title_lines {
        let _ = write!(
            body,
            r#"<text class="heading" x="24" y="{y}">{}</text>"#,
            esc(&line)
        );
        y += 27;
    }
    if rows.is_empty() {
        let _ = write!(body, r#"<text x="24" y="{y}">No data</text>"#);
        y += LINE_HEIGHT;
    }
    let mut positions: Vec<(usize, usize)> = Vec::with_capacity(rows.len());
    y += 8;
    for row in rows {
        let x = 24 + row.depth * 18;
        let lines = wrap(&row.text, (SVG_WIDTH - x - 36) / 8);
        line_count += lines.len();
        check_lines(line_count)?;
        let mark_y = y - 4;
        if let Some(parent) = row.parent {
            let (px, py) = positions[parent];
            let _ = write!(
                body,
                r##"<path d="M{px} {py} V{mark_y} H{x}" fill="none" stroke="#a0aec0"/>"##
            );
        }
        positions.push((x, mark_y));
        let _ = write!(
            body,
            r##"<circle cx="{x}" cy="{mark_y}" r="4" fill="#176891"/>"##
        );
        for line in lines {
            let _ = write!(
                body,
                r#"<text x="{}" y="{y}">{}</text>"#,
                x + 14,
                esc(&line)
            );
            y += LINE_HEIGHT;
        }
        y += 5;
    }
    let h = y + 14;
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SVG_WIDTH}" height="{h}" viewBox="0 0 {SVG_WIDTH} {h}" role="img" aria-labelledby="viz-title"><title id="viz-title">{}</title><rect width="100%" height="100%" fill="white"/><style>text{{font-family:monospace;font-size:13px;fill:#182b42}} .heading{{font-size:20px;font-weight:bold}}</style>{body}</svg>"#,
        esc(title)
    ))
}
