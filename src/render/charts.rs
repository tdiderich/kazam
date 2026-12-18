//! Build-time SVG chart renderer. Three kinds - pie, bar, timeseries - with an
//! optional second dimension via `series:`. No JS, no runtime deps.
//!
//! Chart colors follow the theme by default: series cycle through
//! `--chart-1..6` (accent, good, watch, alert, then two neutral steps),
//! defined on `.c-chart` in theme.rs so they resolve against whatever theme
//! wraps the chart. `palette: signal` opts back into the fixed bright
//! `SemColor::hex` set.

use super::{esc, Rendered};
use crate::chart_stats::Stats;
use crate::types::{ChartKind, ChartOrientation, ChartPalette, ChartPoint, ChartSeries, SemColor};
use std::cell::Cell;

/// Desktop drawing width. Charts that fit a phone also draw a second,
/// narrow variant (`NARROW_W`) that CSS swaps in under 640px, so labels
/// render near their real size instead of scaling down with the SVG.
const WIDE_W: f64 = 720.0;
const NARROW_W: f64 = 360.0;

/// Bundle of chart render inputs. Mirrors the `Component::Chart` fields -
/// passed as one arg so the entry point isn't a 7-positional-parameter blob.
pub struct ChartSpec<'a> {
    pub kind: ChartKind,
    pub title: &'a Option<String>,
    pub height: Option<u32>,
    pub x_label: &'a Option<String>,
    pub y_label: &'a Option<String>,
    pub orientation: ChartOrientation,
    pub data: &'a Option<Vec<ChartPoint>>,
    pub series: &'a Option<Vec<ChartSeries>>,
    pub statistics: Option<&'a Stats<'a>>,
}

pub fn render(spec: ChartSpec<'_>) -> Rendered {
    let series_vec = coerce_series(spec.data, spec.series);
    let h = spec.height.unwrap_or_else(|| default_height(spec.kind));
    let aria = spec
        .title
        .clone()
        .unwrap_or_else(|| default_aria(spec.kind));

    let svg = dual(|| match spec.kind {
        ChartKind::Pie => render_pie(&series_vec, h),
        ChartKind::Bar => render_bar(&series_vec, h, spec.orientation, spec.x_label, spec.y_label),
        ChartKind::Timeseries => render_timeseries(&series_vec, h, spec.x_label, spec.y_label),
        ChartKind::Scatter | ChartKind::Histogram => statistics_svg(&spec, h),
    });

    let title_html = spec
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|t| {
            format!(
                r#"<figcaption class="c-chart-title">{}</figcaption>"#,
                esc(t)
            )
        })
        .unwrap_or_default();

    let legend = render_legend(spec.kind, &series_vec);
    let table = match spec.statistics {
        Some(stats) => statistics_table(stats, &aria),
        None => data_table(&series_vec, &aria),
    };

    // role="img" lives on the SVG, not the figure: an img role on the figure
    // would strip the legend and the screen-reader data table from the
    // accessibility tree.
    let html = format!(
        r#"<figure class="c-chart c-chart-{k}">{title}<div class="c-chart-plot" role="img" aria-label="{aria}">{svg}</div>{legend}{table}</figure>"#,
        k = kind_class(spec.kind),
        aria = esc(&aria),
        title = title_html,
        svg = svg,
        legend = legend,
        table = table,
    );

    Rendered::new(html)
}

/// Reuse the site's chart geometry with standalone labels, styles and colors.
/// The SVG has no HTML wrapper, script, external resource, or theme dependency.
pub(crate) fn standalone_svg(spec: ChartSpec<'_>) -> String {
    use std::fmt::Write as _;

    let series = coerce_series(spec.data, spec.series);
    let has_data = series.iter().any(|s| !s.points.is_empty());
    let has_negative = series.iter().flat_map(|s| s.points).any(|p| p.value < 0.0);
    let all_zero = series.iter().flat_map(|s| s.points).all(|p| p.value == 0.0);
    let height = spec.height.unwrap_or_else(|| default_height(spec.kind));
    let height = if spec.statistics.is_some() {
        height.max(96)
    } else {
        height
    };
    let plot = match spec.kind {
        ChartKind::Pie if has_data && all_zero => {
            empty_svg(height).replace("No data", "No positive slices")
        }
        ChartKind::Pie => {
            let height = height.min(700);
            // A single positive slice fills the circle, even if zero-size
            // slices are also present. Keep its original palette index.
            let nonzero = series.first().map(|s| {
                s.points
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.value > 0.0)
                    .collect::<Vec<_>>()
            });
            match (series.first(), nonzero.as_deref()) {
                (Some(first), Some([(i, point)])) => {
                    let cy = f64::from(height) / 2.0;
                    let cx = cy + 20.0;
                    let radius = cy - 16.0;
                    let fill = series_color(point.color.or(first.color), *i);
                    format!(
                        r#"<svg viewBox="0 0 {WIDE_W} {height}"><circle cx="{cx}" cy="{cy}" r="{radius}" fill="{fill}"><title>{}: {}</title></circle></svg>"#,
                        esc(&point.label),
                        point.value
                    )
                }
                _ => render_pie(&series, height),
            }
        }
        ChartKind::Bar if has_data && (has_negative || all_zero) => {
            standalone_signed_plot(&spec, &series, height)
        }
        ChartKind::Bar => render_bar(
            &series,
            height,
            spec.orientation,
            spec.x_label,
            spec.y_label,
        ),
        ChartKind::Timeseries => render_timeseries(&series, height, spec.x_label, spec.y_label),
        ChartKind::Scatter | ChartKind::Histogram => statistics_svg(&spec, height.max(96)),
    };

    let title = spec.title.as_deref().filter(|t| !t.is_empty());
    let name = title
        .map(str::to_string)
        .unwrap_or_else(|| default_aria(spec.kind));
    let plot_y = if title.is_some() { 43 } else { 10 };
    let axes_y = plot_y + height + 14;
    let mut axes = Vec::new();
    if spec.statistics.is_none() && !matches!(spec.kind, ChartKind::Pie) {
        if let Some(x) = spec.x_label.as_deref() {
            axes.push(format!("X: {x}"));
        }
        if let Some(y) = spec.y_label.as_deref() {
            axes.push(format!("Y: {y}"));
        }
    }
    let legend_y = axes_y + if axes.is_empty() { 0 } else { 22 };
    let legend: Vec<(String, &str)> = match spec.kind {
        ChartKind::Pie => series
            .first()
            .into_iter()
            .flat_map(|s| {
                s.points.iter().enumerate().map(|(i, p)| {
                    (
                        format!("{}: {}", p.label, p.value),
                        series_color(p.color.or(s.color), i),
                    )
                })
            })
            .collect(),
        _ if series.len() > 1 => series
            .iter()
            .enumerate()
            .map(|(i, s)| (s.label.to_string(), series_color(s.color, i)))
            .collect(),
        _ => Vec::new(),
    };

    let image_height =
        legend_y + u32::try_from(legend.len().div_ceil(3)).unwrap_or_default() * 20 + 8;
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDE_W} {image_height}" width="{WIDE_W}" height="{image_height}" role="img" aria-labelledby="chart-title chart-data"><title id="chart-title">{}</title><desc id="chart-data">"#,
        esc(&name)
    );
    if let Some(stats) = spec.statistics {
        let headers = stats.headers();
        for row in stats.rows() {
            let _ = write!(
                out,
                "{}: {}, {}: {}, {}: {}; ",
                headers[0],
                esc(&row[0]),
                headers[1],
                esc(&row[1]),
                headers[2],
                esc(&row[2])
            );
        }
    } else if !has_data {
        out.push_str("No data.");
    }
    for s in &series {
        for p in s.points {
            if !s.label.is_empty() {
                let _ = write!(out, "{} / ", esc(s.label));
            }
            let _ = write!(out, "{}: {}; ", esc(&p.label), p.value);
        }
    }
    out.push_str(
        r##"</desc><style>
text{font-family:system-ui,sans-serif;fill:#1f2937}
.c-chart-grid{stroke:#d7dde6;stroke-width:1}
.c-chart-axis,.c-chart-empty{fill:#526072;font-size:13px}
.c-chart-axis-y,.c-chart-axis-y-right{text-anchor:end}
.c-chart-axis-x{text-anchor:middle}
.c-chart-bar{rx:2px}
.c-chart-slice{stroke:#fff;stroke-width:2}
</style><rect width="100%" height="100%" fill="#fff"/>"##,
    );
    if let Some(title) = title {
        let _ = write!(
            out,
            r#"<text x="24" y="28" font-size="21" font-weight="700">{}</text>"#,
            esc(&fit_px(title, 660.0))
        );
    }
    let plot = plot.replacen(
        "<svg ",
        &format!(r#"<svg x="0" y="{plot_y}" width="{WIDE_W}" height="{height}" "#),
        1,
    );
    out.push_str(&plot);
    if !axes.is_empty() {
        let _ = write!(
            out,
            r#"<text x="24" y="{axes_y}" font-size="13">{}</text>"#,
            esc(&fit_px(&axes.join("   ·   "), 660.0))
        );
    }
    for (i, (label, fill)) in legend.iter().enumerate() {
        let x = 24 + (i % 3) * 232;
        let y = legend_y + u32::try_from(i / 3 + 1).unwrap_or_default() * 20 - 5;
        let _ = write!(
            out,
            r#"<rect x="{x}" y="{}" width="10" height="10" rx="2" fill="{fill}"/><text x="{}" y="{y}" font-size="12">{}</text>"#,
            y - 10,
            x + 16,
            esc(&fit_px(label, 195.0))
        );
    }
    out.push_str("</svg>\n");
    // Spell out the default palette, including when exporting to consumers
    // that do not implement CSS custom properties in presentation attributes.
    for (var, hex) in THEME_CYCLE.iter().zip([
        "#00767c", "#307d43", "#b16300", "#c03a4b", "#5773a5", "#798397",
    ]) {
        out = out.replace(&format!(r#""{var}""#), &format!(r#""{hex}""#));
    }
    out
}

/// Draw a zero baseline for signed data. The site renderer's longstanding
/// nonnegative scale is unchanged; standalone outputs must not drop a
/// negative value or plot it outside the image.
fn standalone_signed_plot(spec: &ChartSpec<'_>, series: &[NormSeries], height: u32) -> String {
    use std::fmt::Write as _;

    let buckets = collect_buckets(series);
    let horizontal =
        matches!(spec.kind, ChartKind::Bar) && spec.orientation == ChartOrientation::Horizontal;
    let (left, right, top, bottom) = (100.0, WIDE_W - 24.0, 18.0, f64::from(height) - 38.0);
    let mut lo = 0.0_f64;
    let mut hi = 0.0_f64;
    for b in &buckets {
        let points = series
            .iter()
            .filter_map(|s| s.points.iter().find(|p| &p.label == b));
        if matches!(spec.kind, ChartKind::Bar) {
            let (negative, positive) = points.fold((0.0, 0.0), |(n, p), item| {
                (n + item.value.min(0.0), p + item.value.max(0.0))
            });
            lo = lo.min(negative);
            hi = hi.max(positive);
        } else {
            for item in points {
                lo = lo.min(item.value);
                hi = hi.max(item.value);
            }
        }
    }
    if lo == hi {
        hi = 1.0;
    }
    let unit = |v: f64| (v - lo) / (hi - lo);
    let x_val = |v| left + unit(v) * (right - left);
    let y_val = |v| bottom - unit(v) * (bottom - top);
    let slot = if horizontal {
        bottom - top
    } else {
        right - left
    } / buckets.len() as f64;
    let center = |i: usize| if horizontal { top } else { left } + (i as f64 + 0.5) * slot;
    let mut out = format!(r#"<svg viewBox="0 0 {WIDE_W} {height}" class="c-chart-svg">"#);

    if horizontal {
        let x = x_val(0.0);
        let _ = write!(
            out,
            r#"<line x1="{x:.2}" y1="{top}" x2="{x:.2}" y2="{bottom}" class="c-chart-grid"/><text x="{x:.2}" y="{}" class="c-chart-axis c-chart-axis-x">0</text>"#,
            bottom + 16.0
        );
        for v in [lo, hi].into_iter().filter(|v| *v != 0.0) {
            let _ = write!(
                out,
                r#"<text x="{:.2}" y="{}" class="c-chart-axis c-chart-axis-x">{}</text>"#,
                x_val(v),
                bottom + 16.0,
                fmt_num(v)
            );
        }
    } else {
        let y = y_val(0.0);
        let _ = write!(
            out,
            r#"<line x1="{left}" y1="{y:.2}" x2="{right}" y2="{y:.2}" class="c-chart-grid"/><text x="{}" y="{y:.2}" class="c-chart-axis c-chart-axis-y">0</text>"#,
            left - 8.0
        );
        for v in [lo, hi].into_iter().filter(|v| *v != 0.0) {
            let _ = write!(
                out,
                r#"<text x="{}" y="{:.2}" class="c-chart-axis c-chart-axis-y">{}</text>"#,
                left - 8.0,
                y_val(v),
                fmt_num(v)
            );
        }
    }
    let label_every = buckets.len().div_ceil(if horizontal { 12 } else { 8 });
    for (i, bucket) in buckets.iter().enumerate() {
        if i % label_every == 0 || i + 1 == buckets.len() {
            let label = esc(&fit_px(bucket, if horizontal { 89.0 } else { 67.0 }));
            if horizontal {
                let _ = write!(
                    out,
                    r#"<text x="{}" y="{:.2}" class="c-chart-axis c-chart-axis-y">{label}</text>"#,
                    left - 8.0,
                    center(i) + 4.0
                );
            } else {
                let _ = write!(
                    out,
                    r#"<text x="{:.2}" y="{}" class="c-chart-axis c-chart-axis-x">{label}</text>"#,
                    center(i),
                    bottom + 20.0
                );
            }
        }
        if matches!(spec.kind, ChartKind::Bar) {
            let (mut negative, mut positive) = (0.0, 0.0);
            let thickness = (slot * 0.64).min(36.0);
            for (j, s) in series.iter().enumerate() {
                if let Some(p) = s
                    .points
                    .iter()
                    .find(|p| &p.label == bucket)
                    .filter(|p| p.value != 0.0)
                {
                    let stack = if p.value < 0.0 {
                        &mut negative
                    } else {
                        &mut positive
                    };
                    let from = *stack;
                    *stack += p.value;
                    let (x, y, w, h) = if horizontal {
                        (
                            x_val(from.min(*stack)),
                            center(i) - thickness / 2.0,
                            (x_val(*stack) - x_val(from)).abs(),
                            thickness,
                        )
                    } else {
                        (
                            center(i) - thickness / 2.0,
                            y_val(from.max(*stack)),
                            thickness,
                            (y_val(*stack) - y_val(from)).abs(),
                        )
                    };
                    let color = series_color(s.color, j);
                    let _ = write!(
                        out,
                        r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" class="c-chart-bar" fill="{color}"><title>{}: {}</title></rect>"#,
                        esc(bucket),
                        p.value
                    );
                }
            }
        }
    }
    if matches!(spec.kind, ChartKind::Timeseries) {
        for (j, s) in series.iter().enumerate() {
            let color = series_color(s.color, j);
            let mut previous = None;
            for (i, bucket) in buckets.iter().enumerate() {
                let Some(p) = s.points.iter().find(|p| &p.label == bucket) else {
                    previous = None;
                    continue;
                };
                let (x, y) = (center(i), y_val(p.value));
                if let Some((px, py)) = previous {
                    let _ = write!(
                        out,
                        r#"<line x1="{px:.2}" y1="{py:.2}" x2="{x:.2}" y2="{y:.2}" stroke="{color}" stroke-width="2"/>"#
                    );
                }
                let _ = write!(
                    out,
                    r#"<circle cx="{x:.2}" cy="{y:.2}" r="3" fill="{color}"><title>{}: {}</title></circle>"#,
                    esc(bucket),
                    p.value
                );
                previous = Some((x, y));
            }
        }
    }
    out.push_str("</svg>");
    out
}

fn statistics_svg(spec: &ChartSpec<'_>, height: u32) -> String {
    match spec.statistics {
        Some(stats) => stats.svg(
            vb_w(),
            height,
            series_color(None, 0),
            spec.x_label.as_deref(),
            spec.y_label.as_deref(),
        ),
        None => empty_svg(height),
    }
}

fn statistics_table(stats: &Stats<'_>, title: &str) -> String {
    use std::fmt::Write as _;
    let mut out = format!(
        r#"<table class="sr-only"><caption>{}</caption><thead><tr>"#,
        esc(title)
    );
    for h in stats.headers() {
        let _ = write!(out, r#"<th scope="col">{h}</th>"#);
    }
    out.push_str("</tr></thead><tbody>");
    for [a, b, c] in stats.rows() {
        let _ = write!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&a),
            esc(&b),
            esc(&c)
        );
    }
    out.push_str("</tbody></table>");
    out
}

/// Visually-hidden data table so screen-reader users get the numbers behind
/// the SVG. Single-series charts get label/value rows; multi-series charts
/// get an extra leading series column.
fn data_table(series: &[NormSeries], caption: &str) -> String {
    if series.is_empty() || series.iter().all(|s| s.points.is_empty()) {
        return String::new();
    }
    let multi = series.len() > 1;
    let mut t = format!(
        r#"<table class="sr-only"><caption>{}</caption><thead><tr>"#,
        esc(caption)
    );
    if multi {
        t.push_str(r#"<th scope="col">Series</th>"#);
    }
    t.push_str(r#"<th scope="col">Label</th><th scope="col">Value</th></tr></thead><tbody>"#);
    for s in series {
        for p in s.points {
            t.push_str("<tr>");
            if multi {
                t.push_str(&format!("<td>{}</td>", esc(s.label)));
            }
            t.push_str(&format!(
                "<td>{}</td><td>{}</td></tr>",
                esc(&p.label),
                p.value
            ));
        }
    }
    t.push_str("</tbody></table>");
    t
}

fn kind_class(k: ChartKind) -> &'static str {
    match k {
        ChartKind::Pie => "pie",
        ChartKind::Bar => "bar",
        ChartKind::Timeseries => "timeseries",
        ChartKind::Scatter => "scatter",
        ChartKind::Histogram => "histogram",
    }
}

fn default_height(k: ChartKind) -> u32 {
    match k {
        ChartKind::Pie => 280,
        ChartKind::Bar => 300,
        ChartKind::Timeseries | ChartKind::Scatter | ChartKind::Histogram => 280,
    }
}

fn default_aria(k: ChartKind) -> String {
    match k {
        ChartKind::Pie => "Pie chart".into(),
        ChartKind::Bar => "Bar chart".into(),
        ChartKind::Timeseries => "Time series chart".into(),
        ChartKind::Scatter => "Scatter plot".into(),
        ChartKind::Histogram => "Histogram".into(),
    }
}

/// Normalize `data:` / `series:` into a single `Vec<Series>` so the renderers
/// only ever deal with one shape. A lone `data:` becomes a nameless series of
/// index 0; a `series:` list passes through as-is.
pub(crate) struct NormSeries<'a> {
    pub(crate) label: &'a str,
    color: Option<SemColor>,
    pub(crate) points: &'a [ChartPoint],
}

pub(crate) fn coerce_series<'a>(
    data: &'a Option<Vec<ChartPoint>>,
    series: &'a Option<Vec<ChartSeries>>,
) -> Vec<NormSeries<'a>> {
    if let Some(s) = series {
        return s
            .iter()
            .map(|s| NormSeries {
                label: &s.label,
                color: s.color,
                points: &s.points,
            })
            .collect();
    }
    if let Some(d) = data {
        return vec![NormSeries {
            label: "",
            color: None,
            points: d,
        }];
    }
    Vec::new()
}

thread_local! {
    static SIGNAL: Cell<bool> = const { Cell::new(false) };
    static NARROW: Cell<bool> = const { Cell::new(false) };
}

/// Current drawing width: `WIDE_W`, or `NARROW_W` inside `dual`.
fn vb_w() -> f64 {
    if narrow() {
        NARROW_W
    } else {
        WIDE_W
    }
}

fn narrow() -> bool {
    NARROW.with(|c| c.get())
}

/// Draw `f` twice, wide and narrow, for CSS to pick by viewport. The
/// narrow pass may add HTML after its SVG (an axis or node key).
fn dual(f: impl Fn() -> String) -> String {
    let wide = f();
    let prev = NARROW.with(|c| c.replace(true));
    let thin = f();
    NARROW.with(|c| c.set(prev));
    format!(r#"<div class="c-chart-wide">{wide}</div><div class="c-chart-narrow">{thin}</div>"#)
}

/// Numbered key for axis or node names that the narrow drawing replaces
/// with numbers.
fn axis_key(names: &[String]) -> String {
    let mut k = String::from(r#"<ol class="c-chart-key">"#);
    for n in names {
        k.push_str(&format!("<li>{}</li>", esc(n)));
    }
    k.push_str("</ol>");
    k
}

/// End-truncate `label` to roughly `px` of 13px text.
fn fit_px(label: &str, px: f64) -> String {
    let max = (px / 7.3).floor().max(1.0) as usize;
    if label.chars().count() <= max {
        label.to_string()
    } else {
        let mut t: String = label.chars().take(max.saturating_sub(1).max(1)).collect();
        t.push('\u{2026}');
        t
    }
}

/// Render `f` with `palette` active. Chart renderers read it through
/// `series_color`, so the palette doesn't thread through every helper.
pub fn with_palette<R>(palette: ChartPalette, f: impl FnOnce() -> R) -> R {
    let prev = SIGNAL.with(|c| c.replace(palette == ChartPalette::Signal));
    let out = f();
    SIGNAL.with(|c| c.set(prev));
    out
}

fn signal() -> bool {
    SIGNAL.with(|c| c.get())
}

/// Color for series (or slice/node) `idx`: the author's semantic color when
/// set, else the next step of the palette.
pub(crate) fn series_color(series_color: Option<SemColor>, idx: usize) -> &'static str {
    match (series_color, signal()) {
        (Some(c), true) => c.hex(),
        (Some(c), false) => theme_sem(c),
        (None, true) => cycle_color(idx).hex(),
        (None, false) => THEME_CYCLE[idx % THEME_CYCLE.len()],
    }
}

/// Named colors inside a chart. `--chart-2` is "good" unless good collides
/// with the accent (the dark theme), where it becomes a lighter step, so a
/// teal series and a green series stay distinguishable.
fn theme_sem(c: SemColor) -> &'static str {
    match c {
        SemColor::Default | SemColor::Teal => "var(--chart-1)",
        SemColor::Green => "var(--chart-2)",
        SemColor::Yellow => "var(--chart-3)",
        SemColor::Red => "var(--chart-4)",
    }
}

const THEME_CYCLE: [&str; 6] = [
    "var(--chart-1)",
    "var(--chart-2)",
    "var(--chart-3)",
    "var(--chart-4)",
    "var(--chart-5)",
    "var(--chart-6)",
];

/// Signal palette cycle (opt-in). Skips the `Default` alias (same hex as
/// `Teal`) so four consecutive series land on four distinct tones.
fn cycle_color(idx: usize) -> SemColor {
    match idx % 4 {
        0 => SemColor::Teal,
        1 => SemColor::Green,
        2 => SemColor::Yellow,
        _ => SemColor::Red,
    }
}

// ── Pie ──────────────────────────────────────────────

fn render_pie(series: &[NormSeries], height: u32) -> String {
    // Pie is always single-series. If the user accidentally passed `series:`
    // with multiple entries, flatten the first one - matches the "pie = one
    // ring of slices" mental model rather than silently dropping data.
    let Some(first) = series.first() else {
        return empty_svg(height);
    };
    let slices = first.points;
    let total: f64 = slices.iter().map(|p| p.value.max(0.0)).sum();
    if total <= 0.0 || slices.is_empty() {
        return empty_svg(height);
    }

    let h = height as f64;
    let cx = if narrow() {
        vb_w() / 2.0
    } else {
        h / 2.0 + 20.0
    };
    let cy = h / 2.0;
    let r = (h / 2.0) - 16.0;

    let mut out = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w(),
        h = h,
    );

    // Single 100% slice can't be drawn with an arc (start==end). Draw a
    // circle instead so the fill shows up.
    if slices.len() == 1 {
        let p = &slices[0];
        let fill = series_color(p.color.or(first.color), 0);
        out.push_str(&format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill}"><title>{t}</title></circle>"#,
            cx = cx,
            cy = cy,
            r = r,
            fill = fill,
            t = esc(&format!("{}: {}", p.label, fmt_num(p.value))),
        ));
        out.push_str("</svg>");
        return out;
    }

    let mut angle_acc = 0.0_f64;
    for (i, p) in slices.iter().enumerate() {
        let v = p.value.max(0.0);
        if v <= 0.0 {
            continue;
        }
        let frac = v / total;
        let angle = frac * std::f64::consts::TAU;
        let a0 = angle_acc;
        let a1 = angle_acc + angle;
        let (x0, y0) = polar(cx, cy, r, a0);
        let (x1, y1) = polar(cx, cy, r, a1);
        let large = if angle > std::f64::consts::PI { 1 } else { 0 };
        let fill = series_color(p.color.or(first.color), i);
        let title = format!("{}: {} ({:.1}%)", p.label, fmt_num(v), frac * 100.0);
        out.push_str(&format!(
            r#"<path d="M {cx} {cy} L {x0:.2} {y0:.2} A {r} {r} 0 {large} 1 {x1:.2} {y1:.2} Z" fill="{fill}" class="c-chart-slice"><title>{title}</title></path>"#,
            cx = cx,
            cy = cy,
            r = r,
            x0 = x0,
            y0 = y0,
            x1 = x1,
            y1 = y1,
            large = large,
            fill = fill,
            title = esc(&title),
        ));
        angle_acc = a1;
    }

    out.push_str("</svg>");
    out
}

/// Convert (angle from 12 o'clock, clockwise) to (x, y) on the circle.
fn polar(cx: f64, cy: f64, r: f64, theta: f64) -> (f64, f64) {
    (cx + r * theta.sin(), cy - r * theta.cos())
}

// ── Bar ──────────────────────────────────────────────

fn render_bar(
    series: &[NormSeries],
    height: u32,
    orientation: ChartOrientation,
    x_label: &Option<String>,
    y_label: &Option<String>,
) -> String {
    if series.is_empty() || series.iter().all(|s| s.points.is_empty()) {
        return empty_svg(height);
    }
    match orientation {
        ChartOrientation::Vertical => render_bar_vertical(series, height, x_label, y_label),
        ChartOrientation::Horizontal => render_bar_horizontal(series, height, x_label, y_label),
    }
}

fn render_bar_vertical(
    series: &[NormSeries],
    height: u32,
    _x_label: &Option<String>,
    _y_label: &Option<String>,
) -> String {
    let h = height as f64;
    let left = 56.0;
    let right = 20.0;
    let top = 16.0;
    let bottom = 40.0;
    let plot_w = vb_w() - left - right;
    let plot_h = h - top - bottom;

    let buckets = collect_buckets(series);
    if buckets.is_empty() {
        return empty_svg(height);
    }

    // Max value across stacked sums per bucket.
    let max_val = buckets
        .iter()
        .map(|b| stacked_total(series, b))
        .fold(0.0_f64, f64::max);
    if max_val <= 0.0 {
        return empty_svg(height);
    }
    let (_nmin, nmax, step) = nice_scale(0.0, max_val, 5);
    let axis_max = nmax.max(step);

    let mut out = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w(),
        h = h,
    );

    // Gridlines + y tick labels
    let mut v = 0.0_f64;
    while v <= axis_max + 1e-9 {
        let y = top + plot_h - (v / axis_max) * plot_h;
        out.push_str(&format!(
            r#"<line x1="{x1}" y1="{y:.2}" x2="{x2}" y2="{y:.2}" class="c-chart-grid"/>"#,
            x1 = left,
            x2 = left + plot_w,
            y = y,
        ));
        out.push_str(&format!(
            r#"<text x="{x:.2}" y="{y:.2}" class="c-chart-axis c-chart-axis-y">{t}</text>"#,
            x = left - 8.0,
            y = y + 3.5,
            t = esc(&fmt_num(v)),
        ));
        v += step;
    }

    // Bars per bucket
    let n = buckets.len() as f64;
    let bucket_w = plot_w / n;
    let bar_w = (bucket_w * 0.62).min(60.0);

    for (i, bucket) in buckets.iter().enumerate() {
        let cx = left + bucket_w * (i as f64 + 0.5);
        let x = cx - bar_w / 2.0;
        // Stack from bottom → up.
        let mut stacked = 0.0_f64;
        for (s_idx, s) in series.iter().enumerate() {
            let v = s
                .points
                .iter()
                .find(|p| p.label == *bucket)
                .map(|p| p.value.max(0.0))
                .unwrap_or(0.0);
            if v <= 0.0 {
                continue;
            }
            let seg_h = (v / axis_max) * plot_h;
            let y = top + plot_h - ((stacked + v) / axis_max) * plot_h;
            let fill = series_color(s.color, s_idx);
            let title = if s.label.is_empty() {
                format!("{}: {}", bucket, fmt_num(v))
            } else {
                format!("{} - {}: {}", s.label, bucket, fmt_num(v))
            };
            out.push_str(&format!(
                r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{seg_h:.2}" fill="{fill}" class="c-chart-bar"><title>{title}</title></rect>"#,
                x = x,
                y = y,
                w = bar_w,
                seg_h = seg_h,
                fill = fill,
                title = esc(&title),
            ));
            stacked += v;
        }
        // X tick label
        out.push_str(&format!(
            r#"<text x="{x:.2}" y="{y:.2}" class="c-chart-axis c-chart-axis-x">{t}</text>"#,
            x = cx,
            y = top + plot_h + 20.0,
            t = esc(&fit_px(bucket, bucket_w - 4.0)),
        ));
    }

    out.push_str("</svg>");
    out
}

fn render_bar_horizontal(
    series: &[NormSeries],
    height: u32,
    _x_label: &Option<String>,
    _y_label: &Option<String>,
) -> String {
    let h = height as f64;
    let left = 120.0;
    let right = 24.0;
    let top = 16.0;
    let bottom = 32.0;
    let plot_w = vb_w() - left - right;
    let plot_h = h - top - bottom;

    let buckets = collect_buckets(series);
    if buckets.is_empty() {
        return empty_svg(height);
    }

    let max_val = buckets
        .iter()
        .map(|b| stacked_total(series, b))
        .fold(0.0_f64, f64::max);
    if max_val <= 0.0 {
        return empty_svg(height);
    }
    let (_nmin, nmax, step) = nice_scale(0.0, max_val, 5);
    let axis_max = nmax.max(step);

    let mut out = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w(),
        h = h,
    );

    // Gridlines + x-axis labels (values on the bottom)
    let mut v = 0.0_f64;
    while v <= axis_max + 1e-9 {
        let x = left + (v / axis_max) * plot_w;
        out.push_str(&format!(
            r#"<line x1="{x:.2}" y1="{y1:.2}" x2="{x:.2}" y2="{y2:.2}" class="c-chart-grid"/>"#,
            x = x,
            y1 = top,
            y2 = top + plot_h,
        ));
        out.push_str(&format!(
            r#"<text x="{x:.2}" y="{y:.2}" class="c-chart-axis c-chart-axis-x">{t}</text>"#,
            x = x,
            y = top + plot_h + 18.0,
            t = esc(&fmt_num(v)),
        ));
        v += step;
    }

    let n = buckets.len() as f64;
    let bucket_h = plot_h / n;
    let bar_h = (bucket_h * 0.62).min(38.0);

    for (i, bucket) in buckets.iter().enumerate() {
        let cy = top + bucket_h * (i as f64 + 0.5);
        let y = cy - bar_h / 2.0;
        let mut stacked = 0.0_f64;
        for (s_idx, s) in series.iter().enumerate() {
            let val = s
                .points
                .iter()
                .find(|p| p.label == *bucket)
                .map(|p| p.value.max(0.0))
                .unwrap_or(0.0);
            if val <= 0.0 {
                continue;
            }
            let seg_w = (val / axis_max) * plot_w;
            let x = left + (stacked / axis_max) * plot_w;
            let fill = series_color(s.color, s_idx);
            let title = if s.label.is_empty() {
                format!("{}: {}", bucket, fmt_num(val))
            } else {
                format!("{} - {}: {}", s.label, bucket, fmt_num(val))
            };
            out.push_str(&format!(
                r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{seg_h:.2}" fill="{fill}" class="c-chart-bar"><title>{title}</title></rect>"#,
                x = x,
                y = y,
                w = seg_w,
                seg_h = bar_h,
                fill = fill,
                title = esc(&title),
            ));
            stacked += val;
        }
        out.push_str(&format!(
            r#"<text x="{x:.2}" y="{y:.2}" class="c-chart-axis c-chart-axis-y-right">{t}</text>"#,
            x = left - 10.0,
            y = cy + 3.5,
            t = esc(&fit_px(bucket, left - 14.0)),
        ));
    }

    out.push_str("</svg>");
    out
}

// ── Timeseries ───────────────────────────────────────

fn render_timeseries(
    series: &[NormSeries],
    height: u32,
    _x_label: &Option<String>,
    _y_label: &Option<String>,
) -> String {
    if series.is_empty() || series.iter().all(|s| s.points.is_empty()) {
        return empty_svg(height);
    }
    let h = height.max(80) as f64;
    let left = 56.0;
    let right = 20.0;
    let top = 16.0;
    let bottom = 40.0;
    let plot_w = vb_w() - left - right;
    let plot_h = h - top - bottom;

    let buckets = timeseries_buckets(series);
    if buckets.is_empty() {
        return empty_svg(height);
    }

    // All observed values, including zero and negatives, belong to the same scale.
    let mut values = series
        .iter()
        .flat_map(|s| s.points)
        .map(|p| p.value)
        .filter(|v| v.is_finite());
    let first = values.next().unwrap_or(0.0);
    let (lo, hi) = values.fold((first.min(0.0), first.max(0.0)), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    });
    let hi = if hi == lo { 1.0 } else { hi };
    let (axis_min, axis_max, step) = nice_scale(lo, hi, 5);
    let axis_span = axis_max - axis_min;
    if !axis_span.is_finite() || axis_span <= 0.0 || !step.is_finite() || step <= 0.0 {
        return empty_svg(height);
    }
    let y_for = |v: f64| top + plot_h - ((v - axis_min) / axis_span) * plot_h;

    let mut out = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w(),
        h = h,
    );

    // Gridlines + y tick labels
    let ticks = ((axis_span / step).round() as usize).min(16);
    for tick in 0..=ticks {
        let v = axis_min + tick as f64 * step;
        let y = y_for(v);
        out.push_str(&format!(
            r#"<line x1="{x1}" y1="{y:.2}" x2="{x2}" y2="{y:.2}" class="c-chart-grid"/>"#,
            x1 = left,
            x2 = left + plot_w,
            y = y,
        ));
        out.push_str(&format!(
            r#"<text x="{x:.2}" y="{y:.2}" class="c-chart-axis c-chart-axis-y">{t}</text>"#,
            x = left - 8.0,
            y = y + 3.5,
            t = esc(&fmt_num(v)),
        ));
    }

    // X-axis labels (one per bucket). If there are many buckets, thin them
    // out so labels don't collide.
    let n = buckets.len();
    let max_ticks = if narrow() { 4.0 } else { 10.0 };
    let stride = (n as f64 / max_ticks).ceil() as usize;
    let stride = stride.max(1);
    let x_of = |i: usize| -> f64 {
        if n == 1 {
            left + plot_w / 2.0
        } else {
            left + plot_w * (i as f64) / ((n - 1) as f64)
        }
    };
    for (i, bucket) in buckets.iter().enumerate() {
        if i % stride != 0 && i != n - 1 {
            continue;
        }
        out.push_str(&format!(
            r#"<text x="{x:.2}" y="{y:.2}" class="c-chart-axis c-chart-axis-x">{t}</text>"#,
            x = x_of(i),
            y = top + plot_h + 20.0,
            t = esc(bucket),
        ));
    }

    // Missing is not zero: break the current polyline at every absent bucket.
    for (s_idx, s) in series.iter().enumerate() {
        let stroke = series_color(s.color, s_idx);
        let mut path = String::new();
        let mut dots = String::new();
        let mut previous = false;
        for (i, bucket) in buckets.iter().enumerate() {
            let Some(p) = s
                .points
                .iter()
                .find(|p| p.label == *bucket && p.value.is_finite())
            else {
                previous = false;
                continue;
            };
            let x = x_of(i);
            let y = y_for(p.value);
            use std::fmt::Write as _;
            let _ = write!(path, "{}{x:.2},{y:.2} ", if previous { 'L' } else { 'M' });
            previous = true;
            let title = if s.label.is_empty() {
                format!("{}: {}", bucket, p.value)
            } else {
                format!("{} - {}: {}", s.label, bucket, p.value)
            };
            let _ = write!(
                dots,
                r#"<circle cx="{x:.2}" cy="{y:.2}" r="3" fill="{stroke}" class="c-chart-dot"><title>{}</title></circle>"#,
                esc(&title)
            );
        }
        if !path.is_empty() {
            use std::fmt::Write as _;
            let _ = write!(
                out,
                r#"<path d="{}" fill="none" stroke="{stroke}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" class="c-chart-line"/>"#,
                path.trim_end()
            );
        }
        out.push_str(&dots);
    }

    out.push_str("</svg>");
    out
}

// ── Shared helpers ───────────────────────────────────

/// Union of bucket labels across all series, preserving first-seen order so
/// months stay in January→December even when one series has holes.
pub(crate) fn collect_buckets(series: &[NormSeries]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in series {
        for p in s.points {
            if !out.iter().any(|b| b == &p.label) {
                out.push(p.label.clone());
            }
        }
    }
    out
}

/// Align shared time buckets; a longer series can place a missing point
/// between anchors of a shorter series. First appearance breaks ties, and
/// conflicting authored orders fall back deterministically to first appearance.
pub(crate) fn timeseries_buckets(series: &[NormSeries]) -> Vec<String> {
    use std::{
        cmp::Reverse,
        collections::{BinaryHeap, HashMap, HashSet},
    };
    let names = collect_buckets(series);
    let positions: HashMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let mut outgoing = vec![HashSet::new(); names.len()];
    let mut incoming = vec![0; names.len()];
    for s in series {
        for w in s.points.windows(2) {
            let (a, b) = (
                positions[w[0].label.as_str()],
                positions[w[1].label.as_str()],
            );
            if a != b && outgoing[a].insert(b) {
                incoming[b] += 1;
            }
        }
    }
    let mut ready: BinaryHeap<_> = incoming
        .iter()
        .enumerate()
        .filter(|&(_, &count)| count == 0)
        .map(|(i, _)| Reverse(i))
        .collect();
    let mut ordered = Vec::new();
    while let Some(Reverse(i)) = ready.pop() {
        ordered.push(names[i].clone());
        for &j in &outgoing[i] {
            incoming[j] -= 1;
            if incoming[j] == 0 {
                ready.push(Reverse(j));
            }
        }
    }
    if ordered.len() == names.len() {
        ordered
    } else {
        names
    }
}

fn stacked_total(series: &[NormSeries], bucket: &str) -> f64 {
    series
        .iter()
        .flat_map(|s| s.points.iter())
        .filter(|p| p.label == bucket)
        .map(|p| p.value.max(0.0))
        .sum()
}

fn render_legend(kind: ChartKind, series: &[NormSeries]) -> String {
    // Pie legend = slice labels. Bar/timeseries legend = series labels, but
    // only when there's more than one (single-series charts don't need one).
    let items: Vec<(String, String)> = match kind {
        ChartKind::Pie => {
            let Some(first) = series.first() else {
                return String::new();
            };
            first
                .points
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let color = series_color(p.color.or(first.color), i).to_string();
                    (p.label.clone(), color)
                })
                .collect()
        }
        _ => {
            if series.len() < 2 {
                return String::new();
            }
            series
                .iter()
                .enumerate()
                .map(|(i, s)| (s.label.to_string(), series_color(s.color, i).to_string()))
                .collect()
        }
    };
    if items.is_empty() {
        return String::new();
    }
    let mut out = String::from(r#"<ul class="c-chart-legend">"#);
    for (label, color) in items {
        out.push_str(&format!(
            r#"<li class="c-chart-legend-item"><span class="c-chart-swatch" style="background:{c}"></span><span>{l}</span></li>"#,
            c = color,
            l = esc(&label),
        ));
    }
    out.push_str("</ul>");
    out
}

fn empty_svg(height: u32) -> String {
    format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg"><text x="50%" y="50%" class="c-chart-empty" text-anchor="middle">No data</text></svg>"#,
        vb_w = vb_w(),
        h = height,
    )
}

// ── Numeric helpers ──────────────────────────────────

fn fmt_num(v: f64) -> String {
    if v.is_nan() || v.is_infinite() {
        return "-".into();
    }
    if v.fract().abs() < 1e-9 {
        return format!("{}", v as i64);
    }
    let s = format!("{:.2}", v);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_string()
}

/// Round `raw` to a "nice" number - one of {1,2,5} * 10^n. `round=true` picks
/// the nearest nice step for tick spacing; `round=false` picks the next nice
/// number ≥ raw for the axis extent.
fn nice_number(raw: f64, round: bool) -> f64 {
    if raw <= 0.0 {
        return 1.0;
    }
    let exp = raw.log10().floor();
    let f = raw / 10_f64.powf(exp);
    let nf = if round {
        if f < 1.5 {
            1.0
        } else if f < 3.0 {
            2.0
        } else if f < 7.0 {
            5.0
        } else {
            10.0
        }
    } else if f <= 1.0 {
        1.0
    } else if f <= 2.0 {
        2.0
    } else if f <= 5.0 {
        5.0
    } else {
        10.0
    };
    nf * 10_f64.powf(exp)
}

fn nice_scale(min: f64, max: f64, target_ticks: usize) -> (f64, f64, f64) {
    let range = nice_number((max - min).max(1e-9), false);
    let ticks = target_ticks.max(2);
    let step = nice_number(range / (ticks as f64 - 1.0), true);
    let nice_min = (min / step).floor() * step;
    let nice_max = (max / step).ceil() * step;
    (nice_min, nice_max, step)
}

// ── Shared chart wrapper ───────────────────────────

fn wrap_chart(kind: &str, title: &Option<String>, svg: &str) -> Rendered {
    let title_html = title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|t| {
            format!(
                r#"<figcaption class="c-chart-title">{}</figcaption>"#,
                esc(t)
            )
        })
        .unwrap_or_default();
    let aria = title
        .as_deref()
        .map(esc)
        .unwrap_or_else(|| format!("{} chart", kind));
    Rendered::new(format!(
        r#"<figure class="c-chart c-chart-{kind}" role="img" aria-label="{aria}">{title}<div class="c-chart-plot">{svg}</div></figure>"#,
        kind = kind,
        aria = aria,
        title = title_html,
        svg = svg,
    ))
}

// ── Sankey ──────────────────────────────────────────

pub fn render_sankey(
    title: &Option<String>,
    height: Option<u32>,
    flows: &[crate::types::SankeyFlow],
    colors: &std::collections::HashMap<String, crate::types::SemColor>,
) -> Rendered {
    let h = height.unwrap_or(400) as f64;

    if flows.is_empty() {
        return wrap_chart("sankey", title, &empty_svg(h as u32));
    }

    let mut node_names: Vec<String> = Vec::new();
    for f in flows {
        if !node_names.contains(&f.source) {
            node_names.push(f.source.clone());
        }
        if !node_names.contains(&f.target) {
            node_names.push(f.target.clone());
        }
    }

    let mut in_edges: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
    for f in flows {
        in_edges.entry(&f.target).or_default().push(&f.source);
    }

    let mut col: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for name in &node_names {
        if !in_edges.contains_key(name.as_str()) {
            col.insert(name, 0);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for f in flows {
            if let Some(&sc) = col.get(f.source.as_str()) {
                let tc = col.entry(&f.target).or_insert(0);
                if *tc <= sc {
                    *tc = sc + 1;
                    changed = true;
                }
            }
        }
    }
    for name in &node_names {
        col.entry(name).or_insert(0);
    }

    let max_col = col.values().copied().max().unwrap_or(0);
    let num_cols = max_col + 1;

    let mut node_in: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    let mut node_out: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for f in flows {
        *node_out.entry(&f.source).or_default() += f.value;
        *node_in.entry(&f.target).or_default() += f.value;
    }
    let mut node_total: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for name in &node_names {
        let i = node_in.get(name.as_str()).copied().unwrap_or(0.0);
        let o = node_out.get(name.as_str()).copied().unwrap_or(0.0);
        node_total.insert(name, i.max(o));
    }

    let total_max: f64 = {
        let mut by_col: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
        for name in &node_names {
            let c = col[name.as_str()];
            *by_col.entry(c).or_default() += node_total[name.as_str()];
        }
        by_col.values().copied().fold(0.0_f64, f64::max)
    };

    if total_max <= 0.0 {
        return wrap_chart("sankey", title, &empty_svg(h as u32));
    }

    let pad_x = 140.0;
    let pad_y = 20.0;
    let node_w = 18.0;
    let node_gap = 8.0;
    let plot_w = vb_w() - pad_x * 2.0;
    let plot_h = h - pad_y * 2.0;

    let col_spacing = if num_cols > 1 {
        plot_w / (num_cols as f64 - 1.0)
    } else {
        0.0
    };

    struct NodePos {
        x: f64,
        y: f64,
        h: f64,
    }
    let mut positions: std::collections::HashMap<&str, NodePos> = std::collections::HashMap::new();

    for c in 0..num_cols {
        let col_nodes: Vec<&str> = node_names
            .iter()
            .filter(|n| col[n.as_str()] == c)
            .map(|n| n.as_str())
            .collect();
        let col_total: f64 = col_nodes.iter().map(|n| node_total[n]).sum();
        let gaps = if col_nodes.len() > 1 {
            (col_nodes.len() - 1) as f64 * node_gap
        } else {
            0.0
        };
        let avail_h = plot_h - gaps;
        let scale = if col_total > 0.0 {
            avail_h / col_total
        } else {
            1.0
        };

        let x = pad_x + col_spacing * c as f64 - node_w / 2.0;
        let mut y = pad_y;
        for name in col_nodes {
            let nh = (node_total[name] * scale).max(2.0);
            positions.insert(name, NodePos { x, y, h: nh });
            y += nh + node_gap;
        }
    }

    let mut svg = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w(),
        h = h,
    );

    let mut source_offset: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    let mut target_offset: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();

    for f in flows {
        let sp = &positions[f.source.as_str()];
        let tp = &positions[f.target.as_str()];
        let s_total = node_total[f.source.as_str()];
        let t_total = node_total[f.target.as_str()];

        let s_off = source_offset.entry(&f.source).or_insert(0.0);
        let link_h_source = if s_total > 0.0 {
            (f.value / s_total) * sp.h
        } else {
            0.0
        };
        let sy = sp.y + *s_off;
        *s_off += link_h_source;

        let t_off = target_offset.entry(&f.target).or_insert(0.0);
        let link_h_target = if t_total > 0.0 {
            (f.value / t_total) * tp.h
        } else {
            0.0
        };
        let ty = tp.y + *t_off;
        *t_off += link_h_target;

        let sx = sp.x + node_w;
        let tx = tp.x;
        let cpx = (sx + tx) / 2.0;

        let color = series_color(
            colors
                .get(&f.source)
                .or_else(|| colors.get(&f.target))
                .copied(),
            node_names.iter().position(|n| n == &f.source).unwrap_or(0),
        );

        let title_text = format!("{} \u{2192} {}: {}", f.source, f.target, fmt_num(f.value));

        svg.push_str(&format!(
            r#"<path d="M {sx:.1} {sy0:.1} C {cpx:.1} {sy0:.1}, {cpx:.1} {ty0:.1}, {tx:.1} {ty0:.1} L {tx:.1} {ty1:.1} C {cpx:.1} {ty1:.1}, {cpx:.1} {sy1:.1}, {sx:.1} {sy1:.1} Z" fill="{fill}" fill-opacity="0.35" class="c-sankey-link"><title>{t}</title></path>"#,
            sx = sx,
            sy0 = sy,
            sy1 = sy + link_h_source,
            tx = tx,
            ty0 = ty,
            ty1 = ty + link_h_target,
            cpx = cpx,
            fill = color,
            t = esc(&title_text),
        ));
    }

    for name in &node_names {
        let pos = &positions[name.as_str()];
        let color = series_color(
            colors.get(name.as_str()).copied(),
            node_names.iter().position(|n| n == name).unwrap_or(0),
        );

        svg.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w}" height="{h:.1}" fill="{fill}" rx="2" class="c-sankey-node"><title>{name}: {total}</title></rect>"#,
            x = pos.x,
            y = pos.y,
            w = node_w,
            h = pos.h,
            fill = color,
            name = esc(name),
            total = fmt_num(node_total[name.as_str()]),
        ));
    }

    // Labels sit outside the node bars on a ground-colored chip, so they
    // stay legible where they cross a link. First column labels go left,
    // every other column right. Within a column, labels are pushed apart
    // so short neighbouring nodes don't stack their text.
    let mut labels: Vec<(usize, f64, &str)> = node_names
        .iter()
        .map(|n| {
            let p = &positions[n.as_str()];
            (col[n.as_str()], p.y + p.h / 2.0, n.as_str())
        })
        .collect();
    labels.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    const LABEL_GAP: f64 = 22.0;
    let mut prev: Option<(usize, f64)> = None;
    for (c, ly, _) in labels.iter_mut() {
        if let Some((pc, py)) = prev {
            if pc == *c && *ly < py + LABEL_GAP {
                *ly = py + LABEL_GAP;
            }
        }
        prev = Some((*c, *ly));
    }
    for (c, ly, name) in labels {
        let pos = &positions[name];
        let total_str = fmt_num(node_total[name]);
        let (lx, anchor) = if c == 0 && max_col > 0 {
            (pos.x - 8.0, "end")
        } else {
            (pos.x + node_w + 8.0, "start")
        };
        // ~0.56em per glyph at 13px plus the 6px gap before the value.
        let text_w = (name.chars().count() + total_str.chars().count()) as f64 * 7.6 + 6.0;
        let chip_w = text_w + 10.0;
        let chip_x = if anchor == "end" {
            lx - text_w - 5.0
        } else {
            lx - 5.0
        };
        svg.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="20" rx="4" class="c-sankey-chip"/><text x="{lx:.1}" y="{ly:.1}" text-anchor="{anchor}" dominant-baseline="middle"><tspan class="c-sankey-label">{name}</tspan><tspan class="c-sankey-value" dx="6">{val}</tspan></text>"#,
            x = chip_x,
            y = ly - 10.0,
            w = chip_w,
            lx = lx,
            ly = ly,
            anchor = anchor,
            name = esc(name),
            val = total_str,
        ));
    }

    svg.push_str("</svg>");
    let thin = sankey_narrow(h, &node_names, &col, max_col, &node_total, flows, colors);
    wrap_chart(
        "sankey",
        title,
        &format!(
            r#"<div class="c-chart-wide">{svg}</div><div class="c-chart-narrow">{thin}</div>"#
        ),
    )
}

/// Phone layout for a sankey: stages run top to bottom, nodes are
/// horizontal bars sized within their row, and names with totals go in a
/// key under the plot (grouped by stage, swatch matching the bar) instead
/// of on the drawing, where a 360px row has no room for them.
fn sankey_narrow(
    h: f64,
    node_names: &[String],
    col: &std::collections::HashMap<&str, usize>,
    max_col: usize,
    node_total: &std::collections::HashMap<&str, f64>,
    flows: &[crate::types::SankeyFlow],
    colors: &std::collections::HashMap<String, SemColor>,
) -> String {
    let w = NARROW_W;
    let pad = 8.0;
    let bar_h = 14.0;
    let gap = 6.0;
    let rows = max_col + 1;
    let row_step = (h * 0.75).max(200.0) / rows.max(2) as f64 + 30.0;
    let vb_h = pad * 2.0 + bar_h + row_step * (rows as f64 - 1.0);
    let color_of = |n: &str| {
        series_color(
            colors.get(n).copied(),
            node_names.iter().position(|x| x == n).unwrap_or(0),
        )
    };

    // x/width per node, in row order.
    let mut pos: std::collections::HashMap<&str, (f64, f64, f64)> =
        std::collections::HashMap::new();
    let mut groups: Vec<Vec<&str>> = vec![Vec::new(); rows];
    for n in node_names {
        groups[col[n.as_str()]].push(n.as_str());
    }
    for (r, g) in groups.iter().enumerate() {
        let total: f64 = g.iter().map(|n| node_total[n]).sum();
        let avail = w - pad * 2.0 - gap * (g.len().saturating_sub(1)) as f64;
        let y = pad + row_step * r as f64;
        let mut x = pad;
        for n in g {
            let nw = if total > 0.0 {
                (node_total[n] / total * avail).max(2.0)
            } else {
                2.0
            };
            pos.insert(n, (x, y, nw));
            x += nw + gap;
        }
    }

    let mut svg = format!(
        r#"<svg viewBox="0 0 {w} {vb_h:.1}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#
    );
    let mut out_off: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    let mut in_off: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for f in flows {
        let (sx, sy, sw) = pos[f.source.as_str()];
        let (tx, ty, tw) = pos[f.target.as_str()];
        let s_tot = node_total[f.source.as_str()];
        let t_tot = node_total[f.target.as_str()];
        let lw_s = if s_tot > 0.0 {
            f.value / s_tot * sw
        } else {
            0.0
        };
        let lw_t = if t_tot > 0.0 {
            f.value / t_tot * tw
        } else {
            0.0
        };
        let so = out_off.entry(&f.source).or_insert(0.0);
        let x0 = sx + *so;
        *so += lw_s;
        let to = in_off.entry(&f.target).or_insert(0.0);
        let x1 = tx + *to;
        *to += lw_t;
        let y0 = sy + bar_h;
        let y1 = ty;
        let cy = (y0 + y1) / 2.0;
        let fill = series_color(
            colors
                .get(&f.source)
                .or_else(|| colors.get(&f.target))
                .copied(),
            node_names.iter().position(|n| n == &f.source).unwrap_or(0),
        );
        svg.push_str(&format!(
            r#"<path d="M {x0:.1} {y0:.1} C {x0:.1} {cy:.1}, {x1:.1} {cy:.1}, {x1:.1} {y1:.1} L {x1e:.1} {y1:.1} C {x1e:.1} {cy:.1}, {x0e:.1} {cy:.1}, {x0e:.1} {y0:.1} Z" fill="{fill}" fill-opacity="0.35" class="c-sankey-link"><title>{t}</title></path>"#,
            x1e = x1 + lw_t,
            x0e = x0 + lw_s,
            t = esc(&format!("{} \u{2192} {}: {}", f.source, f.target, fmt_num(f.value))),
        ));
    }
    for n in node_names {
        let (x, y, nw) = pos[n.as_str()];
        svg.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{nw:.1}" height="{bar_h}" fill="{fill}" rx="2" class="c-sankey-node"><title>{t}</title></rect>"#,
            fill = color_of(n),
            t = esc(&format!("{}: {}", n, fmt_num(node_total[n.as_str()]))),
        ));
    }
    svg.push_str("</svg>");

    let mut key = String::from(r#"<ol class="c-sankey-key">"#);
    for g in &groups {
        key.push_str("<li><ul>");
        for n in g {
            key.push_str(&format!(
                r#"<li><span class="c-chart-swatch" style="background:{c}"></span><span class="c-sankey-key-name">{n}</span> <span class="c-sankey-key-val">{v}</span></li>"#,
                c = color_of(n),
                n = esc(n),
                v = fmt_num(node_total[n]),
            ));
        }
        key.push_str("</ul></li>");
    }
    key.push_str("</ol>");
    svg + &key
}

// ── Radar ───────────────────────────────────────────

pub fn render_radar(
    title: &Option<String>,
    height: Option<u32>,
    axes: &[String],
    curves: &[crate::types::RadarCurve],
    max: Option<f64>,
) -> Rendered {
    let h = height.unwrap_or(360) as f64;
    let n = axes.len();

    if n < 3 || curves.is_empty() {
        return wrap_chart("radar", title, &empty_svg(h as u32));
    }

    let auto_max = curves
        .iter()
        .flat_map(|c| c.values.iter())
        .copied()
        .fold(0.0_f64, f64::max);
    let max_val = max.unwrap_or(auto_max).max(1.0);

    let draw = || -> String {
        let cx = vb_w() / 2.0;
        let cy = h / 2.0;
        let r = (vb_w().min(h) / 2.0) - if narrow() { 28.0 } else { 60.0 };
        let rings = 5;

        let angle_of = |i: usize| -> f64 {
            -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::TAU / (n as f64)
        };

        let point_at = |i: usize, val: f64| -> (f64, f64) {
            let a = angle_of(i);
            let d = (val / max_val) * r;
            (cx + d * a.cos(), cy + d * a.sin())
        };

        let mut svg = format!(
            r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
            vb_w = vb_w(),
            h = h,
        );

        for ring in 1..=rings {
            let frac = ring as f64 / rings as f64;
            let mut pts = String::new();
            for i in 0..n {
                let (px, py) = point_at(i, max_val * frac);
                if !pts.is_empty() {
                    pts.push(' ');
                }
                pts.push_str(&format!("{:.1},{:.1}", px, py));
            }
            svg.push_str(&format!(
                r#"<polygon points="{pts}" fill="none" stroke="rgba(var(--text-rgb),0.1)" stroke-width="1" class="c-radar-ring"/>"#,
            ));
        }

        for (i, axis_label) in axes.iter().enumerate() {
            let (ex, ey) = point_at(i, max_val);
            svg.push_str(&format!(
                r#"<line x1="{cx:.1}" y1="{cy:.1}" x2="{ex:.1}" y2="{ey:.1}" stroke="rgba(var(--text-rgb),0.12)" stroke-width="1" class="c-radar-axis"/>"#,
            ));
            let label_d = r + 16.0;
            let a = angle_of(i);
            let lx = cx + label_d * a.cos();
            let ly = cy + label_d * a.sin();
            let anchor = if (a.cos()).abs() < 0.1 {
                "middle"
            } else if a.cos() > 0.0 {
                "start"
            } else {
                "end"
            };
            // Narrow: numbered axes, names listed in a key under the plot.
            let label = if narrow() {
                (i + 1).to_string()
            } else {
                esc(axis_label)
            };
            svg.push_str(&format!(
                r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anchor}" dominant-baseline="middle" class="c-radar-label">{label}</text>"#,
            ));
        }

        for (ci, curve) in curves.iter().enumerate() {
            let color = series_color(curve.color, ci);
            let mut pts = String::new();
            for (i, &val) in curve.values.iter().enumerate() {
                let (px, py) = point_at(i, val.min(max_val));
                if !pts.is_empty() {
                    pts.push(' ');
                }
                pts.push_str(&format!("{:.1},{:.1}", px, py));
            }
            svg.push_str(&format!(
                r#"<polygon points="{pts}" fill="{color}" fill-opacity="0.18" stroke="{color}" stroke-width="2" class="c-radar-curve"/>"#,
            ));
            for (i, &val) in curve.values.iter().enumerate() {
                let (px, py) = point_at(i, val.min(max_val));
                let tip = format!("{} \u{2014} {}: {}", curve.label, axes[i], fmt_num(val));
                svg.push_str(&format!(
                    r#"<circle cx="{px:.1}" cy="{py:.1}" r="3.5" fill="{color}" class="c-chart-dot"><title>{tip}</title></circle>"#,
                    tip = esc(&tip),
                ));
            }
        }

        svg.push_str("</svg>");
        if narrow() {
            svg.push_str(&axis_key(axes));
        }
        svg
    };
    let svg = dual(draw);

    let legend = if curves.len() > 1 {
        let mut leg = String::from(r#"<ul class="c-chart-legend">"#);
        for (i, c) in curves.iter().enumerate() {
            let color = series_color(c.color, i);
            leg.push_str(&format!(
                r#"<li class="c-chart-legend-item"><span class="c-chart-swatch" style="background:{c}"></span><span>{l}</span></li>"#,
                c = color,
                l = esc(&c.label),
            ));
        }
        leg.push_str("</ul>");
        leg
    } else {
        String::new()
    };

    let title_html = title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|t| {
            format!(
                r#"<figcaption class="c-chart-title">{}</figcaption>"#,
                esc(t)
            )
        })
        .unwrap_or_default();

    Rendered::new(format!(
        r#"<figure class="c-chart c-chart-radar" role="img" aria-label="{aria}">{title}<div class="c-chart-plot">{svg}</div>{legend}</figure>"#,
        aria = title
            .as_deref()
            .map(esc)
            .unwrap_or_else(|| "Radar chart".into()),
        title = title_html,
        svg = svg,
        legend = legend,
    ))
}

// ── Quadrant ────────────────────────────────────────

pub fn render_quadrant(
    title: &Option<String>,
    height: Option<u32>,
    x_axis: &str,
    y_axis: &str,
    quadrants: &[String],
    points: &[crate::types::QuadrantPoint],
) -> Rendered {
    let h = height.unwrap_or(400) as f64;

    if quadrants.len() != 4 || points.is_empty() {
        return wrap_chart("quadrant", title, &empty_svg(h as u32));
    }

    let draw = || -> String {
        let left = if narrow() { 34.0 } else { 90.0 };
        let right = 20.0;
        let top = 10.0;
        let bottom = 40.0;
        let plot_w = vb_w() - left - right;
        let plot_h = h - top - bottom;
        let mid_x = left + plot_w / 2.0;
        let mid_y = top + plot_h / 2.0;

        let mut svg = format!(
            r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
            vb_w = vb_w(),
            h = h,
        );

        let quad_colors = [
            "rgba(52,211,153,0.06)",
            "rgba(251,191,36,0.04)",
            "rgba(248,113,113,0.06)",
            "rgba(60,206,206,0.04)",
        ];
        let quad_rects = [
            (mid_x, top, plot_w / 2.0, plot_h / 2.0),
            (left, top, plot_w / 2.0, plot_h / 2.0),
            (left, mid_y, plot_w / 2.0, plot_h / 2.0),
            (mid_x, mid_y, plot_w / 2.0, plot_h / 2.0),
        ];
        for (i, (qx, qy, qw, qh)) in quad_rects.iter().enumerate() {
            svg.push_str(&format!(
                r#"<rect x="{qx:.1}" y="{qy:.1}" width="{qw:.1}" height="{qh:.1}" fill="{fill}" class="c-quadrant-bg"/>"#,
                fill = quad_colors[i],
            ));
            let lx = qx + qw / 2.0;
            let ly = qy + qh / 2.0;
            svg.push_str(&format!(
                r#"<text x="{lx:.1}" y="{ly:.1}" text-anchor="middle" dominant-baseline="middle" class="c-quadrant-zone-label"{fs}>{label}</text>"#,
                fs = if narrow() { r#" font-size="13""# } else { "" },
                label = esc(&quadrants[i]),
            ));
        }

        svg.push_str(&format!(
            r#"<line x1="{mid_x:.1}" y1="{top:.1}" x2="{mid_x:.1}" y2="{bot:.1}" class="c-quadrant-cross"/>"#,
            bot = top + plot_h,
        ));
        svg.push_str(&format!(
            r#"<line x1="{left:.1}" y1="{mid_y:.1}" x2="{rr:.1}" y2="{mid_y:.1}" class="c-quadrant-cross"/>"#,
            rr = left + plot_w,
        ));

        let x_parts: Vec<&str> = x_axis.split(" \u{2192} ").collect();
        if x_parts.len() == 2 {
            svg.push_str(&format!(
                r#"<text x="{x:.1}" y="{y:.1}" text-anchor="start" class="c-chart-axis">{t}</text>"#,
                x = left,
                y = top + plot_h + 24.0,
                t = esc(x_parts[0]),
            ));
            svg.push_str(&format!(
                r#"<text x="{x:.1}" y="{y:.1}" text-anchor="end" class="c-chart-axis">{t}</text>"#,
                x = left + plot_w,
                y = top + plot_h + 24.0,
                t = esc(x_parts[1]),
            ));
        } else {
            svg.push_str(&format!(
                r#"<text x="{x:.1}" y="{y:.1}" text-anchor="middle" class="c-chart-axis">{t}</text>"#,
                x = mid_x,
                y = top + plot_h + 24.0,
                t = esc(x_axis),
            ));
        }

        svg.push_str(&format!(
            r#"<text x="{x:.1}" y="{y:.1}" text-anchor="middle" transform="rotate(-90,{x:.1},{y:.1})" class="c-chart-axis">{t}</text>"#,
            x = if narrow() { 14.0 } else { left - 50.0 },
            y = mid_y,
            t = esc(y_axis),
        ));

        for (i, pt) in points.iter().enumerate() {
            let px = left + pt.x.clamp(0.0, 1.0) * plot_w;
            let py = top + (1.0 - pt.y.clamp(0.0, 1.0)) * plot_h;
            let color = series_color(pt.color, i);
            let tip = format!("{} ({:.0}%, {:.0}%)", pt.label, pt.x * 100.0, pt.y * 100.0);
            svg.push_str(&format!(
                r#"<circle cx="{px:.1}" cy="{py:.1}" r="6" fill="{color}" class="c-chart-dot"><title>{tip}</title></circle>"#,
                tip = esc(&tip),
            ));
            let label_text = if narrow() {
                fit_px(&pt.label, plot_w / 2.0 - 12.0)
            } else if pt.label.chars().count() > 35 {
                format!("{}…", pt.label.chars().take(32).collect::<String>())
            } else {
                pt.label.clone()
            };
            let (lx, anchor) = if pt.x > 0.5 {
                (px - 10.0, "end")
            } else {
                (px + 10.0, "start")
            };
            svg.push_str(&format!(
                r#"<text x="{lx:.1}" y="{py:.1}" text-anchor="{anchor}" dominant-baseline="middle" class="c-quadrant-point-label">{label}</text>"#,
                label = esc(&label_text),
            ));
        }

        svg.push_str("</svg>");
        svg
    };
    wrap_chart("quadrant", title, &dual(draw))
}

// ── Architecture ────────────────────────────────────

pub fn render_architecture(
    title: &Option<String>,
    height: Option<u32>,
    direction: crate::types::ArchDirection,
    nodes: &[crate::types::ArchNode],
    connections: &[crate::types::ArchConnection],
) -> Rendered {
    use crate::types::ArchDirection;

    let h = height.unwrap_or(300) as f64;

    if nodes.is_empty() {
        return wrap_chart("arch", title, &empty_svg(h as u32));
    }

    let mut col: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut in_set: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for c in connections {
        in_set.insert(&c.to);
    }
    for n in nodes {
        if !in_set.contains(n.id.as_str()) {
            col.insert(&n.id, 0);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for c in connections {
            if let Some(&sc) = col.get(c.from.as_str()) {
                let tc = col.entry(&c.to).or_insert(0);
                if *tc <= sc {
                    *tc = sc + 1;
                    changed = true;
                }
            }
        }
    }
    for n in nodes {
        col.entry(&n.id).or_insert(0);
    }

    let max_col = col.values().copied().max().unwrap_or(0);
    let num_cols = max_col + 1;

    let draw = || -> String {
        // Narrow: always top to bottom, nodes shrink to share a 360px row and
        // the drawing grows tall enough for every row.
        let is_lr = matches!(direction, ArchDirection::LeftToRight) && !narrow();
        let pad = if narrow() { 16.0 } else { 40.0 };
        let widest_row = {
            let mut per: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
            for c in col.values() {
                *per.entry(*c).or_default() += 1;
            }
            per.values().copied().max().unwrap_or(1)
        };
        let node_w: f64 = if narrow() {
            ((vb_w() - pad * 2.0 - 12.0 * (widest_row as f64 - 1.0)) / widest_row as f64).min(130.0)
        } else {
            130.0
        };
        let node_h = 56.0;
        let h = if narrow() {
            h.max(pad * 2.0 + node_h + (num_cols as f64 - 1.0) * (node_h + 44.0))
        } else {
            h
        };
        let row_gap = if narrow() { 12.0 } else { 24.0 };

        let mut cols_nodes: Vec<Vec<&crate::types::ArchNode>> = vec![Vec::new(); num_cols];
        for n in nodes {
            let c = col.get(n.id.as_str()).copied().unwrap_or(0);
            cols_nodes[c].push(n);
        }

        struct NPos {
            cx: f64,
            cy: f64,
        }
        let mut positions: std::collections::HashMap<&str, NPos> = std::collections::HashMap::new();

        if is_lr {
            let col_spacing = if num_cols > 1 {
                (vb_w() - pad * 2.0 - node_w) / (num_cols as f64 - 1.0).max(1.0)
            } else {
                0.0
            };
            for (ci, col_nodes) in cols_nodes.iter().enumerate() {
                let n_count = col_nodes.len();
                let total_h = n_count as f64 * node_h + (n_count as f64 - 1.0).max(0.0) * 16.0;
                let start_y = (h - total_h) / 2.0;
                for (ni, node) in col_nodes.iter().enumerate() {
                    positions.insert(
                        &node.id,
                        NPos {
                            cx: pad + node_w / 2.0 + col_spacing * ci as f64,
                            cy: start_y + ni as f64 * (node_h + 16.0) + node_h / 2.0,
                        },
                    );
                }
            }
        } else {
            let row_spacing = if num_cols > 1 {
                (h - pad * 2.0 - node_h) / (num_cols as f64 - 1.0).max(1.0)
            } else {
                0.0
            };
            for (ci, col_nodes) in cols_nodes.iter().enumerate() {
                let n_count = col_nodes.len();
                let total_w = n_count as f64 * node_w + (n_count as f64 - 1.0).max(0.0) * row_gap;
                let start_x = (vb_w() - total_w) / 2.0;
                for (ni, node) in col_nodes.iter().enumerate() {
                    positions.insert(
                        &node.id,
                        NPos {
                            cx: start_x + ni as f64 * (node_w + row_gap) + node_w / 2.0,
                            cy: pad + node_h / 2.0 + row_spacing * ci as f64,
                        },
                    );
                }
            }
        }

        let mut svg = format!(
            r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
            vb_w = vb_w(),
            h = h,
        );

        svg.push_str(r#"<defs><marker id="arch-arrow" viewBox="0 0 10 7" refX="10" refY="3.5" markerWidth="8" markerHeight="6" orient="auto-start-reverse"><path d="M 0 0 L 10 3.5 L 0 7 z" fill="rgba(var(--text-rgb),0.5)"/></marker></defs>"#);

        for conn in connections {
            let Some(fp) = positions.get(conn.from.as_str()) else {
                continue;
            };
            let Some(tp) = positions.get(conn.to.as_str()) else {
                continue;
            };

            let (x1, y1, x2, y2) = if is_lr {
                (fp.cx + node_w / 2.0, fp.cy, tp.cx - node_w / 2.0, tp.cy)
            } else {
                (fp.cx, fp.cy + node_h / 2.0, tp.cx, tp.cy - node_h / 2.0)
            };

            svg.push_str(&format!(
                r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="rgba(var(--text-rgb),0.3)" stroke-width="1.5" marker-end="url(#arch-arrow)" class="c-arch-edge"/>"#,
            ));

            if let Some(label) = &conn.label {
                // Narrow rows are close together, so midpoint labels of a
                // fan-in or fan-out collide: pin each label to the end of
                // the edge that has only one edge (just under its source,
                // or just above its target).
                let (mx, my, fs) = if narrow() {
                    let outs = connections.iter().filter(|c| c.from == conn.from).count();
                    if outs == 1 {
                        (x1, y1 + 14.0, r#" font-size="13""#)
                    } else {
                        (x2, y2 - 6.0, r#" font-size="13""#)
                    }
                } else {
                    ((x1 + x2) / 2.0, (y1 + y2) / 2.0 - 8.0, "")
                };
                svg.push_str(&format!(
                    r#"<text x="{mx:.1}" y="{my:.1}" text-anchor="middle" class="c-arch-edge-label" style="stroke:var(--bg);stroke-width:3px;paint-order:stroke"{fs}>{l}</text>"#,
                    l = esc(label),
                ));
            }
        }

        for n in nodes {
            let Some(pos) = positions.get(n.id.as_str()) else {
                continue;
            };
            let rx = pos.cx - node_w / 2.0;
            let ry = pos.cy - node_h / 2.0;

            svg.push_str(&format!(
                r#"<rect x="{rx:.1}" y="{ry:.1}" width="{nw}" height="{nh}" rx="8" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5" class="c-arch-node"/>"#,
                nw = node_w,
                nh = node_h,
                stroke = n.color.css(),
            ));
            svg.push_str(&format!(
                r#"<text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-label">{label}</text>"#,
                cx = pos.cx,
                cy = if n.detail.is_some() {
                    pos.cy - 7.0
                } else {
                    pos.cy
                },
                label = esc(&if narrow() { fit_px(&n.label, node_w - 10.0) } else { n.label.clone() }),
            ));
            if let Some(detail) = &n.detail {
                svg.push_str(&format!(
                    r#"<text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-detail"{fs}>{d}</text>"#,
                    fs = if narrow() { r#" font-size="13""# } else { "" },
                    cx = pos.cx,
                    cy = pos.cy + 10.0,
                    d = esc(&if narrow() { fit_px(detail, node_w - 10.0) } else { detail.clone() }),
                ));
            }
        }

        svg.push_str("</svg>");
        svg
    };
    wrap_chart("arch", title, &dual(draw))
}

// ── Pipeline ────────────────────────────────────────

pub fn render_pipeline(
    title: &Option<String>,
    height: Option<u32>,
    inputs: &[crate::types::PipelineItem],
    stages: &[crate::types::PipelineStage],
    outputs: &[crate::types::PipelineItem],
    context: &[crate::types::PipelineItem],
) -> Rendered {
    let h = height.unwrap_or(400) as f64;
    let has_context = !context.is_empty();

    let main_h = if has_context { h * 0.78 } else { h };
    let ctx_y = main_h + 12.0;

    let pad = 16.0;
    let item_h = 44.0;
    let gap = 22.0;
    let stage_gap = 10.0;
    let item_pad_x = 20.0; // horizontal padding inside item boxes
    let char_w_label = 7.2; // approx px per char at label font size
    let char_w_detail = 5.8; // approx px per char at detail font size
    let min_item_w = 80.0;
    let max_item_w = 160.0;

    fn estimate_item_w(
        items: &[crate::types::PipelineItem],
        char_label: f64,
        char_detail: f64,
        pad: f64,
        min_w: f64,
        max_w: f64,
    ) -> f64 {
        let mut widest = 0.0_f64;
        for item in items {
            let label_w = item.label.len() as f64 * char_label;
            let detail_w = item
                .detail
                .as_ref()
                .map(|d| d.len() as f64 * char_detail)
                .unwrap_or(0.0);
            widest = widest.max(label_w).max(detail_w);
        }
        (widest + pad * 2.0).clamp(min_w, max_w)
    }

    let input_w = if inputs.is_empty() {
        min_item_w
    } else {
        estimate_item_w(
            inputs,
            char_w_label,
            char_w_detail,
            item_pad_x,
            min_item_w,
            max_item_w,
        )
    };
    let output_w = if outputs.is_empty() {
        min_item_w
    } else {
        estimate_item_w(
            outputs,
            char_w_label,
            char_w_detail,
            item_pad_x,
            min_item_w,
            max_item_w,
        )
    };

    // Calculate each stage box height
    let cap_row_h = 36.0;
    let cap_gap = 6.0;
    let stage_pad_top = 40.0;
    let stage_pad_bottom = 14.0;

    struct StageLayout {
        y: f64,
        h: f64,
    }
    let stage_heights: Vec<f64> = stages
        .iter()
        .map(|s| {
            let cap_count = s.capabilities.len().max(1);
            stage_pad_top
                + cap_count as f64 * cap_row_h
                + (cap_count as f64 - 1.0).max(0.0) * cap_gap
                + stage_pad_bottom
        })
        .collect();

    let total_stages_h: f64 =
        stage_heights.iter().sum::<f64>() + (stages.len() as f64 - 1.0).max(0.0) * stage_gap;

    let stages_w = vb_w() - pad - input_w - gap - gap - output_w - pad;
    let stages_x = pad + input_w + gap;
    let stages_start_y = (main_h - total_stages_h) / 2.0;

    let mut stage_layouts: Vec<StageLayout> = Vec::new();
    let mut cur_y = stages_start_y;
    for sh in &stage_heights {
        stage_layouts.push(StageLayout { y: cur_y, h: *sh });
        cur_y += sh + stage_gap;
    }

    // Overall center bounding box for arrow targets
    let center_top = stages_start_y;
    let center_bottom = stages_start_y + total_stages_h;
    let center_mid_y = (center_top + center_bottom) / 2.0;

    let input_x = pad;
    let output_x = stages_x + stages_w + gap;

    let mut svg = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w(),
        h = h,
    );

    svg.push_str(r#"<defs><marker id="pipe-arrow" viewBox="0 0 10 7" refX="10" refY="3.5" markerWidth="8" markerHeight="6" orient="auto-start-reverse"><path d="M 0 0 L 10 3.5 L 0 7 z" fill="rgba(var(--text-rgb),0.5)"/></marker></defs>"#);

    // --- Inputs column ---
    let in_total = inputs.len() as f64 * item_h + (inputs.len() as f64 - 1.0).max(0.0) * 10.0;
    let in_start_y = (main_h - in_total) / 2.0;

    for (i, item) in inputs.iter().enumerate() {
        let x = input_x;
        let y = in_start_y + i as f64 * (item_h + 10.0);
        let cx = x + input_w / 2.0;
        let cy = y + item_h / 2.0;
        let opacity = if item.dim { "0.3" } else { "1" };

        svg.push_str(&format!(r#"<g opacity="{opacity}">"#));
        svg.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{input_w}" height="{item_h}" rx="8" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5"/>"#,
            stroke = item.color.css(),
        ));
        svg.push_str(&format!(
            r#"<text x="{cx:.1}" y="{ty:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-label">{l}</text>"#,
            ty = if item.detail.is_some() { cy - 7.0 } else { cy },
            l = esc(&item.label),
        ));
        if let Some(detail) = &item.detail {
            svg.push_str(&format!(
                r#"<text x="{cx:.1}" y="{dy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-detail">{d}</text>"#,
                dy = cy + 10.0,
                d = esc(detail),
            ));
        }
        svg.push_str("</g>");

        // Arrow: input → center
        svg.push_str(&format!(
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="rgba(var(--text-rgb),0.3)" stroke-width="1.5" marker-end="url(#pipe-arrow)"/>"#,
            x1 = x + input_w,
            y1 = cy,
            x2 = stages_x - 4.0,
            y2 = center_mid_y,
        ));
    }

    // --- Stage boxes (stacked vertically) ---
    let stages_cx = stages_x + stages_w / 2.0;

    for (si, stage) in stages.iter().enumerate() {
        let sl = &stage_layouts[si];

        // Stage container
        svg.push_str(&format!(
            r#"<rect x="{sx:.1}" y="{sy:.1}" width="{sw:.1}" height="{sh:.1}" rx="12" fill="rgba(var(--text-rgb),0.03)" stroke="rgba(var(--text-rgb),0.25)" stroke-width="1.5" stroke-dasharray="6 3"/>"#,
            sx = stages_x,
            sy = sl.y,
            sw = stages_w,
            sh = sl.h,
        ));

        // Stage label
        svg.push_str(&format!(
            r#"<text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-label" font-size="13">{l}</text>"#,
            cx = stages_cx,
            cy = sl.y + 16.0,
            l = esc(&stage.label),
        ));
        if let Some(detail) = &stage.detail {
            svg.push_str(&format!(
                r#"<text x="{cx:.1}" y="{cy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-detail" font-size="10">{d}</text>"#,
                cx = stages_cx,
                cy = sl.y + 30.0,
                d = esc(detail),
            ));
        }

        // Capabilities inside stage
        let cap_w = stages_w - 24.0;
        let cap_x = stages_x + 12.0;
        let cap_start_y = sl.y + stage_pad_top;

        for (ci, cap) in stage.capabilities.iter().enumerate() {
            let cy = cap_start_y + ci as f64 * (cap_row_h + cap_gap);
            let opacity = if cap.dim { "0.3" } else { "1" };

            svg.push_str(&format!(r#"<g opacity="{opacity}">"#));
            svg.push_str(&format!(
                r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{rh}" rx="6" fill="rgba(var(--text-rgb),0.05)" stroke="rgba(var(--text-rgb),0.15)" stroke-width="1"/>"#,
                x = cap_x,
                y = cy,
                w = cap_w,
                rh = cap_row_h,
            ));
            let text_cx = cap_x + cap_w / 2.0;
            let text_cy = cy + cap_row_h / 2.0;
            svg.push_str(&format!(
                r#"<text x="{tx:.1}" y="{ty:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-label" font-size="11">{l}</text>"#,
                tx = text_cx,
                ty = if cap.detail.is_some() { text_cy - 6.0 } else { text_cy },
                l = esc(&cap.label),
            ));
            if let Some(detail) = &cap.detail {
                svg.push_str(&format!(
                    r#"<text x="{tx:.1}" y="{ty:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-detail" font-size="9">{d}</text>"#,
                    tx = text_cx,
                    ty = text_cy + 8.0,
                    d = esc(detail),
                ));
            }
            svg.push_str("</g>");
        }
    }

    // --- Outputs column ---
    let out_total = outputs.len() as f64 * item_h + (outputs.len() as f64 - 1.0).max(0.0) * 10.0;
    let out_start_y = (main_h - out_total) / 2.0;

    for (i, item) in outputs.iter().enumerate() {
        let x = output_x;
        let y = out_start_y + i as f64 * (item_h + 10.0);
        let cx = x + output_w / 2.0;
        let cy = y + item_h / 2.0;
        let opacity = if item.dim { "0.3" } else { "1" };

        svg.push_str(&format!(r#"<g opacity="{opacity}">"#));
        svg.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{output_w}" height="{item_h}" rx="8" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5"/>"#,
            stroke = item.color.css(),
        ));
        svg.push_str(&format!(
            r#"<text x="{cx:.1}" y="{ty:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-label">{l}</text>"#,
            ty = if item.detail.is_some() { cy - 7.0 } else { cy },
            l = esc(&item.label),
        ));
        if let Some(detail) = &item.detail {
            svg.push_str(&format!(
                r#"<text x="{cx:.1}" y="{dy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-detail">{d}</text>"#,
                dy = cy + 10.0,
                d = esc(detail),
            ));
        }
        svg.push_str("</g>");

        // Arrow: center → output
        svg.push_str(&format!(
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="rgba(var(--text-rgb),0.3)" stroke-width="1.5" marker-end="url(#pipe-arrow)"/>"#,
            x1 = stages_x + stages_w,
            y1 = center_mid_y,
            x2 = x - 4.0,
            y2 = cy,
        ));
    }

    // --- Context row (bottom) ---
    if has_context {
        let ctx_item_w = input_w.max(output_w) + 20.0;
        let ctx_total_w =
            context.len() as f64 * ctx_item_w + (context.len() as f64 - 1.0).max(0.0) * 16.0;
        let ctx_start_x = (vb_w() - ctx_total_w) / 2.0;

        for (i, item) in context.iter().enumerate() {
            let x = ctx_start_x + i as f64 * (ctx_item_w + 16.0);
            let y = ctx_y;
            let cx = x + ctx_item_w / 2.0;
            let cy = y + item_h / 2.0;

            svg.push_str(&format!(
                r#"<rect x="{x:.1}" y="{y:.1}" width="{ctx_item_w}" height="{item_h}" rx="8" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5"/>"#,
                stroke = item.color.css(),
            ));
            svg.push_str(&format!(
                r#"<text x="{cx:.1}" y="{ty:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-label">{l}</text>"#,
                ty = if item.detail.is_some() { cy - 7.0 } else { cy },
                l = esc(&item.label),
            ));
            if let Some(detail) = &item.detail {
                svg.push_str(&format!(
                    r#"<text x="{cx:.1}" y="{dy:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-node-detail">{d}</text>"#,
                    dy = cy + 10.0,
                    d = esc(detail),
                ));
            }

            // Dashed arrow from context up to bottom of last stage
            let target_y = if let Some(last) = stage_layouts.last() {
                last.y + last.h + 4.0
            } else {
                center_mid_y
            };
            svg.push_str(&format!(
                r#"<line x1="{cx:.1}" y1="{y:.1}" x2="{cx:.1}" y2="{ty:.1}" stroke="rgba(var(--text-rgb),0.2)" stroke-width="1" stroke-dasharray="4 2" marker-end="url(#pipe-arrow)"/>"#,
                ty = target_y,
            ));
        }
    }

    svg.push_str("</svg>");
    wrap_chart("pipeline", title, &svg)
}

/// Emit a background-rect + text pair for an edge label.
/// The rect gives the text a dark knockout so it stays readable over lines.
/// `char_w` ~6.0 for the small font used in edge labels.
fn edge_label_svg(x: f64, y: f64, text: &str, fill: Option<&str>) -> String {
    let fill_attr = fill
        .map(|f| format!(r#" fill="{}""#, f))
        .unwrap_or_default();
    format!(
        r#"<text x="{x:.1}" y="{y:.1}" text-anchor="middle" dominant-baseline="middle" class="c-arch-edge-label" style="stroke:var(--bg,#121113);stroke-width:3px;paint-order:stroke" font-size="10"{fill}>{t}</text>"#,
        t = esc(text),
        fill = fill_attr,
    )
}

// ── Text wrapping for graph node boxes ──────────────
// SVG <text> has no native wrap, so a long label/detail overflows the node
// box and collides with its neighbors. This estimates a wrap width from an
// average px-per-char (same approach as the pipeline sizing above), splits
// into tspans, and feeds the resulting line count back into node height so
// boxes grow to fit instead of clipping.
const GRAPH_LABEL_CHAR_W: f64 = 7.0;
const GRAPH_DETAIL_CHAR_W: f64 = 5.6;
const GRAPH_LABEL_LINE_H: f64 = 15.0;
const GRAPH_DETAIL_LINE_H: f64 = 12.0;
const GRAPH_NODE_PAD_Y: f64 = 16.0;
const GRAPH_NODE_PAD_X: f64 = 20.0;
const GRAPH_LABEL_DETAIL_GAP: f64 = 6.0;
const GRAPH_MAX_WRAP_LINES: usize = 4;

fn wrap_lines(text: &str, char_w: f64, max_width: f64) -> Vec<String> {
    let max_chars = ((max_width / char_w).floor() as usize).max(4);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate_len = if current.is_empty() {
            word.chars().count()
        } else {
            current.chars().count() + 1 + word.chars().count()
        };
        if candidate_len > max_chars && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    if lines.len() > GRAPH_MAX_WRAP_LINES {
        lines.truncate(GRAPH_MAX_WRAP_LINES);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

fn node_stroke(n: &crate::types::GraphNode) -> &str {
    crate::types::resolve_hex(n.hex.as_deref(), n.color)
}

/// Progress badge anchored on the box's top-right corner: a green check for
/// `completed`, an amber play-triangle for `active`, nothing for `upcoming`
/// (the default). Deliberately a fixed color (not `n.color`/`n.hex`) so it
/// reads as a progress signal, independent of whatever role color the box
/// border is already using.
fn progress_badge_svg(
    status: crate::types::TimelineStatus,
    corner_x: f64,
    corner_y: f64,
) -> String {
    use crate::types::TimelineStatus;
    match status {
        TimelineStatus::Upcoming => String::new(),
        TimelineStatus::Completed => format!(
            r##"<circle cx="{cx:.1}" cy="{cy:.1}" r="9" fill="{fill}" stroke="var(--bg)" stroke-width="2"/><path d="M {x1:.1} {y1:.1} L {x2:.1} {y2:.1} L {x3:.1} {y3:.1}" fill="none" stroke="var(--bg)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"##,
            cx = corner_x,
            cy = corner_y,
            fill = SemColor::Green.css(),
            x1 = corner_x - 4.0,
            y1 = corner_y,
            x2 = corner_x - 1.2,
            y2 = corner_y + 2.8,
            x3 = corner_x + 4.2,
            y3 = corner_y - 3.2,
        ),
        TimelineStatus::Active => format!(
            r##"<circle cx="{cx:.1}" cy="{cy:.1}" r="9" fill="{fill}" stroke="var(--bg)" stroke-width="2"/><path d="M {x1:.1} {y1:.1} L {x1:.1} {y2:.1} L {x3:.1} {cy:.1} Z" fill="#0A0E17"/>"##,
            cx = corner_x,
            cy = corner_y,
            fill = SemColor::Yellow.css(),
            x1 = corner_x - 2.5,
            y1 = corner_y - 3.5,
            y2 = corner_y + 3.5,
            x3 = corner_x + 3.5,
        ),
    }
}

fn multiline_text_svg(cx: f64, top_y: f64, lines: &[String], line_h: f64, class: &str) -> String {
    let mut out = String::from("<text>");
    for (i, line) in lines.iter().enumerate() {
        out.push_str(&format!(
            r#"<tspan x="{cx:.1}" y="{y:.1}" text-anchor="middle" class="{class}">{l}</tspan>"#,
            y = top_y + i as f64 * line_h,
            l = esc(line),
        ));
    }
    out.push_str("</text>");
    out
}

pub fn render_graph(
    title: &Option<String>,
    height: Option<u32>,
    direction: crate::types::ArchDirection,
    nodes: &[crate::types::GraphNode],
    edges: &[crate::types::GraphEdge],
    groups: &[crate::types::GraphGroup],
    row_labels: &[Option<String>],
) -> Rendered {
    use crate::types::{ArchDirection, GraphEdgeStyle, GraphShape, PortSide};

    let h = height.unwrap_or(400) as f64;

    if nodes.is_empty() {
        return wrap_chart("graph", title, &empty_svg(h as u32));
    }

    // Per-node dimensions (Enhancement 3: node size hints)
    let default_w = 140.0_f64;
    let default_h = 60.0_f64;
    struct NDims {
        w: f64,
        h: f64,
    }
    let dims: std::collections::HashMap<&str, NDims> = nodes
        .iter()
        .map(|n| {
            let w = n.width.map(|v| v as f64).unwrap_or(default_w);
            let scale = if n.shape == GraphShape::Diamond {
                1.4
            } else {
                1.0
            };
            let h = match n.height {
                Some(v) => v as f64,
                None => {
                    // No explicit height: size the box to fit wrapped text
                    // instead of clipping it.
                    let wrap_w = w * scale - GRAPH_NODE_PAD_X;
                    let label_lines = wrap_lines(&n.label, GRAPH_LABEL_CHAR_W, wrap_w).len() as f64;
                    let detail_lines = n
                        .detail
                        .as_deref()
                        .map(|d| wrap_lines(d, GRAPH_DETAIL_CHAR_W, wrap_w).len() as f64)
                        .unwrap_or(0.0);
                    let gap = if detail_lines > 0.0 {
                        GRAPH_LABEL_DETAIL_GAP
                    } else {
                        0.0
                    };
                    let text_h = label_lines * GRAPH_LABEL_LINE_H
                        + detail_lines * GRAPH_DETAIL_LINE_H
                        + gap
                        + GRAPH_NODE_PAD_Y;
                    text_h.max(default_h)
                }
            };
            (
                n.id.as_str(),
                NDims {
                    w: w * scale,
                    h: h * scale,
                },
            )
        })
        .collect();

    // A node with an explicit `row` switches the whole diagram from
    // topological auto-layout into tiered/grid mode: rows come from `row`
    // directly and (later) x-position comes from `column`, instead of both
    // being derived from edge topology.
    let explicit_mode = nodes.iter().any(|n| n.row.is_some());

    let mut col: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    if explicit_mode {
        for n in nodes {
            col.insert(&n.id, n.row.unwrap_or(0) as usize);
        }
    } else {
        // Drop BOTH directions of bidirectional edges from column assignment
        let edge_set: std::collections::HashSet<(&str, &str)> = edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str()))
            .collect();
        let forward_edges: Vec<&crate::types::GraphEdge> = edges
            .iter()
            .filter(|e| !edge_set.contains(&(e.to.as_str(), e.from.as_str())))
            .collect();

        let mut in_set: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for e in &forward_edges {
            in_set.insert(&e.to);
        }
        for n in nodes {
            if !in_set.contains(n.id.as_str()) {
                col.insert(&n.id, 0);
            }
        }
        let max_iters = nodes.len() * forward_edges.len() + 1;
        let mut iters = 0;
        let mut changed = true;
        while changed && iters < max_iters {
            changed = false;
            iters += 1;
            for e in &forward_edges {
                if let Some(&sc) = col.get(e.from.as_str()) {
                    let tc = col.entry(&e.to).or_insert(0);
                    if *tc <= sc {
                        *tc = sc + 1;
                        changed = true;
                    }
                }
            }
        }
        for n in nodes {
            col.entry(&n.id).or_insert(0);
        }
        let min_col = col.values().copied().min().unwrap_or(0);
        for v in col.values_mut() {
            *v -= min_col;
        }
    }

    let max_col = col.values().copied().max().unwrap_or(0);
    let num_cols = max_col + 1;
    let is_lr = matches!(direction, ArchDirection::LeftToRight);
    let pad = 40.0;
    let group_pad = 24.0;
    let node_gap_v = 32.0;
    let has_groups = !groups.is_empty();
    let min_col_gap = if has_groups {
        120.0
    } else if explicit_mode {
        110.0
    } else {
        80.0
    };

    // Max node dimensions per column (for spacing)
    let mut cols_nodes: Vec<Vec<&crate::types::GraphNode>> = vec![Vec::new(); num_cols];
    for n in nodes {
        let c = col.get(n.id.as_str()).copied().unwrap_or(0);
        cols_nodes[c].push(n);
    }
    let col_max_w: Vec<f64> = cols_nodes
        .iter()
        .map(|cn| {
            cn.iter()
                .map(|n| dims.get(n.id.as_str()).map(|d| d.w).unwrap_or(default_w))
                .fold(default_w, f64::max)
        })
        .collect();
    let col_max_h: Vec<f64> = cols_nodes
        .iter()
        .map(|cn| {
            cn.iter()
                .map(|n| dims.get(n.id.as_str()).map(|d| d.h).unwrap_or(default_h))
                .fold(default_h, f64::max)
        })
        .collect();
    let max_col_height = cols_nodes.iter().map(|cn| cn.len()).max().unwrap_or(1);

    // Aligned column count across ALL rows (not just the widest one), so a
    // sparse row's nodes land in the same x-slots as their counterparts in a
    // fuller row instead of centering independently.
    let num_align_cols = if explicit_mode {
        nodes
            .iter()
            .filter_map(|n| n.column)
            .max()
            .map(|m| m as usize + 1)
            .unwrap_or_else(|| cols_nodes.iter().map(|cn| cn.len()).max().unwrap_or(1))
    } else {
        0
    };

    let needed_w = if is_lr {
        pad * 2.0 + col_max_w.iter().sum::<f64>() + (num_cols as f64 - 1.0).max(0.0) * min_col_gap
    } else if explicit_mode {
        pad * 2.0
            + num_align_cols as f64 * default_w
            + (num_align_cols as f64 - 1.0).max(0.0) * node_gap_v
    } else {
        let max_row_count = cols_nodes.iter().map(|cn| cn.len()).max().unwrap_or(1);
        pad * 2.0
            + max_row_count as f64 * default_w
            + (max_row_count as f64 - 1.0).max(0.0) * node_gap_v
    };
    let vb_w = needed_w.max(vb_w());

    let needed_h = if !is_lr {
        pad * 2.0 + col_max_h.iter().sum::<f64>() + (num_cols as f64 - 1.0).max(0.0) * min_col_gap
    } else {
        pad * 2.0
            + max_col_height as f64 * default_h
            + (max_col_height as f64 - 1.0).max(0.0) * node_gap_v
    };
    let h = h.max(needed_h);

    struct NPos {
        cx: f64,
        cy: f64,
    }
    let mut positions: std::collections::HashMap<&str, NPos> = std::collections::HashMap::new();
    // (row center y, row half-height), TB mode only, one entry per row in
    // display order. Used to draw the row label + dashed rule above a tier.
    let mut row_bands: Vec<(f64, f64)> = Vec::new();

    if is_lr {
        // Cumulative x positions based on per-column max widths
        let mut col_cx: Vec<f64> = Vec::with_capacity(num_cols);
        let mut x_cursor = pad;
        for &cw in col_max_w.iter() {
            col_cx.push(x_cursor + cw / 2.0);
            x_cursor += cw + min_col_gap;
        }
        // Center columns in viewBox if there's extra space
        let total_used = x_cursor - min_col_gap + pad;
        let x_offset = if vb_w > total_used {
            (vb_w - total_used) / 2.0
        } else {
            0.0
        };

        for (ci, col_nodes) in cols_nodes.iter().enumerate() {
            let n_count = col_nodes.len();
            let total_h = n_count as f64 * default_h + (n_count as f64 - 1.0).max(0.0) * node_gap_v;
            let start_y = (h - total_h) / 2.0;
            for (ni, node) in col_nodes.iter().enumerate() {
                positions.insert(
                    &node.id,
                    NPos {
                        cx: col_cx[ci] + x_offset,
                        cy: start_y + ni as f64 * (default_h + node_gap_v) + default_h / 2.0,
                    },
                );
            }
        }
    } else {
        let mut row_cy: Vec<f64> = Vec::with_capacity(num_cols);
        let mut y_cursor = pad;
        for &ch in col_max_h.iter() {
            row_cy.push(y_cursor + ch / 2.0);
            y_cursor += ch + min_col_gap;
        }
        let total_used = y_cursor - min_col_gap + pad;
        let y_offset = if h > total_used {
            (h - total_used) / 2.0
        } else {
            0.0
        };

        let align_col_w = default_w + node_gap_v;
        let grid_w = num_align_cols as f64 * align_col_w;
        let align_x_offset = if explicit_mode && vb_w > grid_w {
            (vb_w - grid_w) / 2.0
        } else {
            0.0
        };

        for (ci, col_nodes) in cols_nodes.iter().enumerate() {
            row_bands.push((row_cy[ci] + y_offset, col_max_h[ci] / 2.0));

            if explicit_mode {
                for (ni, node) in col_nodes.iter().enumerate() {
                    let node_col = node.column.unwrap_or(ni as u32) as f64;
                    positions.insert(
                        &node.id,
                        NPos {
                            cx: align_x_offset + node_col * align_col_w + align_col_w / 2.0,
                            cy: row_cy[ci] + y_offset,
                        },
                    );
                }
            } else {
                let n_count = col_nodes.len();
                let total_w =
                    n_count as f64 * default_w + (n_count as f64 - 1.0).max(0.0) * node_gap_v;
                let start_x = (vb_w - total_w) / 2.0;
                for (ni, node) in col_nodes.iter().enumerate() {
                    positions.insert(
                        &node.id,
                        NPos {
                            cx: start_x + ni as f64 * (default_w + node_gap_v) + default_w / 2.0,
                            cy: row_cy[ci] + y_offset,
                        },
                    );
                }
            }
        }
    }

    // Detect bidirectional edges
    let mut edge_pairs: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    for e in edges {
        edge_pairs.insert((e.from.clone(), e.to.clone()));
    }
    let is_bidir =
        |from: &str, to: &str| -> bool { edge_pairs.contains(&(to.to_string(), from.to_string())) };

    let mut svg = format!(
        r#"<svg viewBox="0 0 {vb_w} {h}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#,
        vb_w = vb_w,
        h = h,
    );

    svg.push_str(r#"<defs><marker id="graph-arrow" viewBox="0 0 10 7" refX="10" refY="3.5" markerWidth="8" markerHeight="6" orient="auto-start-reverse"><path d="M 0 0 L 10 3.5 L 0 7 z" fill="rgba(var(--text-rgb),0.5)"/></marker></defs>"#);

    // ── Row labels (tiered/grid mode) ──
    if !is_lr {
        for (ri, &(band_cy, half_h)) in row_bands.iter().enumerate() {
            let Some(Some(label)) = row_labels.get(ri) else {
                continue;
            };
            let rule_y = band_cy - half_h - 18.0;
            let text_y = rule_y - 8.0;
            svg.push_str(&format!(
                r#"<text x="{pad:.1}" y="{ty:.1}" class="c-arch-node-detail" font-weight="600">{l}</text>"#,
                pad = pad,
                ty = text_y,
                l = esc(label),
            ));
            svg.push_str(&format!(
                r#"<line x1="{pad:.1}" y1="{ry:.1}" x2="{x2:.1}" y2="{ry:.1}" stroke="rgba(var(--text-rgb),0.15)" stroke-width="1" stroke-dasharray="2 3"/>"#,
                pad = pad,
                ry = rule_y,
                x2 = vb_w - pad,
            ));
        }
    }

    // ── Groups: nested containers (Enhancement 1 + 4) ──
    // Compute group bounding boxes, then expand parents to contain children
    struct GBounds {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    let mut group_bounds: std::collections::HashMap<&str, GBounds> =
        std::collections::HashMap::new();

    // First pass: leaf group bounds from member nodes
    for grp in groups {
        let members: Vec<(&NPos, &NDims)> = nodes
            .iter()
            .filter(|n| n.group.as_deref() == Some(&grp.id))
            .filter_map(|n| {
                let pos = positions.get(n.id.as_str())?;
                let d = dims.get(n.id.as_str())?;
                Some((pos, d))
            })
            .collect();
        if members.is_empty() {
            continue;
        }

        let min_x = members
            .iter()
            .map(|(p, d)| p.cx - d.w / 2.0)
            .fold(f64::INFINITY, f64::min);
        let min_y = members
            .iter()
            .map(|(p, d)| p.cy - d.h / 2.0)
            .fold(f64::INFINITY, f64::min);
        let max_x = members
            .iter()
            .map(|(p, d)| p.cx + d.w / 2.0)
            .fold(f64::NEG_INFINITY, f64::max);
        let max_y = members
            .iter()
            .map(|(p, d)| p.cy + d.h / 2.0)
            .fold(f64::NEG_INFINITY, f64::max);

        let gx = min_x - group_pad;
        let gy = min_y - group_pad - 14.0;
        let gw = max_x - min_x + group_pad * 2.0;
        let gh = max_y - min_y + group_pad * 2.0 + 14.0;
        group_bounds.insert(
            &grp.id,
            GBounds {
                x: gx,
                y: gy,
                w: gw,
                h: gh,
            },
        );
    }

    // Second pass: expand parent groups to contain children
    for grp in groups {
        if grp.parent.is_none() {
            continue;
        }
        let parent_id = grp.parent.as_deref().unwrap();
        let Some(child_b) = group_bounds.get(grp.id.as_str()) else {
            continue;
        };
        let cx = child_b.x;
        let cy = child_b.y;
        let cx2 = child_b.x + child_b.w;
        let cy2 = child_b.y + child_b.h;

        let parent_b = group_bounds.entry(parent_id).or_insert(GBounds {
            x: cx - group_pad,
            y: cy - group_pad - 14.0,
            w: (cx2 - cx) + group_pad * 2.0,
            h: (cy2 - cy) + group_pad * 2.0 + 14.0,
        });
        let px2 = parent_b.x + parent_b.w;
        let py2 = parent_b.y + parent_b.h;
        let new_x = parent_b.x.min(cx - group_pad);
        let new_y = parent_b.y.min(cy - group_pad - 14.0);
        let new_x2 = px2.max(cx2 + group_pad);
        let new_y2 = py2.max(cy2 + group_pad);
        parent_b.x = new_x;
        parent_b.y = new_y;
        parent_b.w = new_x2 - new_x;
        parent_b.h = new_y2 - new_y;
    }

    // Render groups: parents first (those with no parent), then children
    let parent_groups: Vec<&crate::types::GraphGroup> =
        groups.iter().filter(|g| g.parent.is_none()).collect();
    let child_groups: Vec<&crate::types::GraphGroup> =
        groups.iter().filter(|g| g.parent.is_some()).collect();

    for grp in parent_groups.iter().chain(child_groups.iter()) {
        let Some(b) = group_bounds.get(grp.id.as_str()) else {
            continue;
        };
        let stroke = grp
            .color
            .map(|c| c.css())
            .unwrap_or("rgba(var(--text-rgb),0.2)");
        svg.push_str(&format!(
            r#"<rect x="{gx:.1}" y="{gy:.1}" width="{gw:.1}" height="{gh:.1}" rx="10" fill="rgba(var(--text-rgb),0.02)" stroke="{stroke}" stroke-width="1" stroke-dasharray="5 3"/>"#,
            gx = b.x, gy = b.y, gw = b.w, gh = b.h,
        ));
        if let Some(lbl) = &grp.label {
            svg.push_str(&format!(
                r#"<text x="{x:.1}" y="{y:.1}" class="c-arch-node-detail" dominant-baseline="middle">{l}</text>"#,
                x = b.x + 8.0, y = b.y + 10.0, l = esc(lbl),
            ));
        }
    }

    // ── Per-side port assignment with geographic sorting ──
    // Side encoding: 0=Right, 1=Left, 2=Top, 3=Bottom
    let mut edge_src_side: Vec<u8> = Vec::with_capacity(edges.len());
    let mut edge_tgt_side: Vec<u8> = Vec::with_capacity(edges.len());
    let mut src_groups: std::collections::HashMap<(&str, u8), Vec<(usize, f64)>> =
        std::collections::HashMap::new();
    let mut tgt_groups: std::collections::HashMap<(&str, u8), Vec<(usize, f64)>> =
        std::collections::HashMap::new();

    for (ei, edge) in edges.iter().enumerate() {
        let fp = positions.get(edge.from.as_str());
        let tp = positions.get(edge.to.as_str());
        let (Some(fp), Some(tp)) = (fp, tp) else {
            edge_src_side.push(0);
            edge_tgt_side.push(1);
            continue;
        };

        let bidir = is_bidir(&edge.from, &edge.to);
        let (ss, ts) = if is_lr {
            let forward = tp.cx >= fp.cx;
            if bidir && !forward {
                (2u8, 2u8) // backward bidir: top→top, arcs over
            } else {
                (
                    if forward { 0u8 } else { 1u8 },
                    if forward { 1u8 } else { 0u8 },
                )
            }
        } else {
            let same_row = (tp.cy - fp.cy).abs() < 0.5;
            if same_row {
                // Lateral edge within a tier (explicit-mode row): connect
                // left/right ports instead of top/bottom so it draws as a
                // clean horizontal arrow rather than dipping below the box.
                let forward = tp.cx >= fp.cx;
                (
                    if forward { 0u8 } else { 1u8 },
                    if forward { 1u8 } else { 0u8 },
                )
            } else {
                let downward = tp.cy >= fp.cy;
                if bidir && !downward {
                    (0u8, 0u8) // backward bidir in TB: right→right
                } else {
                    (
                        if downward { 3u8 } else { 2u8 },
                        if downward { 2u8 } else { 3u8 },
                    )
                }
            }
        };
        edge_src_side.push(ss);
        edge_tgt_side.push(ts);

        let src_sort = if ss == 0 || ss == 1 { tp.cy } else { tp.cx };
        let tgt_sort = if ts == 0 || ts == 1 { fp.cy } else { fp.cx };
        src_groups
            .entry((edge.from.as_str(), ss))
            .or_default()
            .push((ei, src_sort));
        tgt_groups
            .entry((edge.to.as_str(), ts))
            .or_default()
            .push((ei, tgt_sort));
    }

    for entries in src_groups.values_mut() {
        entries.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    }
    for entries in tgt_groups.values_mut() {
        entries.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    }

    let mut src_slot: Vec<(usize, usize)> = vec![(0, 1); edges.len()];
    let mut tgt_slot: Vec<(usize, usize)> = vec![(0, 1); edges.len()];
    for entries in src_groups.values() {
        let count = entries.len();
        for (slot, &(ei, _)) in entries.iter().enumerate() {
            src_slot[ei] = (slot, count);
        }
    }
    for entries in tgt_groups.values() {
        let count = entries.len();
        for (slot, &(ei, _)) in entries.iter().enumerate() {
            tgt_slot[ei] = (slot, count);
        }
    }

    let port_spread = 0.85_f64;
    let port_pos =
        |cx: f64, cy: f64, w: f64, h: f64, side: u8, slot: usize, count: usize| -> (f64, f64) {
            let off = if count > 1 {
                ((slot as f64 + 0.5) / count as f64 - 0.5) * port_spread
            } else {
                0.0
            };
            match side {
                0 => (cx + w / 2.0, cy + off * h),
                1 => (cx - w / 2.0, cy + off * h),
                2 => (cx + off * w, cy - h / 2.0),
                3 => (cx + off * w, cy + h / 2.0),
                _ => (cx, cy),
            }
        };

    // ── Render edges ──
    for (ei, edge) in edges.iter().enumerate() {
        let Some(fp) = positions.get(edge.from.as_str()) else {
            continue;
        };
        let Some(tp) = positions.get(edge.to.as_str()) else {
            continue;
        };
        let fd = dims
            .get(edge.from.as_str())
            .map(|d| (d.w, d.h))
            .unwrap_or((default_w, default_h));
        let td = dims
            .get(edge.to.as_str())
            .map(|d| (d.w, d.h))
            .unwrap_or((default_w, default_h));

        let bidir = is_bidir(&edge.from, &edge.to);
        let dx = tp.cx - fp.cx;
        let dy = tp.cy - fp.cy;
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let norm_perp_x = -dy / len;
        let norm_perp_y = dx / len;

        let (s_slot, s_count) = src_slot[ei];
        let (t_slot, t_count) = tgt_slot[ei];
        let (sx1, sy1) = port_pos(fp.cx, fp.cy, fd.0, fd.1, edge_src_side[ei], s_slot, s_count);
        let (sx2, sy2) = port_pos(tp.cx, tp.cy, td.0, td.1, edge_tgt_side[ei], t_slot, t_count);

        let mut route_offset = 0.0_f64;
        if !bidir {
            for n in nodes {
                if n.id == edge.from || n.id == edge.to {
                    continue;
                }
                let Some(np) = positions.get(n.id.as_str()) else {
                    continue;
                };
                let nd = dims
                    .get(n.id.as_str())
                    .map(|d| (d.w, d.h))
                    .unwrap_or((default_w, default_h));
                let ax = np.cx - fp.cx;
                let ay = np.cy - fp.cy;
                let proj = (ax * dx + ay * dy) / (len * len);
                if !(0.02..=0.98).contains(&proj) {
                    continue;
                }
                let closest_x = fp.cx + proj * dx;
                let closest_y = fp.cy + proj * dy;
                let dist = ((np.cx - closest_x).powi(2) + (np.cy - closest_y).powi(2)).sqrt();
                let clearance = (nd.0 / 2.0 + 30.0).max(nd.1 / 2.0 + 30.0);
                if dist < clearance {
                    let cross = ax * dy - ay * dx;
                    let needed = clearance - dist + 25.0;
                    let sign = if cross >= 0.0 { 1.0 } else { -1.0 };
                    let candidate = sign * needed;
                    if candidate.abs() > route_offset.abs() {
                        route_offset = candidate;
                    }
                }
            }
        }

        let needs_curve = bidir || route_offset.abs() > 1.0;

        let stroke_color = edge.color.unwrap_or(SemColor::Default);
        let dash_attr = match edge.style {
            GraphEdgeStyle::Dashed => r#" stroke-dasharray="6 3""#,
            GraphEdgeStyle::Solid => "",
        };

        let (label_x, label_y);

        if needs_curve {
            let curve_offset = if bidir {
                let backward = if is_lr { tp.cx < fp.cx } else { tp.cy < fp.cy };
                let mut offset = 40.0_f64;
                if backward && !groups.is_empty() {
                    let mid_y = (sy1 + sy2) / 2.0;
                    let left_x = sx1.min(sx2);
                    let right_x = sx1.max(sx2);
                    let perp_y_abs = norm_perp_y.abs().max(0.1);
                    for grp in groups {
                        if let Some(b) = group_bounds.get(grp.id.as_str()) {
                            let g_right = b.x + b.w;
                            if g_right > left_x && b.x < right_x && b.y < mid_y {
                                let needed = 2.0 * (mid_y - b.y + 15.0) / perp_y_abs;
                                if needed > offset {
                                    offset = needed;
                                }
                            }
                        }
                    }
                }
                offset
            } else {
                route_offset
            };
            let cpx = (sx1 + sx2) / 2.0 + norm_perp_x * curve_offset;
            let cpy = (sy1 + sy2) / 2.0 + norm_perp_y * curve_offset;
            svg.push_str(&format!(
                r#"<path d="M {sx1:.1},{sy1:.1} Q {cpx:.1},{cpy:.1} {sx2:.1},{sy2:.1}" fill="none" stroke="rgba(var(--text-rgb),0.3)" stroke-width="1.5"{dash} marker-end="url(#graph-arrow)" class="c-arch-edge"/>"#,
                dash = dash_attr,
            ));
            if bidir {
                let t = 0.25_f64;
                let mt = 1.0 - t;
                label_x = mt * mt * sx1 + 2.0 * mt * t * cpx + t * t * sx2;
                label_y = mt * mt * sy1 + 2.0 * mt * t * cpy + t * t * sy2;
            } else {
                label_x = 0.25 * sx1 + 0.5 * cpx + 0.25 * sx2;
                label_y = 0.25 * sy1 + 0.5 * cpy + 0.25 * sy2;
            }
        } else {
            svg.push_str(&format!(
                r#"<line x1="{sx1:.1}" y1="{sy1:.1}" x2="{sx2:.1}" y2="{sy2:.1}" stroke="rgba(var(--text-rgb),0.3)" stroke-width="1.5"{dash} marker-end="url(#graph-arrow)" class="c-arch-edge"/>"#,
                dash = dash_attr,
            ));
            label_x = (sx1 + sx2) / 2.0;
            label_y = (sy1 + sy2) / 2.0;
        }

        if let Some(label) = &edge.label {
            svg.push_str(&edge_label_svg(
                label_x,
                label_y - 8.0,
                label,
                Some(stroke_color.css()),
            ));
        }
    }

    // ── Nodes with per-node sizes + port labels (Enhancement 3 + 5) ──
    for n in nodes {
        let Some(pos) = positions.get(n.id.as_str()) else {
            continue;
        };
        let d = dims
            .get(n.id.as_str())
            .map(|d| (d.w, d.h))
            .unwrap_or((default_w, default_h));
        let nw = d.0;
        let nh = d.1;
        let rx = pos.cx - nw / 2.0;
        let ry = pos.cy - nh / 2.0;

        match n.shape {
            GraphShape::Box => {
                svg.push_str(&format!(
                    r#"<rect x="{rx:.1}" y="{ry:.1}" width="{nw}" height="{nh}" rx="8" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5" class="c-arch-node"/>"#,
                    stroke = node_stroke(n),
                ));
            }
            GraphShape::Diamond => {
                let cx = pos.cx;
                let cy = pos.cy;
                let hw = nw / 2.0;
                let hh = nh / 2.0;
                svg.push_str(&format!(
                    r#"<polygon points="{cx:.1},{top:.1} {right:.1},{cy:.1} {cx:.1},{bot:.1} {left:.1},{cy:.1}" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5" class="c-arch-node"/>"#,
                    top = cy - hh, right = cx + hw, bot = cy + hh, left = cx - hw,
                    stroke = node_stroke(n),
                ));
            }
            GraphShape::Pill => {
                svg.push_str(&format!(
                    r#"<rect x="{rx:.1}" y="{ry:.1}" width="{nw}" height="{nh}" rx="{rx_val}" fill="rgba(var(--text-rgb),0.06)" stroke="{stroke}" stroke-width="1.5" class="c-arch-node"/>"#,
                    rx_val = nh / 2.0, stroke = node_stroke(n),
                ));
            }
        }

        svg.push_str(&progress_badge_svg(
            n.status,
            pos.cx + nw / 2.0,
            pos.cy - nh / 2.0,
        ));

        let wrap_w = nw - GRAPH_NODE_PAD_X;
        let label_lines = wrap_lines(&n.label, GRAPH_LABEL_CHAR_W, wrap_w);
        let detail_lines = n
            .detail
            .as_deref()
            .map(|d| wrap_lines(d, GRAPH_DETAIL_CHAR_W, wrap_w));
        let gap = if detail_lines.is_some() {
            GRAPH_LABEL_DETAIL_GAP
        } else {
            0.0
        };
        let total_text_h = label_lines.len() as f64 * GRAPH_LABEL_LINE_H
            + gap
            + detail_lines
                .as_ref()
                .map(|l| l.len() as f64 * GRAPH_DETAIL_LINE_H)
                .unwrap_or(0.0);

        let mut cursor_y = pos.cy - total_text_h / 2.0 + GRAPH_LABEL_LINE_H * 0.72;
        svg.push_str(&multiline_text_svg(
            pos.cx,
            cursor_y,
            &label_lines,
            GRAPH_LABEL_LINE_H,
            "c-arch-node-label",
        ));
        cursor_y += (label_lines.len() as f64 - 1.0) * GRAPH_LABEL_LINE_H;
        if let Some(detail_lines) = &detail_lines {
            cursor_y += GRAPH_LABEL_LINE_H * 0.28 + gap + GRAPH_DETAIL_LINE_H * 0.72;
            svg.push_str(&multiline_text_svg(
                pos.cx,
                cursor_y,
                detail_lines,
                GRAPH_DETAIL_LINE_H,
                "c-arch-node-detail",
            ));
        }

        // Port labels (Enhancement 5)
        for port in &n.ports {
            let (px, py, anchor) = match port.side {
                PortSide::Right => (pos.cx + nw / 2.0 - 4.0, pos.cy, "end"),
                PortSide::Left => (pos.cx - nw / 2.0 + 4.0, pos.cy, "start"),
                PortSide::Top => (pos.cx, pos.cy - nh / 2.0 + 10.0, "middle"),
                PortSide::Bottom => (pos.cx, pos.cy + nh / 2.0 - 4.0, "middle"),
            };
            svg.push_str(&format!(
                r#"<text x="{px:.1}" y="{py:.1}" text-anchor="{anchor}" dominant-baseline="middle" class="c-arch-node-detail" font-size="9" opacity="0.6">{l}</text>"#,
                l = esc(&port.label),
            ));
        }
    }

    svg.push_str("</svg>");
    wrap_chart("graph", title, &svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_num_trims_integer_and_decimal() {
        assert_eq!(fmt_num(42.0), "42");
        assert_eq!(fmt_num(42.5), "42.5");
        assert_eq!(fmt_num(0.0), "0");
        assert_eq!(fmt_num(1.10), "1.1");
    }

    #[test]
    fn nice_scale_produces_round_steps() {
        let (_, max, step) = nice_scale(0.0, 125.0, 5);
        assert!(max >= 125.0);
        assert!(step > 0.0);
        assert!((max / step).round() * step - max < 1e-6);
    }

    #[test]
    fn polar_places_zero_angle_at_twelve_oclock() {
        let (x, y) = polar(100.0, 100.0, 50.0, 0.0);
        assert!((x - 100.0).abs() < 1e-6);
        assert!((y - 50.0).abs() < 1e-6);
    }

    #[test]
    fn collect_buckets_preserves_first_seen_order() {
        let a_points = vec![
            ChartPoint {
                label: "Jan".into(),
                value: 1.0,
                color: None,
            },
            ChartPoint {
                label: "Feb".into(),
                value: 2.0,
                color: None,
            },
        ];
        let b_points = vec![
            ChartPoint {
                label: "Feb".into(),
                value: 3.0,
                color: None,
            },
            ChartPoint {
                label: "Mar".into(),
                value: 4.0,
                color: None,
            },
        ];
        let series = vec![
            NormSeries {
                label: "A",
                color: None,
                points: &a_points,
            },
            NormSeries {
                label: "B",
                color: None,
                points: &b_points,
            },
        ];
        let buckets = collect_buckets(&series);
        assert_eq!(buckets, vec!["Jan", "Feb", "Mar"]);
    }

    #[test]
    fn sankey_renders_svg_with_flows() {
        let flows = vec![
            crate::types::SankeyFlow {
                source: "A".into(),
                target: "B".into(),
                value: 80.0,
            },
            crate::types::SankeyFlow {
                source: "A".into(),
                target: "C".into(),
                value: 20.0,
            },
        ];
        let colors = std::collections::HashMap::new();
        let result = render_sankey(&Some("Test".into()), None, &flows, &colors);
        assert!(result.html.contains("<svg"), "should contain SVG element");
        assert!(result.html.contains("c-sankey"), "should have sankey class");
        assert!(result.html.contains("Test"), "should contain title");
    }

    #[test]
    fn sankey_empty_flows_renders_empty() {
        let flows: Vec<crate::types::SankeyFlow> = vec![];
        let colors = std::collections::HashMap::new();
        let result = render_sankey(&None, None, &flows, &colors);
        assert!(result.html.contains("No data"), "should show empty state");
    }

    #[test]
    fn radar_renders_svg_with_curves() {
        let curves = vec![
            crate::types::RadarCurve {
                label: "Before".into(),
                values: vec![1.0, 4.0, 2.0],
                color: None,
            },
            crate::types::RadarCurve {
                label: "After".into(),
                values: vec![9.0, 6.0, 8.0],
                color: None,
            },
        ];
        let axes = vec!["A".into(), "B".into(), "C".into()];
        let result = render_radar(&Some("Test".into()), None, &axes, &curves, Some(10.0));
        assert!(result.html.contains("<svg"), "should contain SVG");
        assert!(result.html.contains("c-radar"), "should have radar class");
        assert!(
            result.html.contains("polygon"),
            "should render data polygons"
        );
    }

    #[test]
    fn quadrant_renders_svg_with_points() {
        let points = vec![
            crate::types::QuadrantPoint {
                label: "A".into(),
                x: 0.9,
                y: 0.9,
                color: Some(crate::types::SemColor::Red),
            },
            crate::types::QuadrantPoint {
                label: "B".into(),
                x: 0.2,
                y: 0.3,
                color: None,
            },
        ];
        let quads = vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()];
        let result = render_quadrant(&Some("Test".into()), None, "X", "Y", &quads, &points);
        assert!(result.html.contains("<svg"), "should contain SVG");
        assert!(
            result.html.contains("c-quadrant"),
            "should have quadrant class"
        );
        assert!(result.html.contains("Q1"), "should render quadrant labels");
    }

    #[test]
    fn architecture_renders_svg_with_nodes() {
        let nodes = vec![
            crate::types::ArchNode {
                id: "a".into(),
                label: "Source".into(),
                detail: None,
                icon: None,
                color: crate::types::SemColor::Teal,
            },
            crate::types::ArchNode {
                id: "b".into(),
                label: "Sink".into(),
                detail: Some("Details".into()),
                icon: None,
                color: crate::types::SemColor::Green,
            },
        ];
        let conns = vec![crate::types::ArchConnection {
            from: "a".into(),
            to: "b".into(),
            label: Some("flow".into()),
        }];
        let result = render_architecture(
            &Some("Test".into()),
            None,
            crate::types::ArchDirection::LeftToRight,
            &nodes,
            &conns,
        );
        assert!(result.html.contains("<svg"), "should contain SVG");
        assert!(result.html.contains("c-arch"), "should have arch class");
        assert!(result.html.contains("Source"), "should contain node label");
        assert!(result.html.contains("flow"), "should contain edge label");
    }
}
