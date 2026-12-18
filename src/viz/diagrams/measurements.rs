//! Render compact terminal views of measurement-oriented Kazam components.

use std::fmt::Write as _;

use anyhow::{bail, Result};

use crate::types::{GaugeItem, QuadrantPoint, RadarCurve};
use crate::{
    render::{components, esc},
    viz::clean,
};

use super::{line, standalone_colors, wrap_svg, LIMIT};

pub(super) fn validate_radar(
    axes: &[String],
    curves: &[RadarCurve],
    max: Option<f64>,
) -> Result<()> {
    if axes.len() < 3 || axes.len() > 24 {
        bail!("radar charts need 3 to 24 axes for viz");
    }
    if max.is_some_and(|v| !(0.0..=1e100).contains(&v) || v == 0.0) {
        bail!("radar max must be positive and finite");
    }
    if curves.iter().any(|c| {
        c.values.len() != axes.len() || c.values.iter().any(|v| !(0.0..=1e100).contains(v))
    }) {
        bail!("each radar curve must have one finite nonnegative value per axis");
    }
    Ok(())
}

pub(super) fn validate_quadrant(labels: &[String], points: &[QuadrantPoint]) -> Result<()> {
    if labels.len() != 4 {
        bail!("quadrant charts need four zone labels");
    }
    if points
        .iter()
        .any(|p| !p.x.is_finite() || !p.y.is_finite() || p.x.abs() > 1e100 || p.y.abs() > 1e100)
    {
        bail!("quadrant points must contain finite numeric coordinates");
    }
    Ok(())
}

pub(super) fn validate_gauge(items: &[GaugeItem], max: f64) -> Result<()> {
    if !max.is_finite()
        || max.abs() > 1e100
        || items
            .iter()
            .any(|item| !(0.0..=1e100).contains(&item.value))
    {
        bail!("gauges require a finite maximum and finite nonnegative values");
    }
    Ok(())
}

fn plot(out: &mut String, pixels: &[char], cols: usize, prefix: &str) {
    for row in pixels.chunks(cols) {
        let row: String = row.iter().collect();
        let _ = writeln!(out, "{prefix}{}", row.trim_end_matches(' '));
    }
}

pub(super) fn radar(
    out: &mut String,
    axes: &[String],
    curves: &[RadarCurve],
    max: Option<f64>,
    width: usize,
    ascii: bool,
) {
    if curves.is_empty() {
        let _ = writeln!(out, "No data");
        return;
    }
    let scale = max
        .unwrap_or_else(|| {
            curves
                .iter()
                .flat_map(|c| c.values.iter().copied())
                .fold(0.0_f64, f64::max)
        })
        .max(1.0);
    let cols = width.min(35);
    let rows = 13;
    let cx = (cols - 1) as f64 / 2.0;
    let cy = (rows - 1) as f64 / 2.0;
    let point = |i: usize, fraction: f64| {
        let angle =
            std::f64::consts::TAU * i as f64 / axes.len() as f64 - std::f64::consts::FRAC_PI_2;
        let x = (cx + cx * angle.cos() * fraction).round() as usize;
        let y = (cy + cy * angle.sin() * fraction).round() as usize;
        (x.min(cols - 1), y.min(rows - 1))
    };
    let draw = |a: (usize, usize), b: (usize, usize), canvas: &mut [char], c: char| {
        let n = a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(1);
        for step in 0..=n {
            let x = (a.0 * (n - step) + b.0 * step + n / 2) / n;
            let y = (a.1 * (n - step) + b.1 * step + n / 2) / n;
            canvas[y * cols + x] = c;
        }
    };
    for curve in curves {
        let separator = if ascii { "-" } else { "·" };
        line(
            out,
            &format!("{} {separator} max {scale}", curve.label),
            width,
        );
        let mut pixels = vec![' '; cols * rows];
        let grid = if ascii { '.' } else { '·' };
        let stroke = if ascii { '#' } else { '▓' };
        let dot = if ascii { 'o' } else { '●' };
        for i in 0..axes.len() {
            let next = (i + 1) % axes.len();
            draw(point(i, 1.0), point(next, 1.0), &mut pixels, grid);
            draw(point(i, 0.0), point(i, 1.0), &mut pixels, grid);
        }
        let values: Vec<_> = curve
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| point(i, (v / scale).min(1.0)))
            .collect();
        for (i, &current) in values.iter().enumerate() {
            draw(current, values[(i + 1) % values.len()], &mut pixels, stroke);
        }
        for (x, y) in values {
            pixels[y * cols + x] = dot;
        }
        plot(out, &pixels, cols, "");
        for (axis, v) in axes.iter().zip(&curve.values) {
            line(out, &format!("  {axis}: {v}"), width);
        }
    }
}

pub(super) fn quadrant(
    out: &mut String,
    x_axis: &str,
    y_axis: &str,
    labels: &[String],
    points: &[QuadrantPoint],
    width: usize,
    ascii: bool,
) {
    if points.is_empty() {
        let _ = writeln!(out, "No data");
        return;
    }
    line(out, &format!("Y: {y_axis}"), width);
    let cols = (width - 2).min(47);
    let rows = 11;
    let axis_x = cols / 2;
    let axis_y = rows / 2;
    let mut pixels = vec![' '; cols * rows];
    let (v, h, cross, overlap) = if ascii {
        ('|', '-', '+', '*')
    } else {
        ('│', '─', '┼', '◆')
    };
    for y in 0..rows {
        pixels[y * cols + axis_x] = v;
    }
    for x in 0..cols {
        pixels[axis_y * cols + x] = h;
    }
    pixels[axis_y * cols + axis_x] = cross;
    let keys = b"123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut visited = vec![false; pixels.len()];
    for (i, p) in points.iter().enumerate() {
        let x = (p.x.clamp(0.0, 1.0) * (cols - 1) as f64).round() as usize;
        let y = ((1.0 - p.y.clamp(0.0, 1.0)) * (rows - 1) as f64).round() as usize;
        let index = y * cols + x;
        pixels[index] = if visited[index] {
            overlap
        } else {
            keys.get(i).copied().map_or(overlap, char::from)
        };
        visited[index] = true;
    }
    plot(out, &pixels, cols, "  ");
    line(out, &format!("X: {x_axis}"), width);
    for (corner, text) in ["top right", "top left", "bottom left", "bottom right"]
        .into_iter()
        .zip(labels)
    {
        line(out, &format!("  {corner}: {text}"), width);
    }
    for (i, p) in points.iter().enumerate() {
        let key = keys.get(i).copied().map_or(overlap, char::from);
        line(
            out,
            &format!("{key}  {} ({}, {})", p.label, p.x, p.y),
            width,
        );
    }
}

/// Same default scale and visible fill as the page, with exact values shown.
pub(super) fn gauge(out: &mut String, items: &[GaugeItem], max: f64, width: usize, ascii: bool) {
    let max = if max <= 0.0 { 100.0 } else { max };
    let cells = width.min(44) - 2;
    let (filled, empty) = if ascii { ("#", ".") } else { ("█", "░") };
    for item in items {
        line(
            out,
            &format!("{}  {} / {max}", item.label, item.value),
            width,
        );
        let n = ((item.value / max).min(1.0) * cells as f64).round() as usize;
        let _ = writeln!(out, "[{}{}]", filled.repeat(n), empty.repeat(cells - n));
    }
}

/// Reuse the SVG ring per gauge item; the HTML grid and text labels become
/// a static SVG grid. The input never supplies or embeds arbitrary markup.
pub(super) fn gauge_svg(name: &str, items: &[GaugeItem], columns: u32, max: f64) -> Result<String> {
    let columns = columns.clamp(1, 6).min(items.len().clamp(1, LIMIT) as u32) as usize;
    let rows = items.len().div_ceil(columns);
    let max = if max <= 0.0 { 100.0 } else { max };
    let rendered = components::gauge(items, None, columns as u32, max);
    let mut rings = rendered.html.split("<svg class=\"c-gauge-ring\"");
    rings.next(); // leading HTML before the first ring
    let mut body = String::new();
    for (i, item) in items.iter().enumerate() {
        let ring = rings
            .next()
            .and_then(|s| s.split_once('>'))
            .and_then(|(_, s)| s.split_once("</svg>"))
            .map(|(body, _)| body)
            .ok_or_else(|| anyhow::anyhow!("gauge SVG ring is missing"))?;
        let x = i % columns * 184 + 92;
        let y = i / columns * 116 + 45;
        let label = esc(&clean(&item.label));
        let value = item.value;
        let ring = standalone_colors(ring);
        let _ = write!(
            body,
            r#"<g><title>{label}: {value} / {max}</title><svg x="{}" y="{y}" width="72" height="72" viewBox="0 0 64 64">{ring}</svg><text x="{x}" y="{}" text-anchor="middle">{label}</text></g>"#,
            x - 36,
            y + 92
        );
    }
    Ok(wrap_svg(
        name,
        (columns * 184).max(240) as f64,
        (rows * 116 + 52) as f64,
        &body,
    ))
}
