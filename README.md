# kazam

**A local workspace for coding agents that survives the chat.**

Find the right files, track what’s next, and hand off work without starting over. Use the same Rust CLI to turn a repeatable job into an agent skill or build a knowledge site your team can keep current.

## What you can do

- **[Find your way around a repo](#start-in-an-existing-repo).** Get a short, task-specific brief with relevant files and line numbers.
- **[Track work and pick it up later](#task-tracking).** See what’s ready or blocked, then pass decisions and next steps into a new session.
- **[Turn a repeatable job into an agent skill](#agent-graph-language-agl).** Validate a workflow, draw its steps, and compile it for an agent.
- **[Build a knowledge site your team can keep current](#build-a-knowledge-site).** Turn YAML into static pages with review dates, annotations, and optional [MCP access](#mcp-server).

## Install

```bash
# Homebrew (macOS / Linux)
brew install tdiderich/tap/kazam

# Cargo (any platform with Rust)
cargo install kazam

# Bleeding edge
cargo install --git https://github.com/tdiderich/kazam
```

## Start in an existing repo

Open a terminal at your repository root. This initializes Kazam’s context index and task tracker, and registers Claude Code hooks for the repo.

```bash
kazam workspace init --agent claude
kazam ctx research "Where is authentication handled?"
```

The brief points the agent to relevant files and line ranges. Try a question from your own repo, then run `kazam board` to see the local workspace in a browser.

### Anatomy - persistent codebase context

`kazam ctx refresh` builds a two-tier index:

- **Summary** (`.kazam/ctx/anatomy.tsv`) - root files + directory rollups with file counts, token estimates, and descriptions
- **Detail** (`.kazam/ctx/anatomy/<dir>.tsv`) - individual files per directory

Files are tracked by content hash, so edits, deletes, and renames are detected exactly (renames keep their descriptions), and each file carries a line-numbered outline. The SessionStart hook refreshes on every session; warm runs take tens of milliseconds.

`kazam ctx research "<task>"` turns the index into a token-budgeted brief: the files most likely relevant to the task, their descriptions, and the outline lines that match, so the agent Reads exact line ranges instead of spending turns on grep.

`kazam ctx enrich` fills in descriptions by having a local model read each whole file. It talks to any OpenAI-compatible endpoint (default `http://127.0.0.1:8765`, which is what `mlx_lm.server --model mlx-community/Qwen3-1.7B-4bit --port 8765` serves on Apple Silicon; llama.cpp or Ollama work too via `--endpoint`/`--model`). Results are cached globally by content hash in `~/.kazam/cache/enrich/`, so renames and every worktree reuse them. Descriptions written with `ctx describe` are never replaced. With no endpoint running it's a silent no-op; the SessionStart hook runs it in the background at low priority (`KAZAM_ENRICH=0` turns that off).

With hooks installed, briefs arrive on their own: `kazam ctx brief-hook` runs on each prompt and injects a short brief when the prompt looks like a code task with a strong index match, and on each subagent launch it appends one to the subagent's prompt (subagents never see the workspace rules). Briefs are logged to `.kazam/ctx/briefs.log` for measuring hit rate; `KAZAM_BRIEF=0` turns them off.

Agents read the brief or the summary, drill into what they need. No `find`. No `grep`. No wasted turns.

### Benchmarks

Tested with Sonnet 4.6, identical prompts, git worktrees - kazam-equipped vs vanilla Claude Code:

| Repo | Files | Task | Cost | Speed |
|---|---|---|---|---|
| Internal tools repo | 8,000+ | Add CLI flag + thread to SQL | **45% cheaper** | **41% faster** |
| Plugin repo | 126 | Add config field to skill | **44% cheaper** | **59% faster** |
| React/TS app | 89 | Add loading skeleton | **46% cheaper** | **47% faster** |
| Python service | 233 | Cross-cutting model change | **45% cheaper** | **44% faster** |

Input tokens per turn dropped 81-94% across the board.

### Task tracking

```bash
kazam track add "Fix the auth middleware" --priority 1
kazam track claim kz-a1b2 --name claude
kazam track close kz-a1b2 --reason "patched token validation"
kazam track ready --json    # unblocked tasks sorted by priority
```

Tasks live in `.kazam/track/tasks.yaml`. They survive session restarts, context compaction, and agent handoffs.

Save a next step before ending a session, then load it in the next one:

```bash
kazam save "Fixed token validation" --next "Add tests for expired tokens"
# In a new session in the same repo:
kazam load
```

### Board

```bash
kazam board
```

Auto-refreshing local dashboard - task status, codebase anatomy, activity log. Built with kazam's own rendering engine.

### Reading files: `open` and `show`

Agents can open a browser tab. They can't reach into your editor and put the right file in front of you.

```bash
kazam open notes.md        # browser: rendered, live-reloading, editable
kazam show config.yaml     # terminal: pretty-printed with syntax colors
```

Both take one file, `.md`, `.yaml`, or `.json`. Anything else is rejected by name.

`kazam open` serves a small API next to the page, which is the point: you type notes in the browser, the agent reads them over `GET /api/content` without you saving anything. `GET /api/status` reports whether you have unsaved edits, whether the file still parses, and the parse error if it doesn't.

Hit Save or Cmd+S to write the file. Nothing autosaves, because writing on every keystroke would churn the file and fire your agent hooks over and over.

Unsaved edits are never discarded. If the file changes on disk while your buffer is dirty, the page shows a conflict bar with **Keep mine** and **Load from disk** instead of reloading over your work, and Save is refused until you pick one.

### Show a chart in the terminal or export an SVG

Start with the installed CLI's inventory and a working YAML example:

```bash
kazam viz --list
kazam viz --list --json
kazam viz --example histogram | kazam viz - --width 44
kazam viz --example sankey | kazam viz - --format svg > flow.svg
```

Save this as `chart.yaml`:

```yaml
type: chart
kind: bar
title: Release readiness
orientation: horizontal
data:
  - { label: Ready, value: 7 }
  - { label: In review, value: 3 }
  - { label: Blocked, value: 1 }
```

```bash
kazam viz chart.yaml                         # visual chart in terminal scrollback
kazam viz chart.yaml --format svg > chart.svg # self-contained vector image
kazam viz report.yaml --chart 2              # second chart in a page
cat chart.yaml | kazam viz -                 # read the same YAML from stdin
kazam viz chart.yaml --width 40               # fit a narrow chat or terminal
kazam viz chart.yaml --ascii                  # for terminals without Unicode graphics
```

Use the same `type: chart` YAML in a Kazam page or on its own. Bar,
`timeseries`, pie, scatter, and histogram are supported. On a page,
`--chart N` selects by 1-based position among charts. Sankey, Venn, org charts,
architecture, pipeline, graph, radar, quadrant, and gauge also use their existing
component YAML. Pick a diagram or chart by 1-based position among supported page
components with `--component N`. The terminal uses a compact, scrollback-friendly
view rather than reproducing webpage interactivity.
See the [visualization catalog](https://tdiderich.github.io/kazam/components/visualizations.html)
to choose by task and the [chart reference](https://tdiderich.github.io/kazam/components/charts.html)
for input fields and examples.

## Agent Graph Language (`.agl`)

`.agl` turns a task into a static directed graph with mandatory approval gates, so an agent runs inside deterministic execution boundaries instead of free-form natural-language instructions.

```bash
# Parse + statically validate a spec: reachability, cycles, branch integrity,
# invariant soundness (a write reachable without its required gate)
kazam agl validate my-task.agl

# See the graph as a plain ASCII diagram - states, actions, transitions
kazam agl flow my-task.agl

# Cross-check requires: against every call()/map() in the flow, then compile
# to a portable skill (Claude/Cursor/Codex) with a preflight tool check and
# the same ASCII flow diagram baked in
mkdir -p .claude/skills
kazam agl skill my-task.agl --target claude --out .claude/skills/

# Compile straight to a natural-language system-prompt block instead
kazam agl export my-task.agl
```

For a copyable spec, target-specific output shapes, and built-in options, see the
[Kazam AGL authoring skill](.claude/skills/kazam-agl/SKILL.md).

To show an agent what its output should look like, reference a template in
an `evaluate(...)` state. The [weekly report example](examples/agl/weekly-report.agl)
embeds a terminal chart the agent can reproduce without running Kazam.
Use `kazam viz` for rendering only if the CLI is available.

Specs and shared fragments live under `~/.kazam/agl/{specs,shared}/` by convention - see `CONTRIBUTING.md` for the grammar (`import`, `requires:`) and the hub layout.

## Build a knowledge site

Kazam builds structured YAML into static HTML. Give pages an owner, a review cadence, and sources of truth. Use the freshness dashboard to see what needs review, and sidecar annotations to capture human corrections.

```bash
kazam init my-docs && cd my-docs
kazam dev .                              # live reload at localhost:3000
kazam prompt show add-page | claude -p   # agent creates a page
kazam validate .                         # check structure
kazam build . --out dist --release       # build static files for hosting
# later...
kazam prompt show refresh | claude -p    # agent refreshes stale pages
```

**[Docs + live examples](https://tdiderich.github.io/kazam/)** · **[Components](https://tdiderich.github.io/kazam/components/index.html)** · **[Themes](https://tdiderich.github.io/kazam/themes.html)** · **[Deploy recipes](https://tdiderich.github.io/kazam/deploy.html)**

## Annotations

Annotations are human context that data sources can't capture. They live as sidecar YAML files - not embedded in page content - so agents and humans can write them without collisions.

```bash
# Add an annotation from a call
kazam annotate add customers/acme.yaml "evaluating Wiz alongside us" \
  --section competitive --author tyler

# List annotations on a page
kazam mcp   # then: list_annotations { "page": "customers/acme.yaml" }

# Annotations render inline at build time with age indicators and status badges
kazam build .
```

Annotations feed into the refresh cycle. When an agent refreshes a page, it reads pending annotations first, incorporates what's relevant, and marks them as `incorporated`. The 14-day decay window ensures stale annotations surface for review.

**MCP tools:** `annotate_page`, `list_annotations`, `update_annotation` - available over stdio and HTTP. Enable `--allow-writes` to add or update annotations.

## MCP server

```bash
# Local - stdio transport for Claude Code, Cursor, etc.
kazam mcp

# Remote - HTTP transport with bearer token auth
kazam mcp --transport http --remote --token $KAZAM_MCP_TOKEN --port 8080
```

Kazam serves reads by default. Add `--allow-writes` only when the agent should write pages or change annotations.

8 tools: `read_page`, `list_pages`, `search`, `get_config`, `write_page`, `annotate_page`, `list_annotations`, `update_annotation`.

The `--local` flag (default) binds to 127.0.0.1. The `--remote` flag binds to 0.0.0.0 and requires a bearer token via `--token` or `KAZAM_MCP_TOKEN` env var.

## AI tool packs

Your org's private knowledge, compiled into every engineer's AI tools. `kazam install` pulls a pack page from your curata instance and writes managed blocks into CLAUDE.md / .cursorrules - drift-tracked against the source, so you know when local copies fall behind:

```bash
# Fetch a pack page and write CLAUDE.md + .cursorrules
kazam install curata.ai/pages/pack-maze-engineering-standards

# Private instances: pass a key, or set KAZAM_CURATA_API_KEY
kazam install my-curata.internal/pages/company-standards --api-key <key>

# Public pack, no key needed (the shareable /p/ URL)
kazam install curata.ai/p/maze/company-standards

# Pick which tools to write, regardless of what the pack declares
kazam install curata.ai/pages/company-standards --cli claude,agents

# Check installed packs for drift against their source pages
kazam check
```

A pack is an ordinary curata page (see the `ai-tool-pack` template) carrying a top-level `pack:` block:

```yaml
pack:
  targets: [claude, cursor]   # optional - omit for the default pair
```

Targets map to files: `claude` (CLAUDE.md), `cursor` (.cursorrules), `agents` (AGENTS.md, read by 30+ tools), plus `windsurf`, `copilot`, `gemini`, `aider`.

### Private registry: bare names and listing

Point at your org's curata instance once and every pack command drops the host. Your private packs never leave your instance - no public registry involved:

```bash
export KAZAM_CURATA_URL=https://curata.internal

# Bare pack name - resolves against KAZAM_CURATA_URL
kazam install company-standards

# Browse what's installable before picking one
kazam packs list
```

Without `KAZAM_CURATA_URL` set, a bare name refuses with the exact env var to set (or pass a full pack URL instead, same as always).

### Installing as a skill

A page can carry a top-level `skill:` block instead of (or alongside) `pack:`. `--as-skill` compiles it into a Claude Code skill (`.claude/skills/<slug>/SKILL.md`, YAML frontmatter + markdown body) rather than writing into CLAUDE.md/.cursorrules:

```bash
kazam install curata.ai/pages/org-chart-sync --as-skill
```

`--as-skill` is mutually exclusive with `--cli` (a skill install has one destination, not a choice of targets). `skill.trigger` becomes the frontmatter `description:`; `skill.requires` renders as an informational "## Requires" section. `kazam check` scans `.claude/skills/*/SKILL.md` for drift the same way it scans rules files, and tags each entry `[skill]` or `[rules]` so you can tell installs apart at a glance.

### Install scope: user (default) or repo

`kazam install` defaults to a **user** install (`~/.claude`), so a personal guardrail pack (a voice or de-AI ruleset) applies to every project you work in:

```bash
kazam install curata.ai/p/maze/voice-rules --user --allow-hooks   # explicit
kazam install curata.ai/p/maze/voice-rules --allow-hooks          # same (user is default)
```

Use `--repo` to pin the install to the current project instead (writes the project's `CLAUDE.md`, `.cursorrules`, etc.). An explicit `--dir` also implies repo scope. When you pass neither flag and the terminal is interactive, install asks which scope you want.

User scope writes the `claude` target (`~/.claude/CLAUDE.md`) and any hooks. Other rules targets have no shared user-level home, so under `--user` they warn and are skipped; install them with `--repo` if you need them.

### Declarative hooks (optional)

A pack can carry guardrail hooks. Packs never ship executable code: a hook is declarative config (block-on-match, allowlist, inject, review) that the trusted `kazam pack-hook` runner interprets. Install them with `--allow-hooks`, which writes the config to `.claude/kazam-packs/<slug>.hooks.yaml` (or `~/.claude/kazam-packs/` at user scope) and registers the runner in `settings.json` with an absolute path to that config, so the hook resolves no matter what directory the session runs from:

```yaml
pack:
  targets: [claude]
  hooks:
    - kind: block_on_match
      on: { tool: "Write|Edit" }
      mode: word                # substring (default) | word (word-boundary)
      patterns: ["delve", "foster"]
      message: "Blocked: AI-slop word. Use plain language."
```

`on.tool` is passed to the harness verbatim, so it matches any tool the harness knows, not only `Write|Edit`. An MCP tool by full name (`mcp__claude_ai_Slack__slack_send_message`) or prefix works too. On `block_on_match`, `mode: word` matches only on word boundaries (so `foster` won't trip on `fostering`), and an optional `field:` scopes the scan to one `tool_input` argument (like `field: text` for a Slack message body) instead of the whole tool input.

The runner has no network or arbitrary-write capability, so a hostile pack can at worst block your own tool calls or inject visible text, never exfiltrate. Hook-bearing packs stay off by default; `--allow-hooks` is the consent.

Pages without the marker are refused (`--force` overrides), and pages with unfilled `{{template}}` variables never install. `kazam validate` enforces pack structure server-side too: a `pack:` page must have at least one non-empty markdown component. The markdown components compile, in order, into a managed block inside `CLAUDE.md` and `.cursorrules`:

- Content outside the block is never touched, so your existing rules survive.
- Reinstalling replaces the block in place; installs are idempotent.
- Multiple packs coexist, one block per pack slug.
- The block header records source URL and content hash, so drift against the source page is detectable.

Because packs are pages, they inherit everything the platform already does: versioning, annotations, freshness tracking, search, and MCP access.

## curata - the hosted platform

**kazam** is the OSS engine. A Rust CLI that builds structured YAML pages into themed HTML, with freshness tracking, sidecar annotations, and an MCP server. Free forever, MIT licensed.

**curata** ([github.com/tdiderich/curata](https://github.com/tdiderich/curata)) is the OSS app. A Next.js dashboard for browsing, annotating, and managing kazam pages. Deploy with Docker Compose, expose an API for agents, and serve an MCP server so any AI client can read and write your knowledge base directly. Also MIT licensed.

**curata.ai** ([curata.ai](https://curata.ai)) is the hosted cloud: shared infrastructure for your whole organization's coding agents, not just one machine. Free to use, sign up, connect your agent via MCP, and start capturing AI outputs.

Connect via the built-in MCP server - add this to your editor's MCP config:

```json
{ "type": "url", "url": "https://curata.ai/api/mcp/stream" }
```

**The knowledge loop:** agents write structured pages → humans review and annotate in curata → agents read the annotations on the next cycle → the knowledge base compounds over time. Each annotation narrows what the agent needs to reconsider; each refresh closes the loop.

See [PRODUCT.md](PRODUCT.md) for the full product plan.

**Full command list:** [CLI reference](docs/cli-reference.md), or run `kazam --help`.

## Security

~10 direct Rust crates, `Cargo.lock` committed, `cargo-audit` in CI, protected main, signed release tags. Remote MCP transport requires bearer token auth when binding to non-localhost interfaces. Full scope: [`SECURITY.md`](SECURITY.md). Report vulnerabilities privately via the [GitHub advisory form](https://github.com/tdiderich/kazam/security/advisories/new).

## Contributing

PRs welcome - agent-assisted contributions explicitly encouraged. See [`CONTRIBUTING.md`](CONTRIBUTING.md).

## License

MIT - see [`LICENSE`](LICENSE).
