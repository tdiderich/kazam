# Changelog

All notable changes to kazam are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versioning
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.34.0] - 2026-12-18

### Added
- AGL `requires:` entries take alternatives and globs: `requires: mcp__*linear*__list_issues | mcp__*linear*__ListIssues`. `|` means any one of them satisfies the entry, `*` matches any run of characters, case is ignored. MCP tool names change with the plugin version (`list_issues` against `ListIssues`) and with the server prefix (`mcp__plugin_linear_linear__`, `mcp__claude_ai_Linear__`), so a spec can keep a hard preflight check without pinning one spelling. `kazam agl validate` matches each `call()`/`map()` against the patterns for `undeclared-tool-dependency` and `unused-tool-dependency`; compiled skills list alternatives one by one in `allowed-tools:` and a subagent's `tools:`, and preflight reads "one of".

Specs with no `|` or `*` in `requires:` compile to the same output as before.

## [1.33.0] - 2026-12-17

### Added
- AGL typed effects: `writes(obj)` / `reads(obj)` on a state, and a shared model in fragments (`system NAME { store a }`, `tool NAME writes OBJ`). `kazam agl validate` matches invariants on them by dotted prefix, so a Bash state or an oddly named tool is checked like any other, and `deny: write(x)` with no clause is now enforced on declared effects. `validate --coverage` lists the states each invariant applies to and every call with no declared effect.
- AGL `phase NAME { ... }` blocks inside `flow`, and `status: live | deprecated` in the spec header (`kazam agl load` skips deprecated specs).
- `kazam agl flow --format mermaid` for one spec and `kazam agl flow --landscape [dir]` across a folder: fan edges and the systems each spec writes to.
- `kazam agl drift <skills-dir>`: compares compiled skills against `~/.kazam/agl/specs` and reports `no-spec`, `deprecated`, `stale`, `broken` or `ok`.

### Changed
- `kazam agl validate` no longer warns `unused-tool-dependency` for a tool that a spec the flow fans out to lists in its own `requires:`. A parent carries those so preflight fails before its first write.

Specs that use none of this compile to the same output as before.

## [1.32.0] - 2026-11-04

### Added
- `call_log` component: a customer's call history as one bordered card per call, newest first (sorted by `date`). Each card is a head row (date, title, optional `summary`) that opens that call's agenda and notes; one open at a time. `limit` (default 5) caps the cards shown, with "Show N more" for the rest. Cards get `call-<date>` ids and `#call-<date>` opens one on load. No items renders "No calls yet." Every card and body stays in the DOM (closed ones `hidden`) with `data-call-log*` hooks, so an exporter can expand it all. Static and React renderers match.

## [1.31.0] - 2026-10-14

### Added
- `tier_summary` component: one card per health tier with a swatch, big count, optional share bar (8.4 stays 8.4%) and detail line. Tiers with `accounts` open a panel listing each account's ARR and renewal date, soonest first, with an "in N days" note under 90 days. `?tier=<label>` opens a tier on load. Static and React renderers match.
- `journey_track` component: one account's journey with main stages on a line, temporary stages as detour arcs, a pulsing current marker, and a touchpoint band. Dated mode is linear in time; leave a date out and it spaces evenly in list order. Colliding labels drop to extra rows (a second pass covers half-width columns). Optional `history` adds a Details view (newest-first log for dense cadence calls) behind a Timeline | Details switcher styled like venn's; `default_view` picks the first view. In dated mode it adds rough time cues: time in each stage, "N so far" on the current marker, an end tick ("Renews in 32d", `end_label` to rename), relative times in Details, and styled date tooltips on hover and focus.
- `health_breakdown` component: one card per health dimension with a tier swatch, mono tier name, optional value and the rule behind it.
- `next_steps` component: to-do cards with due dates and status. With `accounts` it renders one expandable row per account ("N open · N overdue" or "nothing due"), sorted overdue first, then soonest due (`order: as_written` to opt out); `?account=<id>` opens a row and `owners` adds filter chips with `?owner=<name>`.
- `tier_summary` cards lead the share row with the tier's dollars (`value`, with `share_label` as a small unit) and the share on the right; the accounts panel shows the tier total and each account's `share`.
- HUD components only emit http(s), mailto, tel, anchor and path links (validate rejects other schemes), keep panels readable without JS and in print, give unnamed instances unique ids, and namespace URL params by component `id`.
- `tier_summary` tiers without a `color` take accent shades by position (solid, 62%, 32%, hollow). `health_breakdown` and `next_steps` take the same shades through `shade: 1-4`.

### Security
- Bump `rustls` to 0.23.46 for RUSTSEC-2026-0346, -0347, -0348 and -0349.

## [1.30.1] - 2026-09-28

### Changed
- `ctx research` expands strong hits with their git co-change partners: files that changed in the same commits as a top hit (last 1,500 non-merge commits, bulk commits of 13+ files skipped) get a share of its score. The graph is cached in `.kazam/ctx/cochange.json` per HEAD.
- `ctx research` ranks test, spec, fixture, and story files at 0.35x, since they match task words well but rarely hold the change.
- `ctx research` drops URLs, HTML tags, markdown heading markers, co-author/sign-off trailers, and PR numbers from the query before ranking.

Measured on 90 real multi-file commits (commit message as the task, changed files as ground truth, co-change built only from older history): right file in the top 4 went 83% -> 90% (kazam), 50% -> 53% (maze-apps), 53% -> 70% (atlas_universe); MRR 0.40 -> 0.58 on atlas_universe. p50 latency 62 ms / 109 ms / 512 ms. Harness: `scripts/ctx-measure/research_eval.py` in the kazam-curata workspace.

## [1.30.0] - 2026-09-28

### Added
- `kazam ctx brief-hook`: automatic research briefs. As a UserPromptSubmit hook it runs `ctx research` on the prompt and injects the top files (description + matching outline lines, ~470 tokens) as `additionalContext`, so the agent starts from the index with no extra turn. The gate errs toward silence: notifications, slash commands, compaction summaries, prompts under 6 typed words, and writing tasks never fire; pasted blocks and shell output are stripped before ranking; prompts without code-shaped words need a much stronger match; the same brief isn't repeated within a session. Replayed over 1,685 real prompts from 30 days of sessions it fires on 17%.
- `kazam ctx brief-hook --agent`: as a PreToolUse hook on the Agent tool it appends a wider brief (up to 6 files) to the subagent's prompt via `updatedInput`. Subagents never see the workspace rules, so this is how explore subagents start from the index.
- Every brief is logged to `.kazam/ctx/briefs.log` (session, kind, files, top score) so its hit rate can be measured against session transcripts. `--dry-run` prints the gate decision and writes nothing.
- `ctx hooks install` registers both hooks. `KAZAM_BRIEF=0` turns them off.

### Changed
- `ctx research` stems terms (`writes`/`write`, `hooks`/`hook`), so inflected questions match symbol names.

## [1.29.3] - 2026-09-28

### Fixed
- `ctx refresh` missed an edit that kept the file's size and landed within the same timestamp tick as the previous scan ("racily clean", the case git's stat cache guards against). The size+mtime fast path now only applies to files whose mtime is at least 2 s older than the previous scan; anything newer is rehashed.
- `ctx enrich` no longer hangs forever on a wedged model server. Each completion has a 180 s deadline and the backend probe 5 s; after 3 consecutive failures the run stops instead of spending its whole `--max` budget on timeouts. Seen live: two overlapping runs against a single-threaded `mlx_lm.server` left one request waiting 10 hours and blocked every run behind it.

## [1.29.2] - 2026-09-28

### Fixed
- `ctx scan` / `ctx refresh` include nested repositories that the parent repo gitignores (a common "each subrepo has its own history" layout). 1.29.1's git-aware listing dropped them, so a workspace root holding several repos indexed only its own few files.

## [1.29.1] - 2026-09-27

### Changed
- `ctx enrich` describes source and docs by default: code, markdown, YAML/TOML config, SQL, Terraform, protobuf, plus `Dockerfile`, `Makefile`, `package.json`, `tsconfig.json`. Tests, fixtures, snapshots, migrations, build/dist/generated/vendored output, data JSON, `.pyi`/`.d.ts` stubs, lockfiles, and maps are indexed and outlined but get no model pass. `--all` restores describing every text file. Across 30 local repos this halved the queue (24,397 to 12,111 files).
- `ctx enrich` queues most-read files first, then files changed in the last 90 days, then the rest, so the index gets useful fastest on large repos.
- `ctx scan` / `ctx refresh` list files with `git ls-files -co --exclude-standard` inside a git repo: tracked plus untracked-but-not-ignored, so gitignored build output and caches stay out of the anatomy. Nested repositories are listed the same way. Outside git it walks the tree as before.

## [1.29.0] - 2026-09-27

### Added
- `kazam ctx refresh`: content-hash anatomy. Every file gets a truncated sha256 (size+mtime fast path skips re-reading unchanged files), so same-size edits, deletes, and renames are detected exactly; a rename keeps the file's description and read history. Each diff is appended to `.kazam/ctx/changes.log`. Files also get a deterministic outline (`L<line> <kind> <name>` per symbol or heading, regex per language).
- `kazam ctx research "<task>"`: BM25 over path, description, and outline; prints a token-budgeted brief of the most relevant files with the matching outline lines and any open bugs, so agents Read cited line ranges instead of grepping. `--json`, `--k`, `--budget`.
- `kazam ctx enrich`: whole-file descriptions from a local model over any OpenAI-compatible chat endpoint (default `mlx_lm.server` on `127.0.0.1:8765`). Cached globally by content hash in `~/.kazam/cache/enrich/`, so renames and worktrees reuse them. Agent-written descriptions (`ctx describe`) are never replaced. `--max` caps model calls per run, `--background` detaches at low priority, a lock keeps runs from overlapping, and a missing endpoint is a silent no-op.
- Anatomy entries carry `sha`, `size`, `mtime_ms`, `outline`, and `desc_source` (heuristic / agent / model). All optional; existing stores load unchanged.

### Changed
- The SessionStart hook runs `ctx refresh` (writes the anatomy) instead of a read-only drift check, starts `ctx enrich --background` (`KAZAM_ENRICH=0` disables it), reports renames, and prints ready tasks as one line each (top 5) instead of the full JSON with notes (~1.8k tokens down to ~170). Re-run `kazam ctx hooks install` to pick it up.
- Workspace rules add "Step 0: `kazam ctx research`" ahead of reading the anatomy summary. In an A/B on 6 lookup tasks (Sonnet), the rules nudge alone cut turns 19% and input tokens 15%.
- `scan --check` compares content hashes when both sides have one, instead of token counts.

### Fixed
- `scan --check` drained `ctx/reads.log` without saving, so read counts were lost on every SessionStart and Stop drift check.
- `ctx scan` indexed nothing when the project root's own directory name starts with `.`.

## [1.28.1] - 2026-09-22

### Fixed
- AGL invariants accept `deny: ACTION(TARGET) without evaluate(NAME)` again (a write pinned behind an evaluate step, not a human gate) and a bare `deny: ACTION(TARGET)` (this skill never does it). Both forms appear in specs compiled by earlier releases; the parser had tightened to `without gate(...)` only, so those specs stopped compiling. The validator warns when the named evaluate never appears in the flow.
- Template resolution tries the hyphenated spelling of an underscore identifier, so `evaluate(draft vs customer_visibility_rules)` finds `~/.kazam/agl/templates/customer-visibility-rules.md`. Identifiers can't carry hyphens, and compiled skills from earlier releases relied on this.

## [1.28.0] - 2026-09-22

### Added
- `kazam agl skill --target claude` writes `allowed-tools:` in the SKILL.md frontmatter, set to the spec's `requires:` list verbatim, the same way the `--isolated` subagent file writes `tools:`. Plugin repos that require a tool declaration on every skill now accept compiled AGL skills without a hand edit; the Preflight section stays as the runtime check. Specs with no `requires:` get no line at all.

## [1.27.1] - 2026-09-14

### Fixed
- `table.summary` in the React renderer (`kazam sdk emit-react`) now implements the documented `TableSummary { group_by, colors }` shape: rows are counted per distinct value of the `group_by` column and drawn as one colored dot and bar segment per value, matching the HTML renderer and the component reference. The emitted code previously cast `summary` to an array of `{label, value}` dots, so a page authored to the docs passed `kazam validate` and then threw `TypeError: s.reduce is not a function` at render, blanking the page.
- The React table renderer ignores a `summary` that is not a `{ group_by }` object (an array, a string, an object without `group_by`) and renders the plain table instead of crashing. `columns` and `rows` that are not arrays are treated as empty.

### Added
- `schema/examples/table.yaml` (the documented table example) now uses `summary`, so downstream render tests cover it.
- Emitter test `react_field_casts_match_schema_kinds`: every `kind: object` field must be read as an object and every `kind: list` field as an array in the emitted React renderer. Doc/renderer shape drift now fails `cargo test`.

### Changed
- Dependencies: ureq 2 -> 3 (HTTP call sites moved behind `src/http.rs`), sha2 0.10 -> 0.11, rustls 0.23.45 (RUSTSEC-2026-0285), actions/checkout 7 and actions/deploy-pages 5.0.1 in CI.

## [1.27.0] - 2026-09-09

### Added
- `grid` component: explicit-placement CSS grid. Children carry 1-based `col`/`row` plus `colspan`/`rowspan`; omit them to auto-flow. Cells size from the container. Validation errors on overlapping cells, out-of-bounds placement, and grids nested more than 3 deep.
- `box` component: bordered panel with `title`, uppercase right-aligned `tag`, markdown `body`, and optional nested `components`. `color` (SemColor) or `hex` override, `border: solid | dashed`. Needs a body or at least one child.
- `connector` component: a grid cell holding a line with an arrowhead, `direction: down | right`, optional `label` drawn over the line, `color`/`hex`.
- `kazam export pdf <page.yaml> [-o out.pdf] [--chrome <path>]`: builds the page's site to a temp dir and prints it with headless Chrome using the same `@media print` rules as the browser Download PDF button. Auto-detects Chrome on macOS/Linux, or set `KAZAM_CHROME`.
- `print_flow: letter` for `shell: standard`: portrait US letter, one top-level section per page, top-aligned document flow. Nested sections render as headings within the page.
- `depth: flat | soft | lifted` theme axis (site-wide in `kazam.yaml`, per-page override, `kazam theme css --depth`). Panels (card, stat, callout, box, code, table, and friends) get a layered surface tint and low shadow at `soft` (the new default); `lifted` adds an accent top edge and hover lift. Switchable CSS emits `[data-depth="…"]` selectors. Print and `.export-root` always render flat.
- Entrance motion: every component accepts `animate: none | fade_up | fade_in | slide_left | slide_right | stagger` (a styling field like `scale`, not in the component schema). Pages opt in with `motion: true`; the static build adds an IntersectionObserver reveal script and `body.kz-motion`, the React renderer takes `page.motion` or a `motion` prop (for presentation mode). Disabled under `prefers-reduced-motion`, in print, and in `.export-root`.
- `sequence` component: a guided walkthrough strip. `target` names a component `id`; each step lists `highlight` ids to bring forward (everything else with an `id` inside the target dims, containers of a highlighted element stay clear) and a markdown `note`. Prev/next buttons, arrow keys or `[` `]`, Escape / Show all to clear. Validation errors when `target` or any `highlight` id is not an explicit `id:` on the page. Hidden in print and export.
- Shape rules: `schema/components.json` gains a `guidance` block per component (use when, avoid when, a curated example, and declarative rules like `nodes > 6 && !all(nodes, row)`). `kazam validate` and `kazam build` evaluate them on every page and report them as **warnings** that never change exit status. Sites add their own under `shape_rules:` in `kazam.yaml`. Expression language in `src/shape.rs`.
- `ValidationError.severity` (`"error"` | `"warning"`). Only errors fail `kazam validate`/`build`; `--pretty` shows both. Emitted TS type updated.
- `kazam sdk emit-agents` now prints use-when/avoid-when notes, a curated known-good example (from `schema/examples/`) instead of placeholder values, and the shape rules for each guided component.
- `kazam sdk emit-mcp`: JSON bundle of MCP tool descriptions, a server-instructions section, and per-component guidance slices, generated from the schema so hosts stop hand-writing them.
- `validate --file` now finds the nearest `kazam.yaml` above the file for site-level rules.
- Shape expressions gain `sum(path)`; pipeline rules now budget stacked stage height (about 48px per stage plus 42px per capability) so a three-stage pipeline at the default height warns before it clips. Guidance slices and instructions carry the page skeleton (`title`/`shell`/`components`).
- `sdk emit-mcp` also describes `read_component` and `write_component`, the curata tools for editing one component by id.
- Example page `examples/kb/demo/maze-code-analysis.yaml` reproducing a two-page customer PDF with the new primitives.

### Changed
- The `CardGrid`/`SelectableGrid` connector enum is now `CardConnector` in the schema (values unchanged: `none | dots_line | arrow`). YAML authored as `connector: arrow` is unaffected.
- `valid_hex_color` moved from the chart renderer into `types` and is shared by `graph`, `box`, and `connector`.

### Security
- Markdown bodies no longer pass raw HTML through. `pulldown-cmark` `Html`/`InlineHtml` events are downgraded to escaped text in both the static renderer and `kazam open`, so `<script>` or `onerror=` in a body shows literally instead of running.
- `sdk emit-react`: removed the optional `renderMarkdown` prop and its `dangerouslySetInnerHTML` branch. No shipped host used it; the built-in `renderBlock` path (React-escaped) is now the only markdown renderer.

### Fixed
- `sdk emit-react`: the built-in markdown tokenizer now renders `_text_` as emphasis (word-boundary only, so `snake_case` survives). Previously only `*text*` worked and underscores showed literally in curata.
- Skill and pack markdown collection now recurses into `columns`, not only `section`, so installable markdown inside a column is picked up.
- Print: `columns` no longer jump to a fresh page when they would fit; in letter flow they lay out as table cells, which Chrome paginates correctly.

## [1.26.0] - 2026-08-31

### Added
- `sdk emit-react`: shared `fitLabel(label, budgetPx, fontSize)` helper - estimates rendered width and end-ellipsizes SVG chart labels to a pixel budget; truncated labels carry the full text in a native `<title>` tooltip.

### Changed
- `chart` (bar, horizontal): labels moved onto their own line above a full-width bar - the fixed 80px gutter is gone, so long names no longer overflow the viewBox and bars use the full width.
- `chart` (bar, vertical): x-labels auto-tilt -30deg when the longest label is wider than its slot, end-ellipsized past ~150px.
- `chart` (timeseries): x-labels thinned to at most ~8 (every step-th point plus the last), each ellipsized to its slot so neighbors cannot collide.
- `sankey`: node labels ellipsized to the side-margin / column-gap budget.
- `radar`: axis labels ellipsized to the distance-to-edge budget.

## [1.25.0] - 2026-08-30

### Added
- `sdk emit-react`: every component root now carries `data-kz-path` and `data-kz-type`, every element that displays a content field carries `data-kz-field` (component-relative path like `stats[3].value`), markdown/code blocks carry `data-kz-block`, and list containers carry `data-kz-list`. Editors can map rendered elements back to page data without text matching. Renderers that reorder or filter (event_timeline, priority_queue, tree) keep the authored index.
- Schema fields declare a `kind` (`text | markdown | code | number | layout | enum | id | url | bool | list | object`) in `schema/components.json`; `sdk emit-schema` emits it and `kind_of` infers it for fields that omit it.
- `sdk emit-react` exports `KZ_SCHEMA` (authoring-ordered components, types, enums with kinds) plus `kzResolveField`, `kzEmptyItem`, `kzElemType`, `kzTitle`, and `newEditorComponent` for host editors.
- Tests fail the build when a content field lacks a `data-kz-field` tag or a list-shaped component lacks `data-kz-list`.

### Changed
- `ComponentFieldEditor` is now schema-driven at runtime: labeled fields in authoring order, enum selects for all schema enums, typed list items as collapsible cards with schema-derived add, table rows as a grid, nested components unchanged. Field order in the schema file is preserved everywhere (typescript, agents reference, editor); it was alphabetical before.

## [1.24.0] - 2026-08-28

### Added
- `venn`: view toggle (top-right icon pair) between the SVG diagram and a
  matrix table - sets as rows and columns, totals parsed from `NAME (count)`
  labels on the green diagonal, pairwise overlaps in yellow, a teal `All 3`
  row for the triple overlap. Hidden for single-set diagrams.
- `venn.default_view: venn | table` picks the initial view (`defaultView` is
  accepted as an alias). Defaults to `venn`.
- `venn` labels auto-fit: font shrinks from 13px toward 9px and breaks at
  word boundaries into up to three lines (`INSPECTOR` over `(8,726)`) when a
  label would overflow its crescent; overlap labels word-wrap to the
  intersection width. Anything still too wide at 9px is squeezed with
  `textLength` rather than escaping its region.

### Fixed
- `venn` rendered small: the SVG viewBox now hugs the circles' bounding box
  instead of a fixed 580x410 canvas, so the diagram fills its column (capped
  at ~1.85px per unit so a single circle doesn't balloon). Set labels sit in
  the middle of their uncovered crescent instead of brushing the outer edge;
  pairwise labels in a 3-set diagram sit in the middle of their lune.

### Changed
- `kazam validate`: `venn` now accepts a single set (renders one circle),
  rejects more than 3 sets, and flags overlap indices that point past
  `sets[]`. Previously it required at least 2 sets.

## [1.22.3] - 2026-08-24

### Added
- `scale: Option<f32>` on all Component variants. Previously only chart-family
  types (Chart, Sankey, Radar, Quadrant, Architecture, Pipeline, Graph) accepted
  scale; now any component can be wrapped in a centered scale container via
  `scale: 0.7` in YAML. CSS selector broadened from `.c-chart-scale > .c-chart`
  to `.c-chart-scale > *`.

### Changed
- Hub masthead: removed sticky positioning, background blur, and z-index.
  The masthead now sits inline with transparent background, matching the
  settings tab style.

## [1.22.2] - 2026-08-24

### Fixed
- `kazam open` edit mode: cursor now aligns with visible text. The
  transparent textarea overlay was misaligned due to missing
  `-webkit-appearance: none`, independent scroll containers on the pre
  and textarea, and a relative `line-height` that browsers rounded
  differently between element types.
- `kazam open` edit mode: copy/paste works normally. Auto-copy on mouseup
  no longer fires in edit mode (was overwriting the clipboard on every
  text selection), and native Cmd+C/V operates on the textarea directly.

### Changed
- `kazam open` edit mode: syntax highlighting now runs client-side via
  `requestAnimationFrame` instead of round-tripping each keystroke to
  the server. Typing is immediate; the 400ms debounced POST to
  `/api/content` still persists edits to the server buffer for agents.

## [1.22.1] - 2026-08-21

### Fixed
- Switchable theme CSS now emits an opaque `--surface` panel token for
  floating chrome (modals, overlays, pickers). Downstream apps styled panels
  with `var(--surface)`, which was previously undefined and fell back to
  transparent, letting page content bleed through. The value derives from the
  bg luminance: dark grounds get a ~4% lift toward white, light grounds get
  pure white; the `[data-mode="light"]` override sets `#FFFFFF`.

## [1.22.0] - 2026-08-19

### Added
- **`kazam install <bare-name>`**: a pack name with no host resolves against
  a configured curata instance via `KAZAM_CURATA_URL` (same env-var-fallback
  pattern as `KAZAM_CURATA_API_KEY`, just for the instance rather than its
  credential). Every fully-qualified form still works unchanged; a bare name
  without `KAZAM_CURATA_URL` set refuses with the exact env var to set.
- **`kazam packs list`**: enumerates installable pack pages from the
  configured curata instance, using whatever generic page-listing call the
  instance exposes (`list_pages`, mirroring `read_page`'s two-transport
  fetch: REST shim first, then streamable-HTTP MCP). Filters to pages that
  self-report as packs (a `pack` or `template` field on the listing entry)
  when the listing carries that signal; when it doesn't, every listed page
  is shown instead, with a printed note - `kazam install <slug>` still
  refuses any page without a `pack:` marker either way.
- **`kazam install --as-skill`**: a page carrying a top-level `skill:` block
  installs into `.claude/skills/<slug>/SKILL.md` (YAML frontmatter +
  markdown body) instead of the CLAUDE.md/.cursorrules rules targets.
  `skill.trigger` becomes the frontmatter `description:`; `skill.requires`
  renders as an informational "## Requires" section. Mutually exclusive
  with `--cli`. `kazam check` now also scans `.claude/skills/*/SKILL.md`
  for drift and tags each installed pack `[skill]` or `[rules]` so the two
  install modes are distinguishable in the report.

## [1.21.0] - 2026-08-07

### Added
- **`publish: "<path>"`**: optional spec-level field declaring where `kazam
  agl skill`/`kazam agl load` write this spec's compiled skill by default,
  a directory, absolute or `~`-expanded. Lets a spec that's meant to be
  distributed into a specific repo (a plugin's own `skills/` folder, say)
  declare that once instead of remembering `-o` every time. An explicit
  CLI `-o`/`--out` still wins, `publish:` is only the spec's own declared
  default when the caller doesn't say otherwise. `kazam agl load` honors
  each spec's `publish:` independently in the same batch run, everything
  else still lands under `--scope`.
- **`graph` tiered/grid layout**: `GraphNode` gained optional `row` and
  `column`. Setting `row` on any node switches the whole diagram from
  topological auto-layout into an explicit grid, so a node in row 2 lines
  up directly under its row 1 counterpart instead of being centered
  independently, which is what makes a dashed edge between them read as a
  straight drop. `graph` also gained `row_labels`, an optional per-row
  heading rendered with a dashed rule above the tier. Existing `graph`
  pages are unaffected: this only activates when a node sets `row`.
- **`graph` node text wrapping**: node label/detail text now wraps inside
  the box instead of overflowing into neighboring nodes, and the box
  grows to fit the wrapped line count when no explicit `height` is set.
- **`graph` node `hex`**: optional exact color (`#RGB`, `#RRGGBB`, or
  `#RRGGBBAA`) on a node, validated against a strict allowlist since it
  lands in an unescaped SVG attribute. Wins over `color` when set and
  valid; an invalid value falls back to `color` rather than breaking the
  render.
- **`graph` node `status`**: optional `TimelineStatus` (`completed`,
  `active`, or `upcoming`, the default). Renders a small progress badge
  in the box's top-right corner, a check for completed, a play-triangle
  for active, nothing for upcoming. Deliberately independent of
  `color`/`hex`: a node's role (what kind of thing it is) and its
  progress (whether it's done) are two different signals, and overloading
  one color channel with both is what made an earlier dimmed-box idea
  read as ambiguous.

## [1.20.0] - 2026-08-06

### Added
- **`fan(SpecName, iterable)`**: one primitive for both bounded composition
  and bounded looping. Runs another named spec once per item of `iterable`
  (a collection variable already in scope), or `fan(SpecName, "5")` with a
  quoted count instead, run it up to that many rounds when there's no
  pre-existing set, just a cap. `validator::has_gate_protected_writes`
  treats any spec containing a `fan()` as gate-protected unconditionally
  (conservative on purpose, it never resolves the fanned spec to check its
  own gates), so a spec that fans always refuses `kazam agl load
  --isolated` and always runs inline, keeping the real human present for
  every round's gates. `kazam agl load` warns, doesn't fail, when a
  `fan()` target has no matching `~/.kazam/agl/specs/<name>.agl`.
- **`watch(CONDITION)`**: a new action for polling an external condition
  (a build finishing, a CI check going green) rather than waiting on a
  human. Not a `gate()` variant, a distinct primitive - the executor stops
  and reports if the condition text names a time bound and it's exceeded,
  rather than waiting indefinitely.

## [1.19.0] - 2026-08-06

### Added
- **`~/.kazam/agl/templates/<name>.md`**: real markdown, not new grammar.
  `<!--spec-->` marks the boilerplate shape, `<!--samples-->` marks known
  good examples, no marker at all means the whole file is the shape. A
  state's existing `evaluate(...)` free text just names one directly (like
  `evaluate(activity_summary_draft vs activity-summary)`); `kazam agl
  skill`/`load` resolve every distinct word across a spec's `evaluate(...)`
  expressions against real files in that directory
  (`skill::referenced_template_names`), and embed each match's content,
  split on the `<!--samples-->` marker, into a `## Templates` section,
  same treatment as `## Preflight`/`## Cache`.

## [1.18.0] - 2026-08-06

### Added
- **Named `cache { field: type, ... }` blocks**: a spec can declare zero or
  more, inline for its own use or pulled in via `import` from a shared
  fragment (so every spec importing that fragment shares the same cache).
  A block's name is its file identity: `~/.kazam/agl/cache/<name>.jsonl`,
  deliberately outside the compiled skill entirely, so `kazam agl load`
  regenerating the skill can never lose cached data. Two blocks landing on
  the same name with different fields is a hard error at resolution time.
  The compiled skill gets a `## Cache` section per block: file path,
  schema, and the check-before-resolve / append-after-resolve convention.
- **`kazam agl cache-migrate <path> [--name <block>]`**: brings an existing
  cache file's lines up to a block's current declared fields. Adds a
  type-appropriate default for any field a line predates (empty string,
  `0`, `false`, `[]`); never touches fields already present or reorders
  lines. `--name` is required only when a spec declares more than one
  cache block.

## [1.17.0] - 2026-08-06

### Changed
- **`kazam agl load` is inline by default, not subagent-dispatch**: found
  live, running a converted workflow for real: a subagent has no way to
  verify a relayed "approved" came from an actual human rather than the
  orchestrating agent's own paraphrase, since it's isolated from the
  conversation the human is actually in. The compiled `.claude/skills/<name>.md`
  now embeds the whole graph (primer, preflight, flow, resolved source) and
  runs directly in whatever session invokes it, so a `gate(...)` checks
  approval against the real human already there. `--isolated` compiles the
  old tool-scoped subagent + thin dispatcher pair instead, for specs that
  genuinely want isolation (a harder tool boundary, background/parallel
  runs) - and refuses any spec with a write an invariant protects with a
  gate (new `validator::has_gate_protected_writes`), rather than silently
  compiling something whose approval check can't mean anything once
  isolated.

## [1.16.0] - 2026-08-06

### Added
- **`.agl` string-literal `call()`/`map()` args**: an argument can now be a
  quoted string literal (`call(Bash, customer, "https://...")`), not only a
  bare-ident variable reference. Comments are lexer trivia and never reach
  the AST, so config data like a real endpoint had nowhere else to live -
  literal args round-trip correctly through `render_agl_source`, unlike a
  comment.
- **`skill: <name>`**: optional spec-level field naming the compiled
  skill/subagent, defaulting to the kebab-cased graph name when absent.
- **Tool-scoped subagents**: `kazam agl skill` (and `load`, below) can now
  compile a `.claude/agents/<skill>.md` subagent whose `tools:` is exactly
  `requires:`, verbatim - the harness enforces the boundary the Preflight
  section describes, instead of relying on the model to self-police it.
  A matching thin `.claude/skills/<skill>.md` only dispatches to that
  subagent via the Agent tool, so the graph never runs inline wherever the
  skill got invoked with some other, broader toolset.
- **`kazam agl load [--out <dir>]`**: batch-compiles every spec under
  `~/.kazam/agl/specs/` into both files for a project. Claude Code only
  for now - Cursor/Codex need a shared-file merge scheme this doesn't
  build. A spec that fails to parse/resolve/validate is skipped with its
  error printed, not aborting the whole batch.

### Fixed
- **AGL lexer rejected hyphens in idents**: real MCP tool identifiers
  (`mcp__technical-success-hub__write_page`) are kebab-cased server names,
  but `is_ident_char` only allowed alphanumeric/`_`/`.`. Fixed without
  breaking a no-space `next->TERMINATE(...)` arrow, which would otherwise
  have its `-` absorbed by a naive fix.
- **Invariant-soundness check missed real write verbs**: `WRITE_SYNONYMS`
  only had `write/update/set/create/delete/remove/modify`. Linear's real
  tools are `save_issue`/`save_customer_need`, HubSpot's MCP tool is the
  generic `manage_crm_objects` - neither matched, so the core "write
  reachable without gate" guarantee silently never fired for either.
  Added `save/manage/sync/publish/insert/upsert/patch/put/post`.

## [1.15.0] - 2026-08-06

### Added
- **`.agl` shared invariant fragments (`import`)**: a spec can declare
  `import "path.agl"` lines before the `spec` keyword to pull in an
  `invariant { ... }` block from a fragment file, resolved relative to the
  importing file first, then against `~/.kazam/agl/shared/<path>`. Fragments
  can nest imports; a cycle is a hard parse-time error. This kills the copy
  paste drift where the same rule (like "any write to a CRM needs human
  approval") had to be hand duplicated into every spec that needed it.
- **`.agl` `requires:` declaration and tool-dependency checks**: a spec can
  declare `requires: Server.method, ...` after `out:`. `kazam agl validate`
  cross checks it against every `call()`/`map()` in the flow, warning on a
  flow action not covered (`undeclared-tool-dependency`) or a declared tool
  never called (`unused-tool-dependency`).
- **`kazam agl skill <path> --target <claude|cursor|codex>`**: compiles a
  validated, import resolved spec into a portable skill document, one of
  a static primer teaching an LLM how to read AGL cold, a preflight section
  generated from `requires:` (confirm every tool is available, abort before
  executing any state if one is missing, instead of failing mid-graph),
  a run-order note, an ASCII flow diagram, and the resolved spec in native
  `.agl` syntax. Claude gets `SKILL.md`-shaped YAML frontmatter; Cursor and
  Codex get the same body unwrapped or under a heading.
- **`kazam agl flow <path>`**: prints the same ASCII flow diagram on its
  own, a plain "what does this actually do" read of a spec's states,
  actions, and transitions, with branches fanned out under the state that
  owns them.
- **`kazam agl validate --tools <manifest.json>`**: opt-in, name-existence
  only check of every `call()`/`map()` function against a hand-maintained
  flat list of dotted tool names. Not schema validation, deliberately thin.
- **`~/.kazam/agl/{specs,shared}` hub convention**: a bare spec name with no
  `/` and no `.agl` extension resolves against `~/.kazam/agl/specs/<name>.agl`
  in `validate`, `export`, `flow`, and `skill`.

## [1.14.0] - 2026-08-06

### Added
- **`kazam agl`, Agent Graph Language parser, validator, and prompt compiler**:
  a new dense DSL (`.agl`) that turns a task into a static directed graph with
  mandatory invariants, so an LLM agent runs inside deterministic execution
  boundaries instead of free-form natural-language instructions. `kazam agl
  validate <file>` parses the spec and runs a static graph analyzer:
  unreachable states, dangling/undefined transitions, non-terminating cycles,
  branch integrity, and invariant soundness (e.g. a `write` action reachable
  without first passing its required `gate`), with human-readable or `--json`
  output. `kazam agl export <file>` compiles a validated spec into a
  token-dense `<agent_spec>` system-prompt block ready for injection into an
  agent runtime.

## [1.13.2] - 2026-08-07

### Fixed
- **`kz-XXXX` IDs (tasks, bugs, corrections) had a real collision risk**: only 4
  hex digits (65,536 values), so 100 IDs already carried roughly a 7%
  birthday-paradox chance of a duplicate. Widened to 6 hex digits (~16.7M
  values). Found because the ID uniqueness test was intermittently failing in
  CI, not flaky, an actual collision.

## [1.13.1] - 2026-08-07

### Fixed
- **`event_timeline` rendered events in authored order, not most-recent-first**: a
  changelog/activity-feed component with no ordering enforcement anywhere in the
  pipeline, so an author (including an agent writing via MCP) could trivially get
  it backwards, and one live TS Hub page did. Both the static Rust renderer
  (`render/components.rs`) and the generated React renderer (`sdk.rs`'s
  `emit-react` output) now sort by `date` descending before rendering, stable so
  same-date entries keep their authored relative order.

## [1.13.0] - 2026-08-06

### Changed
- **Rebrand**: "Beautiful sites from simple YAML" to "Local infrastructure for
  coding agents: context, visibility, durable execution", across the clap
  `about`, `Cargo.toml`'s `description`, and README's H1. The old tagline
  predated the agent-workspace pivot and drifted from what the tool
  actually does; the new one names the three real pillars: Anatomy for
  speed, Board/Dev for visibility, and durable state (tasks, cache, and
  eventually AGL's gated graphs) for reliability, all running as one local
  binary with no cloud dependency.

## [1.12.0] - 2026-08-06

### Added
- **`kazam cli-reference`**: generates the CLI command reference straight
  from `--help` metadata (a recursive walk over the `clap::Command` tree,
  no new dependency). No flags prints to stdout, `--write` patches the
  block between `<!-- CLI_REFERENCE:START -->` / `<!-- CLI_REFERENCE:END -->`
  in README.md in place, `--check` compares without writing and exits 1 on
  drift. CI runs `--check` on every push so README can't silently drift
  from the real CLI surface.
- Filled in every previously-undocumented positional arg and flag surfaced
  by the first `cli-reference` run, across `main.rs`, `track/mod.rs`, and
  `ctx/mod.rs`.

## [1.11.0] - 2026-08-03

### Added
- **priority_queue Done section**: items with `status: completed` are separated
  into a collapsible "Done" group at the bottom of the queue, collapsed by
  default. Active items stay in their normal urgency/horizon/owner groups without
  completed items mixed in.

### Fixed
- **`kazam open` frontmatter handling**: markdown files with YAML frontmatter
  no longer render the frontmatter as body text. The frontmatter block is shown
  as muted inline metadata above the content, separated by a thin rule.

## [1.10.0] - 2026-07-28

### Added
- **`kazam open` can write to disk**: a Save button and Cmd+S (Ctrl+S) commit the
  edit buffer to the file, and `POST /api/save` does the same for agents. Saving
  is explicit on purpose, since autosaving every keystroke would churn the file
  and fire agent hooks repeatedly. Writes go through a temp file and a rename so
  a crash cannot leave the file truncated, and a save is refused while a conflict
  is unresolved rather than clobbering whatever changed on disk.

### Changed
- **The watcher ignores kazam's own writes**: after a save the new text is adopted
  as the disk state, so the resulting filesystem event no longer bumps the version
  and reloads the page for no reason.

## [1.9.0] - 2026-07-28

### Added
- **`kazam open <path>`**: opens a single `.md`, `.yaml`, `.yml`, or `.json` file
  in the browser with live reload. Rendered markdown or line-numbered syntax
  highlighting, a View/Edit/Copy toolbar, and selection auto-copy. Edits are held
  in memory and exposed over `GET /api/content`, so an agent can read what you
  typed without the file being saved first. `POST /api/content` writes the buffer,
  `GET /api/rendered` returns the rendered HTML, and `GET /api/status` reports
  `dirty`, `conflict`, `valid`, and `error`. Unsupported extensions are rejected
  with the list of supported ones; invalid YAML or JSON is reported, not blocked,
  since text is transiently invalid while you type. Defaults to port 3002.
- **`kazam show <path>`**: pretty-prints the same three formats in the terminal
  with ANSI colors. Headings and lists for markdown, line numbers and per-token
  coloring for YAML and JSON. JSON is reformatted when it parses.

### Changed
- **Port selection**: `kazam board` and `kazam open` try the requested port, then
  fall back to an OS-assigned free port. Previously `board` walked the next ten
  ports in sequence, which could land on a port another tool had reserved.
- **Shutdown**: Ctrl+C on `kazam board` and `kazam open` now exits cleanly and
  releases the port instead of leaving the socket bound.

### Fixed
- **JSON syntax highlighting dropped delimiters**: `take_while` consumed the
  character that ended a `true`, `false`, or `null` token, so every trailing
  comma after those values was swallowed. The keyword arms are now peek-driven.
- **Board server boilerplate**: port binding, browser launch, response helpers,
  and the shutdown handler moved to a shared `server` module instead of living
  in `board.rs`.
- **`kazam show` dimmed YAML list scalars**: list items were routed through the
  map-value colorizer, which expects a `": "` prefix, so they fell through to the
  catch-all branch. `- 42` is now yellow like `count: 42` already was.
- **`docs/workspace.yaml` named the wrong board port**: it said `localhost:3000`
  while the default is 3001.

## [1.8.0] - 2026-07-22

### Added
- **User-level install scope**: `kazam install` now defaults to a user-level
  install (`~/.claude`), so a personal guardrail pack applies across every
  project. `--repo` pins the install to the current project instead, and an
  explicit `--dir` still implies repo scope. When neither flag is given and the
  session is interactive, install prompts for the scope. User scope writes the
  `claude` target (`~/.claude/CLAUDE.md`) and its hooks; other rules targets
  have no shared user home, so they warn and are skipped under `--user`.
- **Pack hook `mode: word`**: `block_on_match` gains word-boundary matching
  alongside the default `substring`. A `word` pattern only matches when the
  characters on either side are non-word, so `foster` blocks the standalone
  word but not `fostering`. (regex mode is still rejected at validate time.)
- **Pack hook `field:`**: `block_on_match` can scope its scan to a single
  `tool_input` field instead of the whole serialized input. Makes MCP-tool
  guards precise, like `field: text` to scan only a Slack message body.

### Changed
- **Hook config moved out of `.kazam/` to `.claude/kazam-packs/`** (repo scope)
  or `~/.claude/kazam-packs/` (user scope), and the runner command registered in
  `settings.json` now carries an absolute `--config` path. Hooks resolve their
  config no matter what directory the harness runs the command from. Fixes a bug
  where a hook installed at a repo root failed when the session ran from a
  subdirectory. Pre-existing installs keep working via an upward-walk fallback
  and re-point on the next install.

### Docs
- Clarified that a hook's `on.tool` is a verbatim harness matcher: MCP tool
  names and prefixes (`mcp__...`) work, not only `Write` or `Edit`.

### Docs
- Clarified that a hook's `on.tool` is a verbatim harness matcher: MCP tool
  names and prefixes (`mcp__...`) work, not only `Write` or `Edit`.

## [1.7.0] - 2026-07-22

The packs buildout. `kazam install` grows from a rules-only writer into a full
config installer with drift detection, cross-tool output, and safe declarative
hooks, plus anonymous install of public packs.

### Added
- **`kazam check`**: drift detection. Scans installed packs across all target
  files, re-fetches each source, and reports which have drifted from their
  curata page. The compared hash is computed locally (sha256 of the fetched
  YAML), so a compromised instance cannot report a false "fresh".
- **Cross-tool targets**: `agents` (AGENTS.md, the 30+-tool standard) plus
  `windsurf`, `copilot`, `gemini`, `aider`, on top of `claude`/`cursor`. New
  `--cli` flag overrides a pack's declared targets at install time.
- **Declarative hooks**: packs can carry deny/inject/review guardrail config
  (never executable code). `install --allow-hooks` writes the config and
  registers the trusted `kazam pack-hook` runner in `.claude/settings.json`.
  The runner has no network or arbitrary-write capability, so a hostile pack
  can at worst block the user's own tool calls or inject visible text.
- **Public anonymous install**: `kazam install <instance>/p/<org>/<slug>`
  fetches a public pack over the unauthenticated raw route, no key needed.
- Prompt-injection heuristic warns when compiled pack rules contain suspicious
  phrases before they land in CLAUDE.md.

### Security
- The URL-derived pack slug is now validated (`^[A-Za-z0-9_-]+$`) before it
  flows into file paths or the settings.json hook command, closing a command
  injection. Plaintext-http pack URLs to non-local hosts are refused so the API
  key never travels in cleartext.

## [1.6.0] - 2026-07-22

The packs release. kazam gains `kazam install` and the `pack:` page marker, so a
curata page can be compiled straight into a repo's AI tool config files.

### Added
- **AI tool packs**: `kazam install <instance-url>/pages/<slug>` fetches a pack
  page from a curata instance and compiles its markdown components into managed
  blocks in `CLAUDE.md` and `.cursorrules`. Fetches via the curata REST shim
  (`POST /api/mcp`) with a streamable-HTTP fallback (`/api/mcp/stream`); API key
  via `--api-key` or `KAZAM_CURATA_API_KEY`.
- **`pack:` page marker**: a new top-level Page field (`pack.targets: [claude, cursor]`)
  marks a page as an installable pack. `kazam validate` now checks pack pages
  have at least one non-empty markdown component and only known target values.
- Install safety: pages without a `pack:` marker are refused (`--force` overrides),
  and pages with unfilled `{{variables}}` never install. Managed blocks are
  idempotent, carry a source + content-hash header, and coexist one-per-pack.

## [1.5.0] - 2026-05-07

The annotation release. kazam gains a sidecar annotation system, annotation-aware
agent refresh, hardened HTTP MCP transport, Notion ingestion, a full audit command,
and wishes-as-recipes. This is the bridge release for curata.

### Added
- **Sidecar annotations** - human context stored as individual YAML files in
  `.kazam/annotations/<page-slug>/`. CLI: `kazam annotate <page> "text"`.
  MCP tools: `annotate_page`, `list_annotations`, `update_annotation`.
  14-day decay tracking with status lifecycle (pending → incorporated/ignored/stale).
  Build renders annotations inline with age indicators and status badges.
- **Annotation-aware refresh** - the deal-360 wish prompt reads annotations as
  highest-priority source. Conflict resolution: annotations override CRM/call data.
  Agent updates annotation status after each refresh cycle.
- **HTTP MCP hardening** - `--local` (127.0.0.1, default) / `--remote` (0.0.0.0)
  bind modes. `--remote` requires bearer token via `--token` or `KAZAM_MCP_TOKEN`
  env var. CORS includes Authorization header for remote agent access.
- **`kazam audit`** - site health audit covering freshness compliance, component
  validation, and annotation health. JSON output by default, `--pretty` for
  human-readable.
- **Notion ingest** - `kazam ingest notion` imports databases, pages, and child
  pages. `--all` discovers everything the integration can access. `--stats` for
  metadata-only staleness check. `--dry-run` preview.
- **Wishes-as-recipes** - wishes are now portable agent recipes in `wishes/`.
  Each has `wish.yaml`, `prompt.md`, optional `page.yaml` template and `script.py`.
  New wishes: `deal-360`, `debrief`, `audit-fix`, `freshness-notifier`, `hubspot-icp`,
  `linear-team-map`, `sources-map`, `notion-ingest`.
- **Freshness drift** - `kazam freshness drift` checks if source-of-truth files
  have changed since pages were last updated. `--repo PREFIX=LOCAL` for multi-repo.
- **Freshness notify** - `kazam freshness notify` generates a digest of stale
  pages grouped by owner for Slack/email distribution.
- **`role_map` component** - renders `roles:` from kazam.yaml as clickable
  jump-point cards. Roles gain an optional `href` field for navigation.
- **Health dashboard** - `kazam build` now generates `_health.html` with
  freshness stats (StatGrid, ProgressBar), overdue/due-soon tables, and
  ownership summary. Opt out with `--no-health`.
- **Template variables in prompts** - `kazam prompt show` expands `{{config}}`
  and other variables before output.

### Changed
- **MCP server** - 5 → 8 tools. Added `annotate_page`, `list_annotations`,
  `update_annotation` alongside existing `read_page`, `list_pages`, `search`,
  `get_config`, `write_page`.
- **Wishes architecture** - old monolithic wish modules (`wish/brief.rs`,
  `wish/deck.rs`, `wish/dashboard.rs`) replaced by portable recipe directory
  format in `wishes/`. `kazam wish list` discovers local + registry wishes.
  `kazam wish init <name>` scaffolds from registry.
- **Search scoring overhaul** - word-boundary detection, tiered field bonuses
  (title +10, search_terms +8, headings +5, description +3), match context
  snippets shown in results instead of default description.
- **Freshness-aware search ranking** - overdue pages penalized (-3), expired
  pages penalized (-5). New `freshness_status` field in search.json.
- **`kazam init`** - now creates `.kazam/annotations/` alongside track, ctx,
  and hooks directories.

### Fixed
- **Tree collapse** - toggle JS now loads for all trees with children, not
  only those with filter toggles. Fixes non-functional chevrons on plain
  trees like org charts.

## [1.3.1] - 2026-05-01

### Changed
- **Anatomy format: YAML → TSV** - agent-facing anatomy files
  (`anatomy.tsv`, `anatomy/<dir>.tsv`) now use tab-separated values
  instead of YAML. ~60–80% fewer tokens per read. The internal flat
  store (`anatomy.flat.yaml`) remains YAML for the board and tooling.
  Descriptions are sanitized (tabs replaced with double spaces).
  Old YAML anatomy files are cleaned up automatically on scan.
- **Dropped `last_scanned` from anatomy output** - agents never used it;
  removing it cuts per-entry size further.
- **Removed dead layered anatomy structs** - `AnatomySummary`,
  `DirEntry`, `DirAnatomy` types deleted since TSV replaced YAML
  serialization for the agent-facing layer.
- **Updated benchmarks** - re-ran with Sonnet 4.6, identical prompts,
  git worktrees. Results: 44–46% cheaper, 41–59% faster, 81–94% fewer
  input tokens per turn across 4 real codebases.

### Added
- **Benchmark harness** - `benchmarks/run.sh` and `benchmarks/run-all.sh`
  automate A/B comparisons (kazam vs vanilla) using `claude -p` with
  JSON output. Test definitions in `benchmarks/tests/`.

### Fixed
- **Hook format matching** - `retain` logic now matches both nested and
  legacy flat hook formats (from 1.3.0 fix on this branch).

### Docs
- **Nav restructured** - Home → Get Started → Workspace → Sites (Site
  Guide, Themes, Deploy) → Recipes → Components. Workspace promoted to
  top-level nav item.
- **Landing page rewritten** - workspace-first hero, three pillars
  (tokens, tracking, visibility), updated benchmark stats, condensed
  site-gen section, dual quickstart callouts.
- **Get Started rewritten** - dual-path tabs (workspace vs sites) with
  next-up callouts to deep-dive pages.
- **Site Guide** - `about.yaml` retitled from "Full Tour", workspace
  callout removed (workspace has its own page).
- **Workspace docs polished** - added corrections, consolidation, and
  rules-override sections. Anatomy examples updated to TSV format.
- **README updated** - tighter site-gen section, new workspace features
  (corrections, consolidation, rules-override), updated benchmarks.

## [1.3.0] - 2026-04-30

kazam is no longer just a static site generator. This release adds a
full agent workspace - codebase indexing, task tracking, a visual board,
and invisible hooks that wire it all into Claude Code. The positioning
shifts: kazam is the tool your coding agent didn't know it needed.

### Added
- **`kazam workspace init`** - one command to set up an agent workspace
  in any repo. Scans the codebase, writes a two-tier anatomy index,
  installs agent hooks, and writes workspace rules. `--agent claude`
  registers Claude Code hooks in `.claude/settings.json`.
  `--skunkworks` auto-creates tasks from TODOs and known patterns.
- **Two-tier anatomy** - `kazam ctx scan` produces a compact summary
  (`anatomy.yaml` - root files + top-level directory rollups) and
  per-directory detail files (`anatomy/<dir>.yaml`). Even 5,800-file
  repos compress to a ~68-line summary even with thousands of files. Agents read the summary first,
  drill into the directory they need - no `find`, no `grep`, no wasted
  turns. Path-aware descriptions infer file roles from directory
  conventions (routes/, models/, lib/, etc.).
- **Task tracking** - `kazam track add|claim|close|block|ready|list`.
  Tasks live in `.kazam/track/tasks.yaml`, survive session restarts and
  context compaction. `ready --json` returns unblocked tasks sorted by
  priority - the entry point for any session start or context recovery.
- **`kazam board`** - themed, auto-refreshing local dashboard showing
  task status, codebase anatomy, and activity log. Built with kazam's
  own rendering engine. Auto-refreshes on any `.kazam/*.yaml` change.
- **Agent hooks** - three Claude Code hooks installed by
  `workspace init`: session-start (surfaces drift + ready tasks),
  post-write (logs file modifications), session-stop (rescans anatomy).
  Silent when nothing is actionable.
- **Workspace rules** - `.claude/rules/kazam-workspace.md` teaches the
  agent to use anatomy-first navigation, structured task tracking, and
  commit-triggered task closing. Suppresses built-in TaskCreate/TaskUpdate
  in favor of kazam's tracking.
- **Settings merge** - `workspace init` appends kazam hook entries to
  existing `.claude/settings.json` arrays instead of replacing them.
  Deduplicates by description prefix on re-init.
- **Context enrichment** - `kazam ctx describe`, `kazam ctx learn`,
  `kazam ctx bug` for agents to record what they discover during work.

### Changed
- README rewritten - workspace-first positioning, benchmark results,
  dual quickstart (workspace + static sites).
- `Cargo.toml` description and keywords reflect the dual identity.

## [1.2.2] - 2026-04-28

Three new components plus a small set of polish fixes that surfaced
during a real-data review against a live customer page.

### Added
- **`event_timeline`** - vertical event history with optional Major/All
  filter toggle. Per-event date, severity (`major | minor | info`),
  optional source chip, and external link. When a `summary` is provided
  the event collapses behind a native `<details>` toggle (no JS for
  expand/collapse). Filter toggle is a tiny class-swap script.
- **`tree`** - recursive nested status tree. Each node has a label,
  optional inline note, and per-node status (`default | completed |
  active | blocked | upcoming`). Status drives glyph + color. Optional
  filter toggle with three modes:
  - `all` - everything visible
  - `incomplete` - hides completed nodes (a completed branch correctly
    hides its descendants)
  - `blocked` - shows only blocked nodes plus their ancestor chain;
    server walks the tree and marks ancestors with
    `data-has-blocked-descendant` so the path-to-root keeps context.
- **`venn`** - two- or three-set venn diagram, native inline SVG. Per-set
  color flows through the `SemColor` enum; optional `overlaps[].sets`
  (length 2 or 3) place intersection labels. For pairwise overlaps in a
  3-set venn the label is pushed away from the un-included set's center
  so it lands in the actual lune, not piled up at the centroid.

### Fixed
- **Callout body now inherits markdown styling.** Bullets inside a
  `callout` were rendering flush left, mashed against the colored
  border. The body wrapper is now dual-classed `c-callout-body
  c-markdown` so list padding, code styles, and paragraph margins
  propagate from the existing `.c-markdown` rules.
- **`divider` had `margin: 0`.** Sat flush against neighboring section
  headers with zero breathing room. Bumped to `margin: 32px 0` for both
  labeled and unlabeled variants.

## [1.2.1] - 2026-04-27

A patch release that exists almost entirely so the v1.2 launch carousel
could be built with kazam itself. The punchline writes itself.

### Added
- **`print_flow: square` for `shell: deck` pages** - one slide per
  8.5in × 8.5in page, content vertically centered, no letterbox. Built
  for LinkedIn document carousels and other near-square viewports where
  the existing 4:3 landscape mode shrinks each slide into wasted space.
  Set it in the deck's frontmatter, print to PDF, drag the file into a
  LinkedIn "Add a document" post - no other tweaks required.

### Fixed
- **Deck slides no longer top-anchor when printed.** The deck shell's
  fit-to-screen JS sets `transform: scale(k)` with `transform-origin:
  top center` to keep oversized content from overflowing on screen.
  That transform persisted into print mode, leaving content stuck in
  the upper third of every printed page. Print CSS now resets the
  transform with `!important` so flex centering inside `.deck-inner`
  actually works against the print page. Affects all print modes
  (`slides`, `continuous`, and the new `square`).

## [1.2.0] - 2026-04-25

Second wish drop in the 8-week series - `kazam wish brief` - plus a
shared MCP-aware yolo posture across every wish, and an href-resolution
fix that aligns the renderer with HTML/Markdown semantics.

### Added
- `kazam wish brief` - generates a short, print-optimized `shell: document`
  artifact for a meeting, incident, vendor sync, 1:1, or exec readout.
  Same three-mode shape as `wish deck`: guided (scaffold `wish-brief/`
  + `questions.md` + `reference/`, drop context, rerun to grant),
  `--yolo [topic]` (skip the workspace; agent grounds the brief in MCP
  data and writes the YAML), portable (`--stdout` / `--dry-run`). The
  brief shape is meta block → one-line goal → context → agenda or
  timeline → talking points → optional risks → action items.
- MCP guidance shared across every wish's `--yolo` prompt. When the
  topic is the user's own world (a real meeting, a recent incident, a
  deal, a teammate), agents with MCP access (Google Calendar, Gmail,
  Slack, Linear, Granola, HubSpot, Attention, etc.) are invited to
  gather real context. Public/external topics ("the history of TLS",
  "a deck about coffee") never trigger MCP. Wired into both `wish deck`
  and `wish brief`.
- **MCP-first rule for `wish brief --yolo`** - for any topic that names a
  person, company, meeting, deal, ticket, channel, or incident, the
  agent's first actions are MCP lookups (HubSpot → Calendar → Granola →
  Linear → Slack → Attention). Every concrete claim in the brief -
  attendee names, dates, deal amounts, prior-call counts - must trace
  to a tool result. When a tool returns nothing, the brief writes
  `TBD - confirm before sending` instead of fabricating. Briefs are
  artifacts the user walks into real meetings carrying; invented
  specifics are a hard failure, not a creative liberty.
- `docs/examples/brief.yaml` - worked partner-renewal-sync brief, used
  as the in-workspace `reference/example-brief.yaml` and as a use-case
  example linked from the docs site.

### Changed
- **Href resolution** now follows standard HTML/Markdown semantics. Bare
  names (`content.html`, `assets/og.svg`) are page-relative and pass
  through to the browser; leading-`/` paths (`/index.html`,
  `/components/grids.html`) are site-root and the renderer prepends the
  depth base for subpath-deployment portability. Previously bare names
  were silently rewritten as site-root, which broke sibling links from
  any nested directory (e.g. the components index card's "Open →"
  buttons routed to `/kazam/content.html` instead of
  `/kazam/components/content.html`). The link analyzer already used the
  HTML/Markdown convention; the renderer now matches it.
- `docs/wishes.yaml` - `kazam wish brief` flipped from `planned` to
  `shipped` and now links to its rendered example.
- `docs/index.yaml` - the meeting-agendas use-case card surfaces both
  the agenda and brief examples.

### Fixed
- Docs `Content components` page no longer advertises a `kbd` section in
  its subtitle - `kbd` lives on the Indicators page. The component
  count badge on the index card is now `7`.
- Docs `kazam.yaml` nav, favicon, and og_image switched to `/`-prefixed
  site-root paths so they remain portable from any page depth.

## [1.0.1] - 2026-04-22

Patch release - three bug fixes reported post-launch.

### Added
- Table cells linkify `[text](url)` syntax. Scheme-allowlisted
  (`http://`, `https://`, `mailto:`, and relative paths - `/`, `#`,
  `./`, `../`); anything else (`javascript:` etc.) passes through as
  literal escaped text. Intentionally narrow - cells grow links only,
  not bold/italic/code.

### Fixed
- `kazam build --release` no longer injects the `/__kazam_version__`
  hot-reload poller. Static hosts (S3/CloudFront, Firebase, Tailscale
  Serve, `python3 -m http.server`, etc.) no longer see a 404 flood on
  every open tab. `kazam dev` still injects the poller as before.
- `shell: standard` PDF exports now print edge-to-edge on dark themes.
  The white outer frame Chromium painted into the page margin is gone:
  a new `@page standard-page { margin: 0 }` lets the theme background
  reach the sheet, with `.main-content { padding: 0.5in }` inside
  `@media print` restoring reader margins inside the page. `shell: deck`
  and `shell: document` print paths unchanged.

## [1.0.0] - 2026-04-21

The launch release. Earlier `0.x` versions were pre-launch iteration;
`1.0.0` is the first line we commit to. Everything shipped in the `0.x`
series is carried forward; the notes below cover only the delta since
`0.4.0`.

### Added
- Anchor `id:` on `section` and `header` components - auto-slugs from
  `heading` / `title` by default (lowercase, hyphens, punctuation +
  emoji stripped) so `/guide.html#outcomes` links work out of the box.
  Explicit `id:` overrides the slug for stable anchors that survive
  copy edits. Collisions within a page dedupe with `-2`, `-3`, etc.
  Scroll-offset CSS clears the sticky site bar so deep-links don't
  land with the heading hidden behind it.
- Build-time link report - every `kazam build` now walks the page graph
  and surfaces **orphan pages** (built but unreachable from `index.html`
  or the `nav:`) and **broken internal links** (`.html` hrefs that don't
  match any built page). Silent on clean builds. When anything surfaces,
  the build prints a grouped summary and writes `_site/links.md` so an
  agent can consume the list directly. `kazam dev` and
  `kazam build --allow-orphans` silence the orphan check (useful for
  draft pages); broken links always surface. `unlisted: true` on a page
  excludes it from the orphan check.
- `freshness:` page metadata - declare last-updated date, review cadence,
  owner, and sources-of-truth pointers per page. kazam computes status
  at build time (zero runtime JS) and injects a banner at the top of
  stale pages: **yellow** when the review comes due within 7 days,
  **red** when it's already overdue. Every build also prints a grouped
  summary of every stale page (silent when everything is fresh), sorted
  most-urgent-first. Use `KAZAM_TODAY=YYYY-MM-DD` for deterministic
  builds. Full docs at `/freshness`. Example:
  ```yaml
  freshness:
    updated: 2026-01-15
    review_every: 90d
    owner: owner@example.com
    sources_of_truth:
      - https://notion.so/abc123
      - label: "#ts-hub"
        href: https://company.slack.com/archives/C012345
  ```
- `logo:` field on `kazam.yaml` site config - replaces the text `name:`
  treatment in the site bar with an `<img>`. Accepts both shorthand
  (`logo: assets/logo.svg`) and expanded object form
  (`logo: { src, height, alt }`). Rendered height is capped at the
  site-bar content height so a tall logo never pushes the bar taller;
  width flows from aspect ratio and caps at 240px so a wide wordmark
  doesn't crush the nav. `src` routes through the depth-aware path
  rewriter, so absolute `/…` paths pass through verbatim and relative
  paths resolve from any subfolder page. Absent → falls back cleanly
  to the text-name treatment (no layout regression).
- `AGENTS.md` bug-filing + feature-request protocols. When an agent
  reproduces a bug or has a kazam-shaped feature idea, the guide now
  tells it to check `gh auth`, dedup against existing issues/PRs
  (including closed ones - a closed bug may mean the fix shipped in a
  newer version), then file with a consistent template. Feature
  requests also include a scope-check step ("does this fit kazam?")
  before filing, so wontfix noise stays down.

### Fixed
- Every component that emits an `href` now routes through the canonical
  `resolve_href` helper, honoring the verbatim-prefix rule documented
  in `AGENTS.md` (`/`, `http://`, `https://`, `#`, `mailto:`, `tel:`
  pass through untouched). Previously only the site nav followed this;
  `button_group`, `card_grid` (card href + links), `breadcrumb`,
  `empty_state`, `callout` links, and markdown link destinations all
  stripped leading `/` and emitted relative paths that 404'd from
  pages at depth ≥ 1.
- `kazam dev` now walks forward to the next free port when the
  requested one is in use (matches Vite / Next.js / Parcel UX) instead
  of failing to bind. Prints a one-line warning when it falls back:
  `⚠ port 3000 is in use - serving on 3001 instead`.
- `kazam dev` no longer rebuilds itself in an infinite loop when `out`
  is relative. The watcher canonicalizes `out` up front and also
  ignores any nested `_site` in the watched tree.
- `kazam build` skips nested `_site` directories. Running from a
  parent dir that contains previously-built sub-sites no longer
  recursively ingests those outputs as source.
- `kazam wish` auto-creates a minimal `kazam.yaml` in the current
  directory if one is missing, so the flow works in any fresh empty
  directory without forcing the user to hand-write site config first.

## [0.4.0] - 2026-04-20

### Added
- `kazam wish <name>` - scaffolds a `wish-<name>/` workspace with structured
  prompts (`questions.md`), usage hints (`README.md`), and a version-matched
  schema + worked example (`reference/`). Fill in what you know, drop real
  context (docs, notes, transcripts, PDFs) into the workspace, then run the
  same command again to grant: kazam shells out to the first agent it finds
  on `$PATH` (Claude, Gemini, Codex, OpenCode) with the workspace as CWD.
  The agent reads everything with its own file tools and writes a populated
  YAML. kazam itself does no file parsing. First wish: `kazam wish deck` -
  a ~7-slide deck for any topic (QBR, launch review, pitch, retrospective,
  etc.). Flags: `--agent` (force a specific CLI), `--yolo [topic]` (skip
  the workspace, let the agent invent everything), `--dry-run` (print the
  grant prompt), `--stdout` (portable wish markdown spec), `--out`
  (override output path).
- `/wishes` docs page with the scaffold→grant flow, agent-applications
  panel, and 8-week roadmap.
- Deck shell typography + layout pass - non-cover slides vertically
  center their content, inner width widened 900 → 1100px, every content
  primitive steps one type tier up on `shell: deck` so slides read as
  slides, not doc pages. Mobile scales down proportionally.
- Mobile responsiveness pass across the whole theme: stat grids, callout
  columns, before/after, tab buttons, tables, code blocks, and the deck
  shell all adapt to phone (≤640px) and tablet (≤768px) viewports.
- Social/SEO meta: `<meta name="description">`, full Open Graph and
  Twitter-card tags, and `<link rel="canonical">` on every page.
- Automatic `sitemap.xml` and `robots.txt` generation when a site's
  `url:` is configured.
- New `description:`, `url:`, and `og_image:` fields on site config.
- Site-wide Open Graph image (`docs/assets/og.svg`).
- `API reference` example page (`docs/examples/api.html`), demonstrating
  a Scalar-style endpoint doc composed entirely from existing components.
- Dedicated `About` and `How it works` pages; landing slimmed to
  manifesto + 30-second demo + three link cards.

### Fixed
- `before_after` component now renders inline markdown (`**bold**`,
  `` `code` ``) in its `before`/`after` fields instead of escaping them
  as literal characters.
- Build walker skips hidden entries (`.git`, `.DS_Store`) at any depth.
- Deck PDF export: cover slides now vertically center on landscape pages
  instead of hugging the top. New `print_flow: continuous` page option
  flows slides as one portrait document with thin separators between them,
  for sharing as a readable artifact rather than a presentation.
- Chart component renders inline SVG for pie, bar (vertical / horizontal /
  stacked), and timeseries (single + multi-series) - themed, zero runtime
  JS, stackable inside decks/grids/callouts.

## [0.3.0] - 2026-04-18

Renamed from `finro` to `kazam`. No functional changes. Existing
`cargo install --git` users pick up the rename via GitHub's repository
redirect; binary name is now `kazam` (was `finro`).
