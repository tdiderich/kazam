---
name: kazam-viz
description: Choose and render a Kazam chart or diagram for a user's data, including inline terminal charts, standalone SVG, and visual components in a Kazam page.
---

# Choose and render a Kazam visualization

1. Run `kazam viz --list --json` and use the installed binary's inventory to choose by the user's question. See the [visualization catalog](../../../docs/components/visualizations.yaml) for details. Do not assume a page component has CLI exports if the inventory does not list it.
2. Run `kazam viz --example KIND` for exact standalone YAML with real sample data. Smoke test it with `kazam viz --example KIND | kazam viz - --width 44`. Replace the sample data with the user's real data; preserve the component type, units, required fields and meaning. Never silently swap in a different kind or fabricate missing values.
3. Render the same YAML with `kazam viz FILE --width 60` for inline terminal text or `kazam viz FILE --format svg > chart.svg` for a standalone image. Use `--ascii` if Unicode isn't reliable. For a page, embed the component under `components:`, validate and build; select by `--chart N` among charts or `--component N` among all supported visual components. A sequence also needs a page component with its target and highlight IDs.
4. Check that the title, labels and key data survived. Return the requested output, not only the source YAML. If the binary lacks the commands or the output isn't supported, say so rather than claiming to have rendered it.

For an AGL workflow whose result is a compact comparison, reference
`kazam_terminal_bar` in the reporting state's `evaluate(...)`. Compiled
skills include an illustrative text chart the agent can reproduce with real
data. Treat `kazam viz` as optional, not as a required tool.
