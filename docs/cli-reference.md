# Kazam CLI reference

Generated from `--help` metadata. Regenerate with `kazam cli-reference --write`.

<!-- CLI_REFERENCE:START -->

### `kazam`

Local infrastructure for coding agents: context, visibility, durable execution

#### `kazam build`

Build a site from a directory of .yaml files

- `dir` - Directory of .yaml source files

| Flag | Default | Description |
|---|---|---|
| `--out, -o` | `_site` | Output directory for the built site |
| `--release, -r` |  | Minify HTML, CSS, and JS in the output |
| `--allow-orphans` |  | Silence the orphan-page check (broken links still reported). Useful for draft pages you haven't wired into nav yet |
| `--json` |  | Emit structured NDJSON instead of human-readable output |
| `--no-manifest` |  | Skip emitting site.json manifest |
| `--no-search` |  | Skip emitting search.json index |
| `--no-health` |  | Skip emitting _health.html health dashboard |

#### `kazam dev`

Watch source, rebuild on change, serve at localhost:PORT

- `dir` - Directory of .yaml source files

| Flag | Default | Description |
|---|---|---|
| `--out, -o` | `_site` | Output directory for the built site |
| `--port, -p` | `3000` | Port to serve the live-reloading site on |

#### `kazam init`

Scaffold a new kazam site in <NAME>/

- `name` - Directory to create, also used as the site name

#### `kazam agents`

Print the LLM authoring guide (full AGENTS.md to stdout)

#### `kazam install`

Install an AI tool pack from a curata instance (writes CLAUDE.md + .cursorrules)

- `url` - Pack URL: https://<instance>/pages/<slug>, /p/<org>/<slug>, <instance>/<slug>, or a bare pack name (resolved against KAZAM_CURATA_URL)

| Flag | Default | Description |
|---|---|---|
| `--api-key` |  | API key for the curata instance (falls back to KAZAM_CURATA_API_KEY) |
| `--dir, -d` | `.` | Directory to write config files into (implies --repo if not "."; repo scope) |
| `--force` |  | Install even if the page has no pack: (or skill:, with --as-skill) marker |
| `--cli` |  | Override the pack's declared targets. Repeatable or comma-separated. Supported: claude, cursor, agents, windsurf, copilot, gemini, aider |
| `--allow-hooks` |  | Also install the pack's declarative hooks (writes hook config + registers the kazam runner in .claude/settings.json). Off by default |
| `--user` |  | Install for the current user (~/.claude), shared across every project. This is the default when no scope flag is given |
| `--repo` |  | Install into this repo only (writes at --dir). Mutually exclusive with --user |
| `--as-skill` |  | Install a skill:-marked page as a Claude Code skill (.claude/skills/<slug>/SKILL.md) instead of into rules targets. Mutually exclusive with --cli |

#### `kazam check`

Check installed packs for drift against their curata source pages

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Directory to scan for installed packs |
| `--api-key` |  | API key for the curata instance (falls back to KAZAM_CURATA_API_KEY) |

#### `kazam packs`

Manage AI tool packs on the configured curata instance

##### `kazam packs list`

List installable pack pages from the configured curata instance

| Flag | Default | Description |
|---|---|---|
| `--url` |  | Curata instance base URL (falls back to KAZAM_CURATA_URL) |
| `--api-key` |  | API key for the curata instance (falls back to KAZAM_CURATA_API_KEY) |

#### `kazam pack-hook`

Internal: run a declarative pack hook (registered in settings by install)

| Flag | Default | Description |
|---|---|---|
| `--pack` |  | Pack slug whose hook config to load |
| `--index` |  | Index of the hook within the pack's config |
| `--config` |  | Absolute path to the hook config, set automatically by install. When absent (pre-1.8.0 installs), falls back to walking up from `dir` for the old `.kazam/packs/` location |
| `--dir` | `.` | Project directory (default: current directory) |

#### `kazam wish`

Grant a wish - install a recipe for self-refreshing docs

##### `kazam wish list`

List available wishes (local + registry)

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam wish init`

Install a wish from the registry into local wishes/

- `name` - Name of the wish to install

| Flag | Default | Description |
|---|---|---|
| `--dir` |  | Install to a specific directory instead of wishes/ |
| `--force` |  | Overwrite existing local wish |

#### `kazam track`

Manage the work graph - tasks, dependencies, activity log

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Project directory (default: current directory) |

##### `kazam track init`

Initialize .kazam/track/ with empty stores

| Flag | Default | Description |
|---|---|---|
| `--skunkworks` |  | Gitignore .kazam/ for shared repos |

##### `kazam track add`

Add a new task

- `title` - One-line task title

| Flag | Default | Description |
|---|---|---|
| `--priority, -p` | `2` | 0 (highest) through 9 (lowest) |
| `--type, -t` | `task` | Freeform category, e.g. task, bug, epic |
| `--owner` | `agent` | Who owns closing this: agent or human |
| `--parent` |  | Parent task ID, for subtasks under an epic |
| `--blocks` |  | Task IDs this one blocks, comma-separated |
| `--assign` |  | Assignee name, claims the task immediately |
| `--note` |  | Freeform note attached to the task |
| `--json` |  | Machine-readable JSON output |

##### `kazam track ready`

Show tasks with no open blockers, sorted by priority

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam track claim`

Atomically claim a task (set assignee + active)

- `id` - Task ID

| Flag | Default | Description |
|---|---|---|
| `--name` |  | Claimant name (alias: --as) |
| `--json` |  | Machine-readable JSON output |

##### `kazam track close`

Close a completed task

- `id` - Task ID

| Flag | Default | Description |
|---|---|---|
| `--reason` |  | What was done, recorded on the task |
| `--json` |  | Machine-readable JSON output |

##### `kazam track block`

Mark a task as blocked

- `id` - Task ID

| Flag | Default | Description |
|---|---|---|
| `--reason` |  | Why it's blocked, recorded on the task |
| `--json` |  | Machine-readable JSON output |

##### `kazam track list`

List tasks (optionally filtered)

| Flag | Default | Description |
|---|---|---|
| `--status` |  | Filter by status: open, closed, blocked |
| `--assignee` |  | Filter by assignee name |
| `--json` |  | Machine-readable JSON output |

##### `kazam track tree`

Show the task tree

| Flag | Default | Description |
|---|---|---|
| `--filter` | `all` | all, open, or closed |
| `--json` |  | Machine-readable JSON output |

##### `kazam track show`

Show full details for a task

- `id` - Task ID

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam track import`

Import tasks from a markdown plan (## headings → epics, - bullets → tasks)

- `file` - Path to a markdown file

| Flag | Default | Description |
|---|---|---|
| `--dry-run` |  | Preview without creating tasks |
| `--json` |  | Machine-readable JSON output |

##### `kazam track dep`

Manage dependencies

###### `kazam track dep add`

Add a dependency: BLOCKER blocks BLOCKED

- `blocker` - Task ID that must close first
- `blocked` - Task ID that's blocked

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

###### `kazam track dep rm`

Remove a dependency

- `blocker` - Task ID that must close first
- `blocked` - Task ID that's blocked

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam track log`

Show or add to the activity log

| Flag | Default | Description |
|---|---|---|
| `--limit` | `25` | Max entries to show |
| `--json` |  | Machine-readable JSON output |

###### `kazam track log add`

Add a manual log entry

- `title` - One-line entry title

| Flag | Default | Description |
|---|---|---|
| `--source` |  | Where this came from, freeform |
| `--severity` | `info` | info, warning, or major |
| `--task-id` |  | Associate with an existing task ID |
| `--json` |  | Machine-readable JSON output |

#### `kazam ctx`

Manage context intelligence - file anatomy, learnings, bugs

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Project directory (default: current directory) |

##### `kazam ctx init`

Initialize .kazam/ctx/ (optionally scan files)

| Flag | Default | Description |
|---|---|---|
| `--scan` |  | Run an initial anatomy scan right away |
| `--skunkworks` |  | Gitignore .kazam/ for shared repos |

##### `kazam ctx scan`

Scan project files and update anatomy

| Flag | Default | Description |
|---|---|---|
| `--check` |  | Report drift without writing changes |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx refresh`

Refresh the anatomy: hash-based change, delete, and rename detection, per-file outlines, and a diff appended to ctx/changes.log

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx enrich`

Describe files with a local model (whole file, cached globally by content hash)

| Flag | Default | Description |
|---|---|---|
| `--max` | `25` | Model calls per run; cached descriptions always apply (0 = cache only) |
| `--background` |  | Detach and run at low priority, logging to .kazam/ctx/enrich.log |
| `--all` |  | Describe every text file, not just source and docs (default skips tests, fixtures, data, and build output) |
| `--endpoint` | `http://127.0.0.1:8765/v1/chat/completions` | OpenAI-compatible chat completions endpoint (mlx_lm.server by default) |
| `--model` | `mlx-community/Qwen3-1.7B-4bit` | Model name sent to the endpoint |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx research`

Rank files for a task and print a token-budgeted brief with line-cited outlines

- `task` - What you're trying to do, in plain words

| Flag | Default | Description |
|---|---|---|
| `--k` | `8` | Max files in the brief |
| `--budget` | `2500` | Approximate token budget for the brief |
| `--lines` | `6` | One-line entries after the full hits: files that change with them and the next-ranked files (0 = none) |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx brief-hook`

UserPromptSubmit hook: read the hook payload on stdin and, when the prompt looks like a code task with a strong index match, print a research brief as additionalContext

| Flag | Default | Description |
|---|---|---|
| `--dry-run` |  | Print the gate decision instead of the hook output |
| `--agent` |  | PreToolUse mode for the Agent tool: append the brief to the subagent's prompt via updatedInput |

##### `kazam ctx handoff`

Clear handoff: session snapshot kept by the Stop hook, reloaded on /clear

###### `kazam ctx handoff stop`

Stop hook: rebuild this session's snapshot (payload on stdin); nudges toward /clear when context is large and a task just wrapped

###### `kazam ctx handoff load`

SessionStart hook: on /clear, print the snapshot as context

###### `kazam ctx handoff show`

Print the current snapshot, or one turn in full

| Flag | Default | Description |
|---|---|---|
| `--session` |  | Session id (from the snapshot header); defaults to this process's |
| `--turn` |  | Turn number from the snapshot's "Session so far" list |

##### `kazam ctx status`

Show context status summary

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx describe`

Update a file's anatomy description (agent-enriched)

- `file` - Path to the file, relative to the project
- `description` - What this file actually does

##### `kazam ctx learn`

Record a learning

- `text` - The lesson learned, in one or two sentences

| Flag | Default | Description |
|---|---|---|
| `--category` | `preference` | preference, correction, or gotcha |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx learnings`

List all learnings

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx bug`

Record a bug encounter

- `symptom` - What went wrong, in one or two sentences

| Flag | Default | Description |
|---|---|---|
| `--file` |  | File path the bug is associated with |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx bugs`

List bugs (optionally filtered by file path)

| Flag | Default | Description |
|---|---|---|
| `--file` |  | Only show bugs associated with this file path |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx resolve`

Resolve a bug with a fix description

- `id` - Bug ID

| Flag | Default | Description |
|---|---|---|
| `--fix` |  | How it was fixed |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx correction`

Record a correction (agent got something wrong)

- `mistake` - What the agent did wrong
- `correction` - What to do instead

| Flag | Default | Description |
|---|---|---|
| `--file` |  | File path the correction is associated with |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx corrections`

List all corrections

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx consolidate`

Consolidate stale data (remove old resolved bugs, deduplicate learnings)

| Flag | Default | Description |
|---|---|---|
| `--days` | `30` | Only consolidate entries older than this many days |
| `--json` |  | Machine-readable JSON output |

##### `kazam ctx hooks`

Manage agent hooks (install/uninstall/status)

###### `kazam ctx hooks install`

Install hook scripts and register with agent

| Flag | Default | Description |
|---|---|---|
| `--agent` | `claude` | Which agent to register hooks for |

###### `kazam ctx hooks uninstall`

Remove all hooks

###### `kazam ctx hooks status`

Show hook installation status

#### `kazam save`

Save intent, next step, or decisions for the next agent (any agent)

- `note` - What this session did or where it stands

| Flag | Default | Description |
|---|---|---|
| `--next` |  | The next step |
| `--decision` |  | A decision made, e.g. "X over Y: why" (repeatable) |
| `--agent` |  | Agent name (default: detected from the environment) |
| `--session` |  | Session id to file this under (default: this Claude Code session, if any) |
| `--dir, -d` | `.` | Project directory (default: current directory) |

#### `kazam load`

Load where the last session left off: saved notes, decisions, handoff core

- `target` - Session id or prefix (default: newest)

| Flag | Default | Description |
|---|---|---|
| `--list` |  | List recent sessions and saves |
| `--brief` |  | Session-start teaser: one line per recent session |
| `--full` |  | Print the full snapshot instead of the core |
| `--dir, -d` | `.` | Project directory (default: current directory) |

#### `kazam board`

Live dashboard - renders .kazam/ state as a visual board

- `dir` - Project directory (default: current directory)

| Flag | Default | Description |
|---|---|---|
| `--port, -p` | `3001` | Port to serve the board on |

#### `kazam export`

Export a page to another format (currently: pdf via headless Chrome)

##### `kazam export pdf`

Build one page and print it to PDF with headless Chrome. Honors the page's `print_flow` (use `letter` for a portrait document)

- `page` - Path to the page .yaml

| Flag | Default | Description |
|---|---|---|
| `--out, -o` |  | Output PDF path (default: next to the page, .pdf extension) |
| `--chrome` |  | Chrome/Chromium binary (default: auto-detect, or $KAZAM_CHROME) |
| `--quiet, -q` |  | Suppress the success line |

#### `kazam open`

Open a file (.md, .yaml, .json) in the browser with live reload and inline editing

- `path` - Path to the file to open

| Flag | Default | Description |
|---|---|---|
| `--port, -p` | `3002` | Port to serve the file view on |

#### `kazam show`

Pretty-print a file (.md, .yaml, .json) in the terminal

- `path` - Path to the file to show

#### `kazam viz`

Render a Kazam chart or diagram as terminal text or standalone SVG

- `path` - Component or page YAML file; use - to read standard input

| Flag | Default | Description |
|---|---|---|
| `--list` |  | List supported visualization kinds and when to use each |
| `--json` |  | Print the supported-kind inventory as JSON (requires --list) |
| `--example` |  | Print a complete, standalone YAML example for this supported kind |
| `--format` | `terminal` | Output format: terminal or svg |
| `--chart` |  | Select a chart by its 1-based position among charts in the page |
| `--component` |  | Select a visual component by its 1-based position in the page |
| `--width` | `72` | Terminal output width in columns (32–160) |
| `--ascii` |  | Use ASCII graphics instead of Unicode in terminal output |

#### `kazam workspace`

Initialize the full agent workspace (track + ctx + hooks) in one shot

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Project directory (default: current directory) |

##### `kazam workspace init`

Initialize track + ctx + scan + hooks in one shot

| Flag | Default | Description |
|---|---|---|
| `--agent` | `claude` | Agent to register hooks for |
| `--skunkworks` |  | Gitignore .kazam/ for shared repos |
| `--sass` | `some` | Sass level for human blocker callouts (none, some, lots) |

##### `kazam workspace status`

Show workspace status

##### `kazam workspace sass`

Set the sass level for human blocker callouts

- `level` - none, some, or lots

##### `kazam workspace skunkworks`

Toggle skunkworks mode (gitignore .kazam/)

- `action` - enable or disable

#### `kazam validate`

Validate page YAML files against component schemas and structural rules

- `dir` - Directory of .yaml source files to validate (default: current directory)

| Flag | Default | Description |
|---|---|---|
| `--file` |  | Validate a single YAML file instead of the whole directory |
| `--pretty` |  | Human-readable output (default is JSON) |

#### `kazam mcp`

Run an MCP server over stdio for AI client integration

- `dir` - Site directory to serve

| Flag | Default | Description |
|---|---|---|
| `--allow-writes` |  | Allow write operations (write_page, annotate_page, update_annotation) |
| `--transport` | `stdio` | Transport: stdio (default) or http |
| `--port` | `8080` | Port for HTTP transport |
| `--local` |  | Bind to localhost only (default for http). Mutually exclusive with --remote |
| `--remote` |  | Bind to all interfaces (0.0.0.0) for remote access. Requires --token or KAZAM_MCP_TOKEN |
| `--token` |  | Bearer token for remote HTTP auth. Also reads KAZAM_MCP_TOKEN env var |

#### `kazam freshness`

Show freshness status for all pages in the site

- `dir` - Site directory

##### `kazam freshness show`

Show freshness status for all pages (default)

| Flag | Default | Description |
|---|---|---|
| `--pretty` |  | Human-readable table output (default is JSON) |
| `--threshold` |  | Days since last update before a page counts as stale |

##### `kazam freshness review`

List stale pages for review with recommended actions

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Output as JSON (default is human-readable) |

##### `kazam freshness act`

Take action on a stale page: archive, refresh, or skip

- `path` - Path to the page YAML file (relative to site dir)
- `action` - Action to take

##### `kazam freshness notify`

Generate a digest of stale pages grouped by owner (for Slack/email)

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Output as JSON instead of markdown |

##### `kazam freshness drift`

Check if source-of-truth files have changed since pages were last updated

| Flag | Default | Description |
|---|---|---|
| `--pretty` |  | Human-readable table output (default is JSON) |
| `--repo` |  | Additional repo mapping: PREFIX=LOCAL (can repeat) |

#### `kazam voice`

Show or manage the site's voice configuration

- `dir` - Site directory

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Output as JSON |

#### `kazam prompt`

Manage prompt templates for agent workflows

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Project directory (default: current directory) |

##### `kazam prompt list`

List all prompts in the prompts/ directory

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Output as JSON |

##### `kazam prompt show`

Show a specific prompt (default: raw system_prompt text; --json for full struct)

- `name` - Prompt name (filename without .yaml extension)

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Output as JSON (default is the raw system_prompt text) |

##### `kazam prompt init`

Scaffold a new prompt file

- `name` - Prompt name

#### `kazam actions`

Manage GitHub Action workflow templates

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Project directory (default: current directory) |

##### `kazam actions list`

List available action templates

##### `kazam actions init`

Initialize an action template in .github/workflows/

- `name` - Template name (validate, freshness, build)

#### `kazam audit`

Audit site health - freshness, structural quality, and completeness

- `dir` - Site directory

| Flag | Default | Description |
|---|---|---|
| `--pretty` |  | Human-readable output (default is JSON) |

#### `kazam ingest`

Ingest content from external platforms into kazam pages

##### `kazam ingest notion`

Import pages from a Notion workspace

| Flag | Default | Description |
|---|---|---|
| `--database` |  | Notion database ID - each row becomes a page |
| `--page` |  | Notion page ID - import a single page and its children |
| `--token` |  | Notion API token (default: .env NOTION_TOKEN or env var) |
| `--out` | `.` | Output directory for generated YAML files (default: current dir) |
| `--dry-run` |  | Preview what would be created without writing files |
| `--stats` |  | Show staleness stats without ingesting (metadata only, fast) |
| `--all` |  | Discover and ingest all pages the integration can access |

#### `kazam annotate`

Manage annotations on pages (sidecar files in .kazam/annotations/)

| Flag | Default | Description |
|---|---|---|
| `--dir, -d` | `.` | Site directory |

##### `kazam annotate add`

Add an annotation to a page

- `page` - Page path relative to site root (e.g. 'deals/acme.yaml')
- `text` - Annotation text

| Flag | Default | Description |
|---|---|---|
| `--section` |  | Section this annotation applies to (e.g. 'competitive', 'timeline') |
| `--author` | `anonymous` | Author name |
| `--source` | `cli` | Source: cli, agent, or web |

##### `kazam annotate list`

List annotations on a page

- `page` - Page path relative to site root

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Output as JSON |

##### `kazam annotate resolve`

Mark an annotation as incorporated

- `id` - Annotation ID (e.g. 'ann-20260507-e708')

##### `kazam annotate clear`

Remove all annotations for a page

- `page` - Page path relative to site root

#### `kazam sdk`

Emit a TypeScript SDK from the page schema (types, enums, interfaces)

##### `kazam sdk emit`

Print TypeScript type definitions to stdout

##### `kazam sdk emit-react`

Print React component renderer to stdout (TSX)

##### `kazam sdk emit-schema`

Print JSON component schema to stdout (for agent tooling)

##### `kazam sdk emit-agents`

Print markdown component reference to stdout (for agent context)

##### `kazam sdk emit-mcp`

Print the MCP guidance bundle (tool descriptions, instructions, per-component slices) as JSON

#### `kazam theme`

Output the kazam CSS theme for use in external apps

##### `kazam theme css`

Print the full CSS stylesheet to stdout

| Flag | Default | Description |
|---|---|---|
| `--theme` | `dark` | Theme name (dark, light, red, orange, yellow, green, blue, indigo, violet) |
| `--mode` | `dark` | Base mode for rainbow themes (dark, light). Ignored for dark/light themes |
| `--texture` | `none` | Enable texture overlay (none, dots, grid, grain, topography, diagonal) |
| `--glow` | `none` | Enable glow effect (none, accent, corner) |
| `--depth` | `soft` | Surface depth for panels (flat, soft, lifted) |
| `--switchable` |  | Emit all theme/mode/texture/glow/depth variants as [data-*] CSS selectors for runtime switching. When set, --theme/--mode/--texture/--glow are ignored |

##### `kazam theme vars`

Print only the :root CSS custom properties block to stdout

| Flag | Default | Description |
|---|---|---|
| `--theme` | `dark` | Theme name (dark, light, red, orange, yellow, green, blue, indigo, violet) |
| `--mode` | `dark` | Base mode for rainbow themes (dark, light). Ignored for dark/light themes |

##### `kazam theme json`

Print theme tokens as JSON (for programmatic consumption)

| Flag | Default | Description |
|---|---|---|
| `--theme` | `dark` | Theme name (dark, light, red, orange, yellow, green, blue, indigo, violet) |
| `--mode` | `dark` | Base mode for rainbow themes (dark, light). Ignored for dark/light themes |

#### `kazam agl`

Parse, validate, and compile Agent Graph Language (.agl) specs

##### `kazam agl validate`

Validate an .agl spec: parse it, resolve its imports, then run the static graph analyzer (reachability, terminal completeness, branch integrity, and invariant soundness)

- `path` - Path to the .agl spec file, or a bare name resolved against ~/.kazam/agl/specs/<name>.agl

| Flag | Default | Description |
|---|---|---|
| `--json` |  | Emit machine-readable JSON instead of the human-readable report |
| `--tools` |  | Optional flat JSON array of dotted `Server.method` tool names. When given, warns about any call()/map() function in the flow that isn't listed. This is a name-existence check only, not schema validation - the manifest is hand-maintained and has no notion of a server's actual tool/argument schema. Omit this flag for zero behavior change |
| `--coverage` |  | Also print, per invariant, the states it applies to. A rule that lists none guards nothing the validator can see |

##### `kazam agl reference`

Print the AGL execution-semantics preamble (the "How to execute an AGL graph" primer that compiled skills carry) for embedding in downstream builds - e.g. curata emits it as docs/agl-reference.md

##### `kazam agl export`

Compile an .agl spec into a token-dense agent system-prompt block

- `path` - Path to the .agl spec file, or a bare name resolved against ~/.kazam/agl/specs/<name>.agl

| Flag | Default | Description |
|---|---|---|
| `--format` | `prompt` | Output format (currently only "prompt" is supported) |
| `--out, -o` |  | Write to this file instead of stdout |

##### `kazam agl flow`

Print a top-to-bottom ASCII rendering of a spec's flow - states, actions, and transitions, with branches fanned out underneath the state that owns them. A plan preview, not the graph's source syntax

- `path` - Path to the .agl spec file, or a bare name resolved against ~/.kazam/agl/specs/<name>.agl. With --landscape, a directory of specs (default ~/.kazam/agl/specs)

| Flag | Default | Description |
|---|---|---|
| `--format` | `ascii` | "ascii" (default) or "mermaid" |
| `--landscape` |  | Mermaid graph across every spec in a directory: fan edges between specs and the systems each one writes to |

##### `kazam agl drift`

Compare compiled skills in a directory (each `<name>/SKILL.md`) against the specs in ~/.kazam/agl/specs: `no-spec`, `deprecated`, `stale` (compiled copy out of date) or `broken` (a template it needs can't be read). Claude-target skills only. Exits 1 on any drift

- `dir` - A skills directory, e.g. a plugin's `skills/` folder

##### `kazam agl skill`

Compile a validated .agl spec (imports resolved) into a portable skill document for an LLM coding tool

- `path` - Path to the .agl spec file, or a bare name resolved against ~/.kazam/agl/specs/<name>.agl

| Flag | Default | Description |
|---|---|---|
| `--target` |  | Which tool's skill format to render |
| `--out, -o` |  | Write to this file (or into this directory, as <name>.md) instead of stdout |

##### `kazam agl load`

Compile every spec in ~/.kazam/agl/specs/ into a Claude Code subagent + a thin dispatcher skill in the target project. Cursor/Codex aren't wired up here yet - use `kazam agl skill --target cursor|codex` one spec at a time until they are

| Flag | Default | Description |
|---|---|---|
| `--scope` | `user` | Install to the user's global ~/.claude, or the current repo's .claude. Ignored if --out is given explicitly |
| `--out, -o` |  | Explicit project directory to write .claude/skills/ (and, with --isolated, .claude/agents/) into. Overrides --scope |
| `--isolated` |  | Compile a tool-scoped subagent + a thin dispatcher skill instead of the inline default. Use this when a graph genuinely needs isolation - a harder tool boundary than the invoking session has, a background/parallel run - not for anything that gates on approval from whoever's already in the conversation: a subagent can't verify that a relayed "approved" really came from a human, only the inline default can, because it runs as this conversation instead of a separate one |

##### `kazam agl cache-migrate`

Bring an existing ~/.kazam/agl/cache/<name>.jsonl file's lines up to a cache block's current declared fields. Adds a type-appropriate default (empty string, 0, false, []) for any field a line is missing; never removes or otherwise touches fields already present

- `path` - Path to the .agl spec (or fragment) declaring the cache block, or a bare name resolved against ~/.kazam/agl/specs/<name>.agl

| Flag | Default | Description |
|---|---|---|
| `--name` |  | Which declared cache block to migrate, when the spec declares more than one. Required only in that case |

#### `kazam cli-reference`

Generate the CLI command reference from --help metadata

| Flag | Default | Description |
|---|---|---|
| `--write` |  | Write the generated reference into docs/cli-reference.md |
| `--check` |  | Exit 1 if docs/cli-reference.md doesn't match freshly generated output (for CI) |


<!-- CLI_REFERENCE:END -->
