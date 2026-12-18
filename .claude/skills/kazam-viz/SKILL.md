---
name: kazam-viz
description: Choose and render a Kazam chart or diagram for a user's data, including inline terminal charts, standalone SVG, and visual components in a Kazam page.
---

# Choose and render a Kazam visualization

1. Match what the user wants to show to the capability table in [Visualization catalog](../../../docs/components/visualizations.yaml). Use a bar for category comparisons, a timeseries for a trend, and a pie for nonnegative parts of one whole, scatter for numeric pairs, and a histogram for a numeric distribution. Check the catalog for flows, overlaps, hierarchies, and other diagrams.
2. Write one Kazam YAML component. Follow the matching page in `examples/charts/`. Use the same file for terminal and SVG, and embed the same component within `components:` for a page. Do not silently switch chart types or substitute a made-up kind.
3. Run `kazam viz FILE --width 60` for inline terminal output, or `kazam viz FILE --format svg > chart.svg` for an SVG file. Use `--ascii` when Unicode is unreliable and `--chart N` to pick among charts or `--component N` to pick among charts and diagrams in a page. For a page, validate and build the site directory.
4. Open or read the output and verify that the chosen data, title and labels came through. Use one renderer for unsupported output only if the user accepts it; otherwise explain the limit. If Kazam is not installed or its version has no `viz` command, do not claim an output was rendered.
