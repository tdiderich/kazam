mod catalog;
mod diagrams;
mod ordered;

use anyhow::{bail, Context, Result};
use serde_yaml::Value;
use std::{
    collections::HashSet,
    fmt::Write as _,
    fs::File,
    io::{self, ErrorKind, Read, Write},
    path::Path,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{
    chart_stats::{self, Stats},
    render::charts::{self, ChartSpec},
    types::{ChartKind, ChartPoint, ChartSeries, Component},
};

const MAX_INPUT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_POINTS: usize = 240;

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Format {
    Terminal,
    Svg,
}

pub fn run(
    path: &Path,
    format: Format,
    index: Option<usize>,
    component_index: Option<usize>,
    width: usize,
    ascii: bool,
) -> Result<()> {
    let mut yaml = String::new();
    let reader: Box<dyn Read> = if path == Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(path).with_context(|| format!("cannot open {}", path.display()))?)
    };
    reader
        .take(MAX_INPUT_BYTES + 1)
        .read_to_string(&mut yaml)
        .context("could not read visualization YAML as UTF-8")?;
    if yaml.len() as u64 > MAX_INPUT_BYTES {
        bail!("visualization YAML is larger than 2 MiB");
    }

    let input: Value = serde_yaml::from_str(&yaml).context("could not parse visualization YAML")?;
    let selected = select(&input, index, component_index)?;
    let component: Component = serde_yaml::from_value(selected.clone())
        .context("invalid Kazam visualization component")?;
    if selected
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(ordered::supports)
    {
        return write_output(&ordered::render(&component, format, width, ascii)?);
    }
    if !matches!(component, Component::Chart { .. }) {
        return write_output(&diagrams::render(&component, format, width, ascii)?);
    }
    let Component::Chart {
        kind,
        title,
        height,
        x_label,
        y_label,
        orientation,
        data,
        series,
        points,
        observations,
        bin_edges,
        palette,
        ..
    } = component
    else {
        unreachable!("selection only returns chart components")
    };

    let stats = chart_stats::prepare(
        kind,
        chart_stats::Input {
            points: &points,
            observations: &observations,
            bin_edges: &bin_edges,
        },
        data.is_some() || series.is_some(),
    )
    .map_err(anyhow::Error::msg)?;
    validate(kind, height, &data, &series)?;
    // These strings may come from an agent or pipe. Keep markup as literal
    // text, and never let input move the terminal cursor or spoof other lines.
    let title = title.map(|s| clean(&s));
    let x_label = x_label.map(|s| clean(&s));
    let y_label = y_label.map(|s| clean(&s));
    let data = data.map(|points| points.into_iter().map(clean_point).collect());
    let series = series.map(|sets| {
        sets.into_iter()
            .map(|s| ChartSeries {
                label: clean(&s.label),
                color: s.color,
                points: s.points.into_iter().map(clean_point).collect(),
            })
            .collect()
    });
    // Cleaning two labels must not make distinct buckets silently collapse.
    validate(kind, height, &data, &series)?;

    let spec = ChartSpec {
        kind,
        title: &title,
        height,
        x_label: &x_label,
        y_label: &y_label,
        orientation,
        data: &data,
        series: &series,
        statistics: stats.as_ref(),
    };
    let rendered = match format {
        Format::Terminal => terminal(spec, width, ascii),
        Format::Svg => charts::with_palette(palette, || charts::standalone_svg(spec)),
    };
    write_output(&rendered)
}

pub fn list(json: bool) -> Result<()> {
    write_output(&catalog::list(json)?)
}

pub fn example(kind: &str) -> Result<()> {
    write_output(catalog::example(kind)?)
}

fn write_output(rendered: &str) -> Result<()> {
    match io::stdout().lock().write_all(rendered.as_bytes()) {
        Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
        other => other.context("could not write visualization output"),
    }
}

fn select(
    input: &Value,
    chart_index: Option<usize>,
    component_index: Option<usize>,
) -> Result<&Value> {
    if let Some(typ) = input.get("type").and_then(Value::as_str) {
        if !supported(typ, chart_index.is_some()) {
            bail!(
                "unsupported component type {} for this viz selection",
                clean(typ)
            );
        }
        if chart_index.or(component_index).is_some_and(|n| n != 1) {
            bail!("a standalone visual component has only component 1");
        }
        return Ok(input);
    }
    let mut found = Vec::new();
    collect(input, &mut found, chart_index.is_some());
    match (found.len(), chart_index.or(component_index)) {
        (0, _) if chart_index.is_some() => {
            bail!("no type: chart components found in this Kazam page")
        }
        (0, _) => bail!("no supported chart or diagram components found in this Kazam page"),
        (1, None) => Ok(found[0]),
        (n, None)
            if found
                .iter()
                .all(|v| v.get("type").and_then(Value::as_str) == Some("chart")) =>
        {
            bail!("found {n} charts; use --chart 1 through --chart {n}")
        }
        (n, None) => {
            bail!("found {n} visual components; use --component 1 through --component {n}")
        }
        (n, Some(i)) if !(1..=n).contains(&i) && chart_index.is_some() => {
            bail!("chart {i} is out of range (1–{n})")
        }
        (n, Some(i)) if !(1..=n).contains(&i) => bail!("component {i} is out of range (1–{n})"),
        (_, Some(i)) => Ok(found[i - 1]),
    }
}

fn supported(typ: &str, charts_only: bool) -> bool {
    typ == "chart" || (!charts_only && (diagrams::supports(typ) || ordered::supports(typ)))
}

/// Visit recognized Kazam containers, not arbitrary mappings.
fn collect<'a>(node: &'a Value, found: &mut Vec<&'a Value>, charts_only: bool) {
    if node
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|typ| supported(typ, charts_only))
    {
        found.push(node);
        return;
    }
    if let Some(children) = node.as_sequence() {
        for child in children {
            collect(child, found, charts_only);
        }
        return;
    }
    for key in [
        "components",
        "slides",
        "tabs",
        "columns",
        "children",
        "items",
        "component",
    ] {
        if let Some(children) = node.get(key) {
            collect(children, found, charts_only);
        }
    }
}

fn validate(
    kind: ChartKind,
    height: Option<u32>,
    data: &Option<Vec<ChartPoint>>,
    series: &Option<Vec<ChartSeries>>,
) -> Result<()> {
    if data.is_some() && series.is_some() {
        bail!("use either data or series, not both");
    }
    if matches!(kind, ChartKind::Pie) && series.as_ref().is_some_and(|s| s.len() > 1) {
        bail!("a pie chart supports one series; use data for its slices");
    }
    if height.is_some_and(|h| !(80..=1600).contains(&h)) {
        bail!("chart height must be between 80 and 1600 pixels");
    }
    let normalized = charts::coerce_series(data, series);
    if normalized.len() > MAX_POINTS
        || normalized.iter().map(|s| s.points.len()).sum::<usize>() > MAX_POINTS
    {
        bail!("viz supports up to {MAX_POINTS} series and {MAX_POINTS} total points per chart");
    }
    for set in normalized {
        let mut labels = HashSet::new();
        for point in set.points {
            if !point.value.is_finite() || point.value.abs() > 1e100 {
                bail!("chart values must be finite numbers with magnitude at most 1e100");
            }
            if matches!(kind, ChartKind::Pie) && point.value < 0.0 {
                bail!("pie chart slices cannot have negative values");
            }
            if !labels.insert(&point.label) {
                bail!(
                    "duplicate chart point label within a series: {}",
                    clean(&point.label)
                );
            }
        }
    }
    Ok(())
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fffe}' | '\u{ffff}')
            {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn clean_point(p: ChartPoint) -> ChartPoint {
    ChartPoint {
        label: clean(&p.label),
        ..p
    }
}

fn short(s: &str, width: usize) -> String {
    if s.width() <= width {
        return s.into();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cells = c.width().unwrap_or(0);
        if used + cells + 3 > width {
            break;
        }
        used += cells;
        out.push(c);
    }
    out.push_str("...");
    out
}

#[derive(Clone, Copy)]
struct Glyphs {
    ascii: bool,
    axis: char,
    baseline: char,
    corner: char,
    tick: char,
    bar: char,
    negative: char,
    slices: [char; 8],
}

impl Glyphs {
    fn new(ascii: bool) -> Self {
        if ascii {
            Self {
                ascii,
                axis: '|',
                baseline: '-',
                corner: '+',
                tick: '+',
                bar: '#',
                negative: '=',
                slices: ['#', '+', 'o', '*', '=', ':', '.', 'x'],
            }
        } else {
            Self {
                ascii,
                axis: '│',
                baseline: '─',
                corner: '└',
                tick: '┬',
                bar: '█',
                negative: '▓',
                slices: ['█', '▓', '▒', '░', '■', '▪', '▤', '▥'],
            }
        }
    }
}

fn terminal(spec: ChartSpec<'_>, width: usize, ascii: bool) -> String {
    let series = charts::coerce_series(spec.data, spec.series);
    let mut out = String::new();
    if let Some(title) = spec.title.as_deref().filter(|t| !t.is_empty()) {
        let _ = writeln!(out, "{}", short(title, width));
    }
    if spec.statistics.is_none() && !matches!(spec.kind, ChartKind::Pie) {
        if let Some(units) = spec.y_label.as_deref().or(spec.x_label.as_deref()) {
            let _ = writeln!(out, "{}", short(units, width));
        }
    }
    if spec.statistics.is_none() && series.iter().all(|s| s.points.is_empty()) {
        out.push_str("No data\n");
        return out;
    }

    let glyphs = Glyphs::new(ascii);
    match spec.kind {
        ChartKind::Bar => draw_bars(&mut out, &series, width, glyphs),
        ChartKind::Timeseries => draw_series(&mut out, &series, width, glyphs),
        ChartKind::Pie => {
            if let Some(first) = series.first() {
                draw_pie(&mut out, first.points, width, glyphs);
            }
        }
        ChartKind::Scatter | ChartKind::Histogram => {
            if let Some(stats) = spec.statistics {
                draw_statistics(
                    &mut out,
                    stats,
                    width,
                    glyphs,
                    spec.x_label.as_deref(),
                    spec.y_label.as_deref(),
                );
            }
        }
    }
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn draw_bars(out: &mut String, series: &[charts::NormSeries<'_>], width: usize, g: Glyphs) {
    let points = series.iter().flat_map(|s| s.points);
    let lo = points.clone().map(|p| p.value).fold(0.0, f64::min);
    let hi = points.clone().map(|p| p.value).fold(0.0, f64::max);
    let label_width = points
        .clone()
        .map(|p| p.label.width())
        .max()
        .unwrap_or_default()
        .min((width / 3).max(4));
    let value_width = points
        .map(|p| display_value(p.value).len())
        .max()
        .unwrap_or(1);
    let canvas = width.saturating_sub(label_width + value_width + 4);
    let ratio = if hi > lo { -lo / (hi - lo) } else { 0.0 };
    let left = (ratio * canvas as f64).round() as usize;
    let right = canvas.saturating_sub(left);
    let _ = writeln!(out, "{}0", " ".repeat(label_width + left + 1));
    for s in series {
        if series.len() > 1 {
            let _ = writeln!(out, "[{}]", short(s.label, width - 2));
        }
        for p in s.points {
            let label = short(&p.label, label_width);
            let value = display_value(p.value);
            let (negative, positive) = if p.value < 0.0 {
                (
                    blocks(p.value / lo, left, g.negative, g.ascii),
                    String::new(),
                )
            } else if p.value > 0.0 {
                (String::new(), blocks(p.value / hi, right, g.bar, g.ascii))
            } else {
                (String::new(), String::new())
            };
            let _ = writeln!(
                out,
                "{label}{} {:>left$}{}{:right$} {value:>value_width$}",
                " ".repeat(label_width - label.width()),
                negative,
                g.axis,
                positive,
            );
        }
    }
}

fn blocks(fraction: f64, width: usize, fill: char, ascii: bool) -> String {
    let size = fraction.clamp(0.0, 1.0) * width as f64;
    if fill != '█' || ascii {
        return fill.to_string().repeat(size.round() as usize);
    }
    let whole = size.floor() as usize;
    let fraction = ((size - whole as f64) * 8.0).floor() as usize;
    let mut out = "█".repeat(whole);
    if fraction > 0 && whole < width {
        out.push([' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'][fraction]);
    }
    out
}

fn draw_series(out: &mut String, series: &[charts::NormSeries<'_>], width: usize, g: Glyphs) {
    let buckets = charts::timeseries_buckets(series);
    let points = series.iter().flat_map(|s| s.points);
    let lo = points
        .clone()
        .map(|p| p.value)
        .fold(f64::INFINITY, f64::min);
    let hi = points.map(|p| p.value).fold(f64::NEG_INFINITY, f64::max);
    let mid = lo + (hi - lo) / 2.0;
    let labels = if lo == hi {
        [String::new(), display_value(lo), String::new()]
    } else {
        [display_value(hi), display_value(mid), display_value(lo)]
    };
    let margin = labels.iter().map(String::len).max().unwrap_or(1);
    let cols = width.saturating_sub(margin + 2).max(4);
    const ROWS: usize = 7;
    let (sx, sy) = if g.ascii { (1, 1) } else { (2, 4) };
    let pxw = cols * sx;
    let pxh = ROWS * sy;
    for s in series {
        if !s.label.is_empty() {
            let _ = writeln!(out, "[{}]", short(s.label, width - 2));
        }
        let mut canvas = vec![0u8; pxw * pxh];
        let mut previous = None;
        for (i, bucket) in buckets.iter().enumerate() {
            let Some(p) = s.points.iter().find(|p| &p.label == bucket) else {
                previous = None;
                continue;
            };
            let x = if buckets.len() == 1 {
                pxw / 2
            } else {
                i * (pxw - 1) / (buckets.len() - 1)
            };
            let y = if lo == hi {
                pxh / 2
            } else {
                (((hi - p.value) / (hi - lo)) * (pxh - 1) as f64).round() as usize
            };
            if let Some((x0, y0)) = previous {
                // At most terminal-size work per segment, independent of data magnitudes.
                let steps = x.abs_diff(x0).max(y.abs_diff(y0)).max(1);
                for step in 0..=steps {
                    let xp = (x0 * (steps - step) + x * step) / steps;
                    let yp = (y0 * (steps - step) + y * step) / steps;
                    canvas[yp * pxw + xp] = 1;
                }
            }
            canvas[y * pxw + x] = 2;
            previous = Some((x, y));
        }

        for row in 0..ROWS {
            let label = match row {
                0 => &labels[0],
                3 => &labels[1],
                6 => &labels[2],
                _ => "",
            };
            let _ = write!(out, "{label:>margin$} {}", g.axis);
            for col in 0..cols {
                if g.ascii {
                    out.push(match canvas[row * pxw + col] {
                        2 => '*',
                        1 => '.',
                        _ => ' ',
                    });
                } else {
                    let mut cell = 0;
                    for (dx, bits) in [[0, 1, 2, 6], [3, 4, 5, 7]].iter().enumerate() {
                        for (dy, bit) in bits.iter().enumerate() {
                            if canvas[(row * sy + dy) * pxw + col * sx + dx] != 0 {
                                cell |= 1 << bit;
                            }
                        }
                    }
                    out.push(if cell == 0 {
                        ' '
                    } else {
                        char::from_u32(0x2800 + cell).unwrap_or(' ')
                    });
                }
            }
            out.push('\n');
        }
        // All marks are one display column. Build the axis by character,
        // not by indexing a UTF-8 byte string.
        let ticks = if buckets.len() == 1 {
            vec![cols / 2]
        } else if buckets.len().is_multiple_of(2) {
            vec![0, cols - 1]
        } else {
            vec![0, cols / 2, cols - 1]
        };
        let axis: String = (0..cols)
            .map(|c| {
                if ticks.contains(&c) {
                    g.tick
                } else {
                    g.baseline
                }
            })
            .collect();
        let _ = writeln!(out, "{} {}{axis}", " ".repeat(margin), g.corner);
        let x_label = |i: usize, w| short(buckets[i].as_str(), w);
        let labels = if buckets.len() == 1 {
            let a = x_label(0, cols);
            format!("{}{}", " ".repeat((cols - a.width()) / 2), a)
        } else {
            let a = x_label(0, cols / 3);
            let b = x_label(buckets.len() - 1, cols / 3);
            if buckets.len().is_multiple_of(2) {
                format!("{a}{}{b}", " ".repeat(cols - a.width() - b.width()))
            } else {
                let m = x_label(buckets.len() / 2, cols / 3);
                let center = (cols - m.width()) / 2;
                format!(
                    "{a}{}{m}{}{b}",
                    " ".repeat(center - a.width()),
                    " ".repeat(cols - center - m.width() - b.width())
                )
            }
        };
        let _ = writeln!(out, "{}{labels}", " ".repeat(margin + 2));
        if let (Some(first), Some(last)) = (s.points.first(), s.points.last()) {
            let arrow = if g.ascii { "->" } else { "→" };
            let _ = writeln!(
                out,
                "{} {arrow} {}",
                display_value(first.value),
                display_value(last.value)
            );
        }
    }
}

fn draw_pie(out: &mut String, points: &[ChartPoint], width: usize, g: Glyphs) {
    let total: f64 = points.iter().map(|p| p.value).sum();
    if total == 0.0 {
        out.push_str("No positive slices\n");
        return;
    }
    let mut slices: Vec<_> = points
        .iter()
        .take(7)
        .map(|p| (p.label.clone(), p.value))
        .collect();
    if points.len() > 8 {
        slices.push((
            format!("Other ({} slices)", points.len() - 7),
            points[7..].iter().map(|p| p.value).sum(),
        ));
    } else if let Some(p) = points.get(7) {
        slices.push((p.label.clone(), p.value));
    }
    let mut fraction = 0.0;
    let fractions: Vec<_> = slices
        .iter()
        .map(|(_, value)| {
            fraction += value / total;
            fraction
        })
        .collect();
    let plot_radius = 4.6_f64;
    let cols = 19;
    for row in -4..=4 {
        out.push_str(&" ".repeat((width.min(30) - cols) / 2));
        for col in -9..=9 {
            // A monospace cell is roughly twice as high as it is wide.
            let (x, y) = (f64::from(col) / 2.0, f64::from(row));
            if x.hypot(y) > plot_radius {
                out.push(' ');
            } else {
                let turns = (x.atan2(-y) / std::f64::consts::TAU).rem_euclid(1.0);
                let index = fractions
                    .iter()
                    .position(|end| turns < *end)
                    .unwrap_or(fractions.len() - 1);
                out.push(g.slices[index]);
            }
        }
        out.push('\n');
    }
    for (i, (label, value)) in slices.iter().enumerate() {
        let details = format!("{} ({:.1}%)", display_value(*value), value / total * 100.0);
        let _ = writeln!(
            out,
            "{} {}  {details}",
            g.slices[i],
            short(label, width.saturating_sub(details.len() + 4))
        );
    }
}

fn display_value(v: f64) -> String {
    let text = v.to_string();
    if text.len() > 11 {
        format!("{v:.4e}")
    } else {
        text
    }
}

fn draw_statistics(
    out: &mut String,
    stats: &Stats<'_>,
    width: usize,
    g: Glyphs,
    x_label: Option<&str>,
    y_label: Option<&str>,
) {
    let (x, y) = stats.domains();
    if let Some(title) = stats.y_axis(y_label) {
        let _ = writeln!(out, "{}", short(title, width));
    }
    let y_ticks = [
        chart_stats::display(y.hi),
        chart_stats::display(y.at(0.5)),
        chart_stats::display(y.lo),
    ];
    let margin = y_ticks.iter().map(String::len).max().unwrap_or(1);
    let cols = width.saturating_sub(margin + 2);
    const ROWS: usize = 7;
    let mut plot = vec![vec![' '; cols]; ROWS];
    match stats {
        Stats::Scatter(points) => {
            let point = if g.ascii { '*' } else { '●' };
            for p in *points {
                let col = (x.unit(p.x) * (cols - 1) as f64).round() as usize;
                let row = ((1.0 - y.unit(p.y)) * (ROWS - 1) as f64).round() as usize;
                plot[row][col] = if plot[row][col] == ' ' { point } else { '+' };
            }
        }
        Stats::Histogram { bins, .. } => {
            for col in 0..cols {
                // Draw numeric bin widths, not category-width bars. Each cell
                // samples its center, unlike the exact SVG interval bounds.
                let xc = x.at((col as f64 + 0.5) / cols as f64);
                let j = bins.partition_point(|b| b.right <= xc).min(bins.len() - 1);
                let b = &bins[j];
                let cells = (y.unit(b.height) * ROWS as f64).round() as usize;
                let fill = if j % 2 == 0 { g.bar } else { g.negative };
                for row in plot.iter_mut().rev().take(cells) {
                    row[col] = fill;
                }
            }
        }
    }
    // Scatter positions may coincide at terminal resolution; labels and
    // coordinates are still available in the SVG/page data and tooltips.
    for (i, row) in plot.into_iter().enumerate() {
        let label = match i {
            0 => &y_ticks[0],
            3 => &y_ticks[1],
            6 => &y_ticks[2],
            _ => "",
        };
        let _ = writeln!(
            out,
            "{label:>margin$} {}{}",
            g.axis,
            row.into_iter().collect::<String>()
        );
    }
    let _ = writeln!(
        out,
        "{} {}{}",
        " ".repeat(margin),
        g.corner,
        g.baseline.to_string().repeat(cols)
    );
    let lo = chart_stats::display(x.lo);
    let hi = chart_stats::display(x.hi);
    let gap = cols.saturating_sub(lo.len() + hi.len());
    let _ = writeln!(out, "{}{lo}{}{hi}", " ".repeat(margin + 2), " ".repeat(gap));
    if let Some(x) = x_label {
        let _ = writeln!(out, "{}", short(x, width));
    }
    match stats {
        Stats::Scatter(points) => {
            let _ = writeln!(out, "{} points", points.len());
        }
        Stats::Histogram { bins, .. } => {
            for b in bins {
                let count = b.count.to_string();
                let _ = writeln!(
                    out,
                    "{}: {count}",
                    short(&b.interval(), width - count.len() - 2)
                );
            }
        }
    }
}
