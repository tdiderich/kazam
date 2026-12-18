//! Shared data preparation for statistical chart kinds, used by page
//! validation, static HTML/SVG rendering, and the terminal renderer.
use crate::types::{ChartKind, ScatterPoint};

#[derive(Clone, Copy)]
pub(crate) struct Input<'a> {
    pub points: &'a Option<Vec<ScatterPoint>>,
    pub observations: &'a Option<Vec<f64>>,
    pub bin_edges: &'a Option<Vec<f64>>,
}

pub(crate) struct Bin {
    pub left: f64,
    pub right: f64,
    pub count: usize,
    pub height: f64,
    pub last: bool,
}

impl Bin {
    pub fn interval(&self) -> String {
        format!(
            "[{}, {}{}",
            self.left,
            self.right,
            if self.last { ']' } else { ')' }
        )
    }
}

pub(crate) enum Stats<'a> {
    Scatter(&'a [ScatterPoint]),
    Histogram { bins: Vec<Bin>, density: bool },
}

pub(crate) fn prepare(
    kind: ChartKind,
    input: Input<'_>,
    legacy: bool,
) -> Result<Option<Stats<'_>>, &'static str> {
    let valid = |n: f64| n.is_finite() && n.abs() <= 1e100;
    let Input {
        points,
        observations,
        bin_edges,
    } = input;
    match kind {
        ChartKind::Scatter => {
            if legacy || observations.is_some() || bin_edges.is_some() {
                return Err(
                    "scatter uses points only, not data, series, observations, or bin_edges",
                );
            }
            let points = points.as_deref().ok_or("scatter requires points")?;
            if !(1..=240).contains(&points.len()) {
                return Err("scatter requires 1 to 240 points");
            }
            if points.iter().any(|p| !valid(p.x) || !valid(p.y)) {
                return Err("scatter coordinates must be finite and at most 1e100 in magnitude");
            }
            Ok(Some(Stats::Scatter(points)))
        }
        ChartKind::Histogram => {
            if legacy || points.is_some() {
                return Err(
                    "histogram uses observations and bin_edges only, not data, series, or points",
                );
            }
            let obs = observations
                .as_deref()
                .ok_or("histogram requires observations")?;
            let edges = bin_edges.as_deref().ok_or("histogram requires bin_edges")?;
            if !(1..=20_000).contains(&obs.len()) {
                return Err("histogram requires 1 to 20000 observations");
            }
            if !(2..=49).contains(&edges.len()) {
                return Err("histogram requires 2 to 49 bin edges (1 to 48 bins)");
            }
            if edges.iter().any(|&e| !valid(e)) || edges.windows(2).any(|p| p[1] <= p[0]) {
                return Err("histogram bin_edges must be finite, strictly increasing, and at most 1e100 in magnitude");
            }
            if obs
                .iter()
                .any(|&v| !valid(v) || v < edges[0] || v > edges[edges.len() - 1])
            {
                return Err("histogram observations must be finite and inside the bin_edges range");
            }
            let reference = edges[1] - edges[0];
            let density = edges
                .windows(2)
                .any(|p| ((p[1] - p[0]) - reference).abs() > reference * 1e-9);
            let mut bins: Vec<Bin> = edges
                .windows(2)
                .enumerate()
                .map(|(i, e)| Bin {
                    left: e[0],
                    right: e[1],
                    count: 0,
                    height: 0.0,
                    last: i + 2 == edges.len(),
                })
                .collect();
            let last = bins.len() - 1;
            for &v in obs {
                bins[(edges.partition_point(|&edge| edge <= v) - 1).min(last)].count += 1;
            }
            for b in &mut bins {
                b.height = if density {
                    b.count as f64 / (b.right - b.left)
                } else {
                    b.count as f64
                };
                if !b.height.is_finite() {
                    return Err("histogram bins are too narrow to plot count density safely");
                }
            }
            Ok(Some(Stats::Histogram { bins, density }))
        }
        _ => {
            if points.is_some() || observations.is_some() || bin_edges.is_some() {
                return Err("points, observations, and bin_edges are only supported by scatter and histogram");
            }
            Ok(None)
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Domain {
    pub lo: f64,
    pub hi: f64,
}
impl Domain {
    pub fn new(values: impl Iterator<Item = f64>) -> Self {
        let (lo, hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), n| {
            (lo.min(n), hi.max(n))
        });
        if lo == hi {
            let pad = (lo.abs() * 0.1).max(1.0);
            Self {
                lo: lo - pad,
                hi: hi + pad,
            }
        } else {
            Self { lo, hi }
        }
    }
    pub fn unit(self, n: f64) -> f64 {
        ((n - self.lo) / (self.hi - self.lo)).clamp(0.0, 1.0)
    }
    pub fn at(self, unit: f64) -> f64 {
        self.lo + (self.hi - self.lo) * unit
    }
}

pub(crate) fn display(n: f64) -> String {
    if n == 0.0 {
        "0".into()
    } else if !(0.001..1e6).contains(&n.abs()) {
        format!("{n:.2e}")
    } else {
        format!("{n:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

pub(crate) fn safe_label(s: &str) -> String {
    s.chars().map(|c| {
        if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fffe}' | '\u{ffff}') { ' ' } else { c }
    }).collect()
}

impl Stats<'_> {
    pub(crate) fn domains(&self) -> (Domain, Domain) {
        match self {
            Self::Scatter(points) => (
                Domain::new(points.iter().map(|p| p.x)),
                Domain::new(points.iter().map(|p| p.y)),
            ),
            Self::Histogram { bins, .. } => (
                Domain {
                    lo: bins[0].left,
                    hi: bins[bins.len() - 1].right,
                },
                Domain {
                    lo: 0.0,
                    hi: bins.iter().map(|b| b.height).fold(0.0, f64::max),
                },
            ),
        }
    }

    pub(crate) fn y_axis<'a>(&self, y_label: Option<&'a str>) -> Option<&'a str> {
        y_label.or(match self {
            Self::Histogram { density: true, .. } => Some("Count density"),
            Self::Histogram { density: false, .. } => Some("Count"),
            _ => None,
        })
    }

    pub(crate) fn rows(&self) -> Vec<[String; 3]> {
        match self {
            Self::Scatter(points) => points
                .iter()
                .map(|p| {
                    [
                        p.label.as_deref().map(safe_label).unwrap_or_default(),
                        p.x.to_string(),
                        p.y.to_string(),
                    ]
                })
                .collect(),
            Self::Histogram { bins, .. } => bins
                .iter()
                .map(|b| [b.interval(), b.count.to_string(), b.height.to_string()])
                .collect(),
        }
    }

    pub(crate) fn headers(&self) -> [&str; 3] {
        match self {
            Self::Scatter(_) => ["Label", "X", "Y"],
            Self::Histogram { density: true, .. } => ["Bin", "Count", "Count density"],
            Self::Histogram { density: false, .. } => ["Bin", "Count", "Bar height"],
        }
    }

    pub(crate) fn svg(
        &self,
        width: f64,
        height: u32,
        fill: &str,
        x_label: Option<&str>,
        y_label: Option<&str>,
    ) -> String {
        use crate::render::esc;
        use std::fmt::Write as _;

        let (x, y) = self.domains();
        let height = f64::from(height.max(96));
        let (left, right, top, bottom) = (72.0, width - 24.0, 22.0, height - 45.0);
        let px = |v| left + x.unit(v) * (right - left);
        let py = |v| bottom - y.unit(v) * (bottom - top);
        let mut out = format!(
            r#"<svg viewBox="0 0 {width} {height}" preserveAspectRatio="xMidYMid meet" class="c-chart-svg">"#
        );
        if let Some(y) = self.y_axis(y_label) {
            let _ = write!(
                out,
                r#"<text x="{left}" y="14" class="c-chart-axis">{}</text>"#,
                esc(y)
            );
        }
        for i in 0..=4 {
            let t = i as f64 / 4.0;
            let gx = left + t * (right - left);
            let gy = bottom - t * (bottom - top);
            let _ = write!(
                out,
                r#"<line x1="{left}" y1="{gy:.2}" x2="{right}" y2="{gy:.2}" class="c-chart-grid"/><text x="{}" y="{:.2}" class="c-chart-axis c-chart-axis-y">{}</text>"#,
                left - 8.0,
                gy + 4.0,
                display(y.at(t))
            );
            let _ = write!(
                out,
                r#"<text x="{gx:.2}" y="{}" class="c-chart-axis c-chart-axis-x">{}</text>"#,
                bottom + 17.0,
                display(x.at(t))
            );
        }
        if let Some(x) = x_label {
            let _ = write!(
                out,
                r#"<text x="{}" y="{}" class="c-chart-axis c-chart-axis-x">{}</text>"#,
                (left + right) / 2.0,
                bottom + 35.0,
                esc(x)
            );
        }
        match self {
            Self::Scatter(points) => {
                for p in *points {
                    let label = p.label.as_deref().map(safe_label).unwrap_or_default();
                    let tip = format!("{label} ({}, {})", p.x, p.y);
                    let _ = write!(
                        out,
                        r#"<circle cx="{:.2}" cy="{:.2}" r="4" fill="{fill}" class="c-chart-dot c-chart-scatter-point"><title>{}</title></circle>"#,
                        px(p.x),
                        py(p.y),
                        esc(tip.trim_start())
                    );
                }
            }
            Self::Histogram { bins, density } => {
                for b in bins {
                    let tip = if *density {
                        format!(
                            "{}: {} observations, density {}",
                            b.interval(),
                            b.count,
                            b.height
                        )
                    } else {
                        format!("{}: {} observations", b.interval(), b.count)
                    };
                    let x0 = px(b.left);
                    let y0 = py(b.height);
                    let _ = write!(
                        out,
                        r##"<rect x="{x0:.2}" y="{y0:.2}" width="{:.2}" height="{:.2}" fill="{fill}" stroke="#fff" stroke-width="0.7" class="c-chart-hist-bin"><title>{}</title></rect>"##,
                        px(b.right) - x0,
                        bottom - y0,
                        esc(&tip)
                    );
                }
            }
        }
        out.push_str("</svg>");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_inclusion_and_density() {
        let input = Input {
            points: &None,
            observations: &Some(vec![0.0, 1.5, 2.0, 3.0, 5.0]),
            bin_edges: &Some(vec![0.0, 2.0, 5.0]),
        };
        let Some(Stats::Histogram { bins, density }) =
            prepare(ChartKind::Histogram, input, false).unwrap()
        else {
            panic!("expected histogram")
        };
        assert!(density);
        assert_eq!(bins.iter().map(|b| b.count).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(
            bins.iter().map(|b| b.height).collect::<Vec<_>>(),
            [1.0, 1.0]
        );
        assert_eq!(bins[0].interval(), "[0, 2)");
        assert_eq!(bins[1].interval(), "[2, 5]");
    }
}
