//! Static equivalents for visuals which use HTML layout in the page.
use std::fmt::Write as _;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{
    render::{charts, components, esc},
    types::{ChartPalette, OrgPerson, RadarCurve, SemColor, VennOverlap, VennSet},
    viz::clean,
};

use super::{standalone_colors, wrap_svg};

fn one_line(s: &str, budget: usize) -> String {
    let s = clean(s);
    if s.width() <= budget {
        return s;
    }
    let mut used = 0;
    let mut out = String::new();
    for c in s.chars() {
        let w = c.width().unwrap_or(0);
        if used + w >= budget {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

fn ink(color: SemColor) -> &'static str {
    match color {
        SemColor::Default => "#46544e",
        SemColor::Teal => "#0f766e",
        SemColor::Green => "#15803d",
        SemColor::Yellow => "#a16207",
        SemColor::Red => "#b91c1c",
    }
}

struct OrgLayout<'a> {
    person: &'a OrgPerson,
    children: Vec<OrgLayout<'a>>,
    span: u32,
}

const CARD_W: u32 = 184;
const CARD_H: u32 = 72;
const SIBLING_GAP: u32 = 18;
const LEVEL_H: u32 = 108;

impl<'a> OrgLayout<'a> {
    fn new(person: &'a OrgPerson) -> Self {
        let children: Vec<_> = person.reports.iter().map(Self::new).collect();
        let span = if children.is_empty() {
            CARD_W
        } else {
            children.iter().map(|child| child.span).sum::<u32>()
                + (children.len() as u32 - 1) * SIBLING_GAP
        };
        Self {
            person,
            children,
            span,
        }
    }

    fn draw(&self, out: &mut String, left: u32, y: u32, bottom: &mut u32) {
        let p = self.person;
        let x = left + (self.span - CARD_W) / 2;
        let cx = x + CARD_W / 2;
        let mid_y = y + CARD_H + (LEVEL_H - CARD_H) / 2;
        let next_y = y + LEVEL_H;
        *bottom = (*bottom).max(y + CARD_H);
        if !self.children.is_empty() {
            let first = left + self.children[0].span / 2;
            let last = left + self.span - self.children.last().unwrap().span.div_ceil(2);
            let foot = y + CARD_H;
            let _ = write!(
                out,
                r#"<path class="c-org-connector" d="M {cx} {foot} V {mid_y} M {first} {mid_y} H {last}"/>"#
            );
        }
        let color = ink(p.color);
        let label = esc(&one_line(&p.name, 21));
        let full_title = p.title.as_deref().unwrap_or("");
        let detail = esc(&one_line(full_title, 25));
        let tags = p
            .tags
            .iter()
            .map(|t| clean(&t.label))
            .collect::<Vec<_>>()
            .join(", ");
        let full_label = esc(&clean(&p.name));
        let full_detail = esc(&clean(full_title));
        let full_tags = esc(&tags);
        let _ = write!(
            out,
            r#"<g class="c-org-card"><title>{full_label} — {full_detail} {full_tags}</title><rect class="c-org-box" x="{x}" y="{y}" width="{CARD_W}" height="{CARD_H}" rx="10"/>"#
        );
        if !matches!(p.color, SemColor::Default) {
            let _ = write!(
                out,
                r#"<line x1="{}" x2="{}" y1="{}" y2="{}" stroke="{color}" stroke-width="3" stroke-linecap="round"/>"#,
                x + 2,
                x + 2,
                y + 10,
                y + CARD_H - 10
            );
        }
        let name_y = y + if detail.is_empty() && tags.is_empty() {
            42
        } else {
            26
        };
        let _ = write!(
            out,
            r#"<text class="c-org-name" x="{cx}" y="{name_y}" text-anchor="middle">{label}</text>"#
        );
        if !detail.is_empty() {
            let _ = write!(
                out,
                r#"<text class="c-org-detail" x="{cx}" y="{}" text-anchor="middle">{detail}</text>"#,
                y + 44
            );
        }
        if !tags.is_empty() {
            let badge_text = one_line(&tags, 25);
            let label_width = (badge_text.width() as u32 * 6 + 14).min(CARD_W - 16);
            let badge_x = cx - label_width / 2;
            let badge_color = ink(p.tags[0].color);
            let badge_text = esc(&badge_text);
            let _ = write!(
                out,
                r#"<rect x="{badge_x}" y="{}" width="{label_width}" height="16" rx="8" fill="{badge_color}" fill-opacity=".12"/><text class="c-org-tag" x="{cx}" y="{}" fill="{badge_color}" text-anchor="middle">{badge_text}</text>"#,
                y + 50,
                y + 62
            );
        }
        out.push_str("</g>");
        let mut child_left = left;
        for child in &self.children {
            let child_x = child_left + child.span / 2;
            let _ = write!(
                out,
                r#"<path class="c-org-connector" d="M {child_x} {mid_y} V {next_y}"/>"#
            );
            child.draw(out, child_left, next_y, bottom);
            child_left += child.span + SIBLING_GAP;
        }
    }
}

pub(super) fn org_svg(name: &str, people: &[OrgPerson]) -> String {
    let forest: Vec<_> = people.iter().map(OrgLayout::new).collect();
    let span = forest.iter().map(|root| root.span).sum::<u32>()
        + forest.len().saturating_sub(1) as u32 * SIBLING_GAP;
    let width = (span + 44).max(380);
    let mut left = (width - span) / 2;
    let mut bottom = 0;
    let mut body = String::new();
    for root in &forest {
        root.draw(&mut body, left, 52, &mut bottom);
        left += root.span + SIBLING_GAP;
    }
    wrap_svg(name, f64::from(width), f64::from(bottom + 22), &body)
}

pub(super) fn venn_matrix(name: &str, sets: &[VennSet], overlaps: &[VennOverlap]) -> String {
    let mut body = String::from(r#"<g class="c-venn-matrix">"#);
    let labels: Vec<_> = sets
        .iter()
        .map(|s| components::venn_split_label(&s.label))
        .collect();
    let n = sets.len();
    let cell_w = 144;
    let cell_h = 42;
    let left = 20;
    let top = 52;
    let width = left * 2 + (n + 1) * cell_w;
    let height = top + (n + 1 + usize::from(n == 3)) * cell_h + 20;
    let find_label = |indices: &[usize]| {
        overlaps
            .iter()
            .find(|entry| {
                entry.sets.len() == indices.len() && indices.iter().all(|i| entry.sets.contains(i))
            })
            .and_then(|o| o.label.as_deref())
            .filter(|label| !label.trim().is_empty())
            .unwrap_or("—")
    };
    let mut draw = |row: usize, col: usize, span: usize, class: &str, label: &str, color: &str| {
        let x = left + col * cell_w;
        let y = top + row * cell_h;
        let width = cell_w * span;
        let cx = x + width / 2;
        let label_full = esc(&clean(label));
        let brief = esc(&one_line(label, 20 * span));
        let _ = write!(
            body,
            r#"<g class="{class}"><title>{label_full}</title><rect x="{x}" y="{y}" width="{width}" height="{cell_h}"/><text x="{cx}" y="{}" text-anchor="middle" fill="{color}">{brief}</text></g>"#,
            y + 26
        );
    };
    draw(0, 0, 1, "c-venn-head-cell", "", "#46544e");
    for (i, (label, _)) in labels.iter().enumerate() {
        draw(0, i + 1, 1, "c-venn-head-cell", label, ink(sets[i].color));
    }
    for (i, (label, count)) in labels.iter().enumerate() {
        draw(i + 1, 0, 1, "c-venn-head-cell", label, ink(sets[i].color));
        for j in 0..n {
            if i == j {
                draw(
                    i + 1,
                    j + 1,
                    1,
                    "c-venn-total-cell",
                    if count.is_empty() { "—" } else { count },
                    "#166534",
                );
            } else {
                let value = find_label(&[i, j]);
                let (class, color) = if value == "—" {
                    ("c-venn-empty-cell", "#64748b")
                } else {
                    ("c-venn-overlap-cell", "#854d0e")
                };
                draw(i + 1, j + 1, 1, class, value, color);
            }
        }
    }
    if n == 3 {
        draw(n + 1, 0, 1, "c-venn-head-cell", "All 3", "#46544e");
        draw(
            n + 1,
            1,
            n,
            "c-venn-all-cell",
            find_label(&[0, 1, 2]),
            "#115e59",
        );
    }
    body.push_str("</g>");
    wrap_svg(name, width as f64, height as f64, &body)
}

pub(super) fn radar_legend(
    curves: &[RadarCurve],
    palette: ChartPalette,
    width: f64,
    top: f64,
) -> (String, f64) {
    if curves.len() < 2 {
        return (String::new(), 0.0);
    }
    let mut body = String::from(r#"<g class="c-radar-legend">"#);
    let cols = ((width - 40.0) / 172.0).floor().max(1.0) as usize;
    let cell = (width - 40.0) / cols as f64;
    for (i, curve) in curves.iter().enumerate() {
        let x = 20.0 + (i % cols) as f64 * cell;
        let y = top + 12.0 + (i / cols) as f64 * 20.0;
        let fill = charts::with_palette(palette, || charts::series_color(curve.color, i));
        let label = esc(&one_line(&curve.label, ((cell - 22.0) / 7.5) as usize));
        let full = esc(&clean(&curve.label));
        let _ = write!(
            body,
            r#"<g><title>{full}</title><rect x="{x}" y="{}" width="10" height="10" rx="2" fill="{fill}"/><text x="{}" y="{y}">{label}</text></g>"#,
            y - 8.0,
            x + 16.0
        );
    }
    body.push_str("</g>");
    (
        standalone_colors(&body),
        curves.len().div_ceil(cols) as f64 * 20.0 + 8.0,
    )
}
