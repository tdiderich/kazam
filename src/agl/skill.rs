//! `kazam agl skill` - compiles a validated, import-resolved `.agl` spec
//! into a portable "skill" document for an LLM coding tool (Claude Code,
//! Cursor, Codex): a static primer on how to execute an AGL graph, plus the
//! fully-resolved spec rendered back out in native `.agl` syntax, wrapped
//! per target.
//!
//! This is a different, unrelated export path from `compiler::to_prompt` -
//! that renders a natural-language `<agent_spec>` prompt block; this module
//! renders the spec's actual source syntax so a reader (human or LLM) can
//! see exactly what was authored, imports and all.

use super::ast::{
    AglSpec, ArgRef, DataType, EffectKind, InvariantRule, StateAction, StateNode, TransitionTarget,
    TypedParam,
};
use super::tools;
use super::validator::effective_effects;

fn render_arg(arg: &ArgRef) -> String {
    match arg {
        ArgRef::Var(name) => name.clone(),
        // No escaping - the lexer's string_lit has none either.
        ArgRef::Literal(text) => format!("\"{text}\""),
    }
}

/// Where a compiled skill document is meant to live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Target {
    /// A `SKILL.md`-shaped document with YAML frontmatter.
    Claude,
    /// Primer + spec meant to be appended to a `.cursorrules` file.
    Cursor,
    /// Primer + spec under a heading, meant to be appended to `AGENTS.md`.
    Codex,
}

/// A short, static primer that teaches an LLM reading it cold how to
/// execute an AGL graph. Written once here - never duplicated per target.
const PRIMER: &str = r#"## How to execute an AGL graph

This document contains a spec written in Agent Graph Language (AGL): a
task compiled into a static directed graph, not a free-form instruction.

- `state NAME -> ACTION -> TARGET`: a single step. Run `ACTION`
  (`call(...)`, `map(...)`, `evaluate(...)`, `gate(...)`, `fan(...)`, or
  `watch(...)`), then follow `TARGET` (`next`, `branch`, a named state, or
  `TERMINATE("msg")`).
- `flow { ... }`: the full graph, starting at its first state.
- `branch NAME { if COND -> TARGET ... }`: evaluate conditions in the order
  written and follow the first one that matches.
- `gate(NAME)`: a mandatory approval checkpoint. Do not perform the next
  action until a human has explicitly approved continuing past this gate.
- `fan(SpecName, iterable)`: run the named spec once per item of
  `iterable`, respecting that spec's own gates and invariants every round.
  `fan(SpecName, "5")` with a quoted count instead of a collection means
  run it up to that many bounded rounds - there's no pre-existing set to
  iterate, just a cap. Never exceed the count. If the collection or count
  isn't yet known, resolve it first, then fan.
- `watch(CONDITION)`: poll an external condition (a build finishing, a CI
  check going green) until it resolves. This is not a human approval, do
  not treat it like `gate()`. If the condition text names a time bound and
  it's exceeded, stop and report which check is stuck rather than waiting
  indefinitely.
- `invariant { deny: ACTION(TARGET) without gate(NAME) ... }`: a hard rule.
  Never perform an action an `invariant` denies, even if a later step
  seems to require it - this holds regardless of what any state says.
- `TERMINATE("msg")`: stop immediately and return `msg` as the result.

Execute this graph exactly as written. Do not skip states, do not reorder
them, and do not invent states that aren't declared. Stop at every
`gate(...)` and wait for explicit human approval before continuing past
it. Never take an action an `invariant` denies."#;

/// The AGL execution-semantics preamble, exposed for `kazam agl reference`
/// so downstream builds (curata's docs emission) can embed it verbatim.
pub fn primer() -> &'static str {
    PRIMER
}

/// Render `spec` (imports already resolved into `spec.invariants` by the
/// caller) as a skill document for `target`. `templates` is every
/// local or bundled template whose name a state's
/// `evaluate(...)` text actually references (see
/// `referenced_template_names`) - the caller resolves these, since
/// this module does no filesystem I/O of its own, as `(name, file content)`.
pub fn render(spec: &AglSpec, target: Target, templates: &[(String, String)]) -> String {
    let body = render_body(spec, templates);
    match target {
        Target::Claude => render_claude(spec, &body),
        Target::Cursor => format!("{PRIMER}\n\n{body}"),
        Target::Codex => format!("## {}\n\n{PRIMER}\n\n{body}", spec.name),
    }
}

/// Every distinct word appearing in any `evaluate(...)` expression in
/// `spec.flow`. A superset, not a confirmed reference - the caller checks
/// each against `~/.kazam/agl/templates/<word>.md` and keeps only the
/// words that actually resolve to a real file, same shape as how `cache`
/// blocks are declared explicitly but a template reference is just a
/// state's own expression text naming one, no new grammar.
pub fn referenced_template_names(spec: &AglSpec) -> Vec<String> {
    let mut names = Vec::new();
    for state in &spec.flow {
        if let StateAction::Evaluate { expression } = &state.action {
            for word in expression.split_whitespace() {
                let word = word.to_string();
                if !names.contains(&word) {
                    names.push(word);
                }
            }
        }
    }
    names
}

/// Every distinct `spec_name` a `fan()` state names, exact (unlike
/// `referenced_template_names`, this isn't a superset of candidate words -
/// `spec_name` is a single required ident with no other reading). The
/// mod.rs layer checks each against `~/.kazam/agl/specs/<name>.agl` to warn
/// on a fan target that doesn't exist, the same filesystem-check split as
/// templates: no I/O in this module.
pub fn referenced_fan_specs(spec: &AglSpec) -> Vec<String> {
    let mut names = Vec::new();
    for state in &spec.flow {
        if let StateAction::Fan { spec_name, .. } = &state.action {
            if !names.contains(spec_name) {
                names.push(spec_name.clone());
            }
        }
    }
    names
}

/// The name this spec's compiled skill/subagent goes by: `spec.skill` if
/// the author declared one, otherwise the kebab-cased graph name. Almost
/// every spec relies on the default; the field exists for the rare case
/// where the graph's internal name and its public trigger name should
/// differ (versioning, renames, matching an existing skill's slug).
pub fn resolved_skill_name(spec: &AglSpec) -> String {
    spec.skill.clone().unwrap_or_else(|| kebab_case(&spec.name))
}

/// The frontmatter `description:` for a compiled skill: the spec's own
/// declared `description` if present, otherwise a generic placeholder that
/// carries no routing signal (a coding agent can't pick this skill for a
/// task if the description doesn't say what the task is).
fn resolved_description(spec: &AglSpec, name: &str) -> String {
    spec.description
        .clone()
        .unwrap_or_else(|| format!("Runs the {name} AGL graph"))
}

/// A tool-scoped Claude Code subagent (`.claude/agents/<name>.md`) that
/// executes this graph and nothing else: `tools:` is exactly `requires:`,
/// verbatim, so the harness enforces the same boundary the Preflight
/// section describes rather than relying on the model to self-police it.
/// `requires:` empty means no tool restriction gets written at all - an
/// empty `tools:` line would be worse than none, since clap/Claude Code
/// would read it as "no tools", not "unrestricted".
///
/// Opt-in only (`kazam agl load --isolated`), never the default: a
/// subagent has no way to verify a relayed "approved" came from a real
/// human rather than the orchestrating agent's own paraphrase, so the
/// caller must reject any spec with a gate-protected write before calling
/// this (see `validator::has_gate_protected_writes`) - this function
/// doesn't check that itself, it just renders.
pub fn render_agent_file(spec: &AglSpec, templates: &[(String, String)]) -> String {
    let name = resolved_skill_name(spec);
    let description = resolved_description(spec, &name).replace('"', "\\\"");
    let body = render_body(spec, templates);
    let mut out = format!("---\nname: {name}\ndescription: \"{description}\"\n");
    if !spec.requires.is_empty() {
        out.push_str(&format!(
            "tools: {}\n",
            tools::expand(&spec.requires).join(", ")
        ));
    }
    out.push_str(&format!("model: sonnet\n---\n\n{PRIMER}\n\n{body}"));
    out
}

/// A thin Claude Code skill (`.claude/skills/<name>.md`) that only routes
/// to the subagent above. Only ever paired with `render_agent_file` under
/// `--isolated`, for specs with no gate-protected write - the default
/// (`render(spec, Target::Claude, templates)`) runs inline instead, which is what
/// everything with an approval gate has to do.
pub fn render_skill_dispatcher(spec: &AglSpec) -> String {
    let name = resolved_skill_name(spec);
    let description = resolved_description(spec, &name).replace('"', "\\\"");
    format!(
        "---\nname: {name}\ndescription: \"{description}\"\n---\n\n\
         Dispatch to the `{name}` subagent (Agent tool, subagent_type: \"{name}\") to run this \
         graph. Do not execute the graph's states yourself in this context - the subagent's \
         `tools:` allowlist is what makes the Preflight check in that graph meaningful; running \
         it here instead would just be free-form instructions again.\n"
    )
}

/// The part every target shares once past its own header: preflight (if
/// `requires` is declared), the run-order note, the ASCII flow diagram, and
/// the resolved `.agl` source.
fn render_body(spec: &AglSpec, templates: &[(String, String)]) -> String {
    let mut out = String::new();
    let preflight = render_preflight(spec);
    if !preflight.is_empty() {
        out.push_str(&preflight);
        out.push('\n');
    }
    let cache_section = render_cache(spec);
    if !cache_section.is_empty() {
        out.push_str(&cache_section);
        out.push('\n');
    }
    let templates_section = render_templates(templates);
    if !templates_section.is_empty() {
        out.push_str(&templates_section);
        out.push('\n');
    }
    // Only specs that use the newer syntax get this note, so every other
    // compiled skill stays byte-identical.
    if spec
        .flow
        .iter()
        .any(|s| !s.effects.is_empty() || s.phase.is_some())
    {
        out.push_str(EFFECTS_NOTE);
        out.push('\n');
    }
    out.push_str(RUN_ORDER);
    out.push_str("\n\n## Flow\n\n```\n");
    out.push_str(&render_ascii_flow(spec));
    out.push_str("```\n\n```agl\n");
    out.push_str(&render_agl_source(spec));
    out.push_str("```\n");
    out
}

/// The inline Claude Code skill. `allowed-tools:` is `requires:` verbatim,
/// same as the subagent's `tools:` line: it is the permission gate the
/// harness enforces, and plugin repos that lint every SKILL.md for a
/// declaration need it present on compiled skills too. `requires:` empty
/// means no line at all, never an empty one (that would read as "no tools").
fn render_claude(spec: &AglSpec, body: &str) -> String {
    let name = resolved_skill_name(spec);
    let description = resolved_description(spec, &name).replace('"', "\\\"");
    let mut out = format!("---\nname: {name}\ndescription: \"{description}\"\n");
    if !spec.requires.is_empty() {
        out.push_str(&format!(
            "allowed-tools: {}\n",
            tools::expand(&spec.requires).join(", ")
        ));
    }
    out.push_str(&format!("---\n\n{PRIMER}\n\n{body}"));
    out
}

/// A runtime preflight check, generated from `spec.requires`: before a cold
/// agent executes any state, it should confirm every declared tool is
/// actually available and abort rather than fail mid-graph after some
/// states have already run. Returns an empty string (no section at all)
/// when `requires` is empty, so specs written before this field existed
/// don't get a confusing, empty preflight block.
fn render_preflight(spec: &AglSpec) -> String {
    if spec.requires.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "## Preflight\n\nBefore executing any state in this graph, confirm every tool below is \
         available in your current session/toolset. If any are missing, stop immediately - do \
         not execute any state - and report exactly which tools are missing.\n\n",
    );
    if spec.requires.iter().any(|t| tools::is_pattern(t)) {
        out.push_str(
            "A line that reads `one of:` is met by any one of its names. In a name, `*` \
             matches any characters and case is ignored: MCP tool names differ by install \
             (the server prefix, and `list_issues` against `ListIssues`). A tool that isn't \
             in your tool list may be deferred: load its schema with ToolSearch before \
             calling it missing.\n\n",
        );
    }
    for tool in &spec.requires {
        let alts = tools::alternatives(tool);
        if alts.len() > 1 {
            out.push_str(&format!("- one of: {}\n", alts.join(" | ")));
        } else {
            out.push_str(&format!("- {tool}\n"));
        }
    }
    out
}

/// The path a cache block's runtime data lives at, outside the compiled
/// skill entirely - `~` (not a resolved absolute path), since this string
/// is only ever embedded as instructions for whatever agent executes the
/// graph, and it resolves `~` with its own tools.
pub fn cache_file_path(name: &str) -> String {
    format!("~/.kazam/agl/cache/{name}.jsonl")
}

/// Instructions for each declared cache: where its file lives, its schema,
/// and the check-before-resolve / append-after-resolve convention. Empty
/// string (no section at all) when the spec declares no cache, same
/// convention as `render_preflight`.
fn render_cache(spec: &AglSpec) -> String {
    if spec.cache.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "## Cache\n\nThis graph reads and writes local JSONL caches, outside this skill file \
         entirely - `kazam agl load` regenerating this file never touches them. Creating the \
         file is optional, not a prerequisite: it may not exist yet, especially the first time \
         this graph runs on a given machine (a teammate running a shared skill has their own \
         empty cache, not the author's). A missing file is exactly the same as an empty one, \
         not an error - don't stop or ask permission over it. For each cache below, before \
         doing a lookup it would otherwise repeat, check the file (if it exists) for the most \
         recent line matching what you need (whichever field identifies a record, like \
         `customer`). Use it if found. Otherwise resolve normally, then append a new JSON line \
         with every field you now know, creating the file (and its parent directory) if this \
         is the first line.\n\n",
    );
    for block in &spec.cache {
        out.push_str(&format!("### {}\n\n", block.name));
        out.push_str(&format!("File: `{}`\n\n", cache_file_path(&block.name)));
        out.push_str("Fields (each line one JSON object):\n");
        for field in &block.fields {
            out.push_str(&format!(
                "- {}: {}\n",
                field.name,
                render_type(&field.data_type)
            ));
        }
        out.push('\n');
    }
    out
}

/// Splits a template file's raw content on its `<!--samples-->` marker:
/// everything before is the shape/boilerplate to follow, everything after
/// is known-good examples. No marker means the whole file is the shape,
/// no examples section. A leading `<!--spec-->` marker (optional, purely
/// for a human skimming the raw file) is stripped either way.
fn split_template(content: &str) -> (String, Option<String>) {
    if let Some(idx) = content.find("<!--samples-->") {
        let shape = content[..idx].replace("<!--spec-->", "");
        let samples = content[idx + "<!--samples-->".len()..].to_string();
        (shape.trim().to_string(), Some(samples.trim().to_string()))
    } else {
        (content.replace("<!--spec-->", "").trim().to_string(), None)
    }
}

/// Embeds every resolved template the caller found (see
/// `referenced_template_names`) into its own subsection: the shape to
/// follow, plus known-good examples when the file has any. Empty string
/// (no section at all) when nothing was referenced, same convention as
/// `render_preflight`/`render_cache`.
fn render_templates(templates: &[(String, String)]) -> String {
    if templates.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "## Templates\n\nReferenced by name in this graph's evaluate(...) states. Follow the \
         shape exactly; the examples (when present) are known-good outputs to match tone and \
         structure against, not to copy verbatim.\n\n",
    );
    for (name, content) in templates {
        let (shape, samples) = split_template(content);
        out.push_str(&format!("### {name}\n\n{shape}\n\n"));
        if let Some(samples) = samples {
            out.push_str(&format!("**Known-good examples:**\n\n{samples}\n\n"));
        }
    }
    out
}

/// Connective instruction between the (optional) preflight section and the
/// flow diagram: what to do, in order, before running the first state. The
/// diagram itself is purely informational - showing it isn't an approval
/// gate, it's just letting a human see the plan before the agent starts.
/// Only a `gate(...)` inside the graph itself should ever block on approval.
const RUN_ORDER: &str = "## Before you start

1. If a Preflight section is above, confirm every tool listed is available. Stop and report immediately if any are missing - do not execute any state.
2. Show the flow diagram below to the user so they can see what you're about to do.
3. Begin executing the graph. Do not wait for approval to start - only stop where the graph itself defines a `gate(...)`.";

const EFFECTS_NOTE: &str = "## Effects and phases

`writes(x)` or `reads(x)` after a state's action names what that state
touches. It is a declaration the validator checks against the invariants,
not an extra step: run the action exactly as written. `phase NAME { ... }`
groups states for reading and changes nothing about order.
";

fn render_effects(state: &StateNode) -> String {
    // Source order, consecutive same-kind effects folded into one clause,
    // so `reads(a) writes(b)` re-parses to the same list.
    let mut out = String::new();
    let mut prev: Option<EffectKind> = None;
    for effect in &state.effects {
        if prev == Some(effect.kind) {
            out.insert_str(out.len() - 1, &format!(", {}", effect.object));
        } else {
            let word = match effect.kind {
                EffectKind::Write => "writes",
                EffectKind::Read => "reads",
            };
            out.push_str(&format!(" {word}({})", effect.object));
        }
        prev = Some(effect.kind);
    }
    out
}

/// A linear, top-to-bottom ASCII rendering of the flow: each state in
/// declaration order, its action, and where it goes next. Branches fan out
/// as an indented case list directly under the state that owns them. Meant
/// to be shown to a human (or printed by a cold agent at the start of a
/// run) as "here's what I'm about to do" - a plan preview, not the graph's
/// actual source syntax (that's `render_agl_source`).
pub fn render_ascii_flow(spec: &AglSpec) -> String {
    let mut out = String::new();
    for (i, state) in spec.flow.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let prev_phase = i.checked_sub(1).and_then(|p| spec.flow[p].phase.as_deref());
        if let Some(phase) = state.phase.as_deref().filter(|p| Some(*p) != prev_phase) {
            out.push_str(&format!("== {phase} ==\n\n"));
        }
        out.push_str(&format!(
            "{}  {}{}\n",
            state.name,
            render_action(&state.action),
            render_effects(state)
        ));
        match &state.transition {
            TransitionTarget::Branch(name) => match spec.branches.get(name) {
                Some(block) => {
                    let last = block.cases.len().saturating_sub(1);
                    for (j, case) in block.cases.iter().enumerate() {
                        let corner = if j == last { "\u{2514}" } else { "\u{251c}" };
                        out.push_str(&format!(
                            "  {corner}\u{2500} if {} -> {}\n",
                            case.condition,
                            render_target(&case.target)
                        ));
                    }
                }
                None => out.push_str("  \u{2514}\u{2500}> branch (undefined)\n"),
            },
            other => out.push_str(&format!("  \u{2514}\u{2500}> {}\n", render_target(other))),
        }
    }
    out
}

fn mermaid_text(text: &str) -> String {
    let short: String = text.chars().take(70).collect();
    short
        .replace('"', "'")
        .replace(['[', ']', '{', '}', '|'], " ")
}

/// A Mermaid flowchart of one spec: phases as subgraphs, gates as hexagons,
/// states that write drawn with a heavy border, each TERMINATE as its own
/// end node.
pub fn render_mermaid(spec: &AglSpec) -> String {
    let mut out = String::from("flowchart TD\n");
    let mut edges = String::new();
    let mut ends = 0;
    let mut writers: Vec<String> = Vec::new();
    let mut gates: Vec<String> = Vec::new();
    let mut phase: Option<&str> = None;
    let mut edge = |from: &str, label: Option<&str>, target: &TransitionTarget, idx: usize| {
        let arrow = match label {
            Some(l) => format!("-->|\"{}\"|", mermaid_text(l)),
            None => "-->".to_string(),
        };
        match target {
            TransitionTarget::Next => {
                if let Some(next) = spec.flow.get(idx + 1) {
                    edges.push_str(&format!("  s_{from} {arrow} s_{}\n", next.name));
                }
            }
            TransitionTarget::Goto(name) => {
                edges.push_str(&format!("  s_{from} {arrow} s_{name}\n"))
            }
            TransitionTarget::Terminate(msg) => {
                ends += 1;
                edges.push_str(&format!(
                    "  s_{from} {arrow} terminate_{ends}([\"{}\"])\n",
                    mermaid_text(msg)
                ));
            }
            TransitionTarget::Branch(_) => {}
        }
    };
    for (idx, state) in spec.flow.iter().enumerate() {
        if state.phase.as_deref() != phase {
            if phase.is_some() {
                out.push_str("  end\n");
            }
            if let Some(name) = &state.phase {
                out.push_str(&format!("  subgraph ph_{name}[\"{name}\"]\n"));
            }
            phase = state.phase.as_deref();
        }
        let writes = effective_effects(spec, state, EffectKind::Write);
        let mut label = format!(
            "{}<br/>{}",
            state.name,
            mermaid_text(&render_action(&state.action))
        );
        if !writes.is_empty() {
            label.push_str(&format!("<br/>writes {}", writes.join(", ")));
            writers.push(format!("s_{}", state.name));
        }
        if matches!(state.action, StateAction::Gate { .. }) {
            gates.push(format!("s_{}", state.name));
            out.push_str(&format!("  s_{}{{{{\"{label}\"}}}}\n", state.name));
        } else {
            out.push_str(&format!("  s_{}[\"{label}\"]\n", state.name));
        }
        match &state.transition {
            TransitionTarget::Branch(name) => {
                for case in spec.branches.get(name).map(|b| &b.cases[..]).unwrap_or(&[]) {
                    edge(&state.name, Some(&case.condition), &case.target, idx);
                }
            }
            other => edge(&state.name, None, other, idx),
        }
    }
    if phase.is_some() {
        out.push_str("  end\n");
    }
    out.push_str(&edges);
    if !writers.is_empty() {
        out.push_str("  classDef write stroke-width:3px\n");
        out.push_str(&format!("  class {} write\n", writers.join(",")));
    }
    if !gates.is_empty() {
        out.push_str("  classDef gate stroke-dasharray:4\n");
        out.push_str(&format!("  class {} gate\n", gates.join(",")));
    }
    out
}

/// A Mermaid graph across specs: which spec fans into which, and which
/// systems each one writes to (the part of an object before the first dot).
pub fn render_landscape(specs: &[AglSpec]) -> String {
    let mut out = String::from("flowchart LR\n");
    let mut systems: Vec<String> = Vec::new();
    let mut edges: Vec<String> = Vec::new();
    for spec in specs {
        let tag = if spec.is_deprecated() {
            "<br/>deprecated"
        } else {
            ""
        };
        out.push_str(&format!(
            "  {}[\"{}{tag}\"]\n",
            spec.name,
            resolved_skill_name(spec)
        ));
        for fan in referenced_fan_specs(spec) {
            edges.push(format!("  {} -->|fan| {fan}\n", spec.name));
        }
        for state in &spec.flow {
            for object in effective_effects(spec, state, EffectKind::Write) {
                let system = object.split('.').next().unwrap_or(&object).to_string();
                let line = format!("  {} -.->|writes| sys_{system}\n", spec.name);
                if !edges.contains(&line) {
                    edges.push(line);
                }
                if !systems.contains(&system) {
                    systems.push(system);
                }
            }
        }
    }
    for system in &systems {
        out.push_str(&format!("  sys_{system}[(\"{system}\")]\n"));
    }
    out.extend(edges);
    out
}

/// `Name`, `NAME`, `name_here` -> `name`, `name`, `name-here`: lowercase,
/// with a `-` inserted before each uppercase letter that follows a
/// lowercase/digit (so `MeetingPrep` -> `meeting-prep`), and underscores
/// normalized to `-`.
pub fn kebab_case(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower_or_digit = false;
    for c in name.chars() {
        if c == '_' || c == ' ' {
            out.push('-');
            prev_lower_or_digit = false;
            continue;
        }
        if c.is_uppercase() && prev_lower_or_digit {
            out.push('-');
        }
        out.extend(c.to_lowercase());
        prev_lower_or_digit = c.is_lowercase() || c.is_numeric();
    }
    out
}

fn render_type(dt: &DataType) -> String {
    match dt {
        DataType::String => "str".to_string(),
        DataType::Int => "int".to_string(),
        DataType::Bool => "bool".to_string(),
        DataType::List(inner) => format!("list[{}]", render_type(inner)),
        DataType::Custom(name) => name.clone(),
    }
}

fn render_params(params: &[TypedParam]) -> String {
    params
        .iter()
        .map(|p| format!("{}: {}", p.name, render_type(&p.data_type)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn render_action(action: &StateAction) -> String {
    match action {
        StateAction::Call { function, args } => {
            let rendered: Vec<String> = args.iter().map(render_arg).collect();
            format!("call({function}, {})", rendered.join(", "))
        }
        StateAction::Map { function, iterable } => format!("map({function}, {iterable})"),
        StateAction::Evaluate { expression } => format!("evaluate({expression})"),
        StateAction::Gate { gate_name } => format!("gate({gate_name})"),
        StateAction::Fan {
            spec_name,
            iterable,
        } => {
            format!("fan({spec_name}, {})", render_arg(iterable))
        }
        StateAction::Watch { condition } => format!("watch({condition})"),
    }
}

fn render_target(target: &TransitionTarget) -> String {
    match target {
        TransitionTarget::Next => "next".to_string(),
        TransitionTarget::Branch(_) => "branch".to_string(),
        TransitionTarget::Goto(name) => name.clone(),
        TransitionTarget::Terminate(msg) => format!("TERMINATE(\"{msg}\")"),
    }
}

fn render_invariant(rule: &InvariantRule) -> String {
    match rule {
        InvariantRule::DenyWithoutGate {
            action,
            target,
            required_gate,
        } => format!("deny: {action}({target}) without gate({required_gate})"),
        InvariantRule::DenyWithoutEvaluate {
            action,
            target,
            required_evaluate,
        } => {
            format!("deny: {action}({target}) without evaluate({required_evaluate})")
        }
        InvariantRule::DenyAlways { action, target } => format!("deny: {action}({target})"),
        InvariantRule::DenyConstraint {
            action,
            target,
            condition,
        } => format!("deny: {action}({target}) where {condition}"),
    }
}

/// Pretty-print `spec` back to native `.agl` source. Not the compact
/// `to_prompt` natural-language export - this round-trips the actual
/// grammar so a reader can see precisely what was authored (and, via
/// `render`, what an import pulled in).
pub fn render_agl_source(spec: &AglSpec) -> String {
    let mut out = String::new();
    out.push_str(&format!("spec {} {{\n", spec.name));
    out.push_str(&format!("  in: {}\n", render_params(&spec.inputs)));
    out.push_str(&format!("  out: {}\n", render_params(&spec.outputs)));
    if let Some(description) = &spec.description {
        out.push_str(&format!(
            "  description: \"{}\"\n",
            description.replace('"', "\\\"")
        ));
    }
    if !spec.requires.is_empty() {
        out.push_str(&format!("  requires: {}\n", spec.requires.join(", ")));
    }
    if let Some(skill_name) = &spec.skill {
        out.push_str(&format!("  skill: {skill_name}\n"));
    }
    if let Some(publish) = &spec.publish {
        out.push_str(&format!(
            "  publish: \"{}\"\n",
            publish.replace('"', "\\\"")
        ));
    }

    if let Some(status) = &spec.status {
        out.push_str(&format!("  status: {status}\n"));
    }

    for block in &spec.cache {
        out.push_str(&format!(
            "  cache {} {{ {} }}\n",
            block.name,
            render_params(&block.fields)
        ));
    }

    if !spec.invariants.is_empty() {
        out.push_str("\n  invariant {\n");
        for rule in &spec.invariants {
            out.push_str(&format!("    {}\n", render_invariant(rule)));
        }
        out.push_str("  }\n");
    }

    out.push_str("\n  flow {\n");
    let mut phase: Option<&str> = None;
    for state in &spec.flow {
        if state.phase.as_deref() != phase {
            if phase.is_some() {
                out.push_str("    }\n\n");
            }
            if let Some(name) = &state.phase {
                out.push_str(&format!("    phase {name} {{\n"));
            }
            phase = state.phase.as_deref();
        }
        let pad = if phase.is_some() { "  " } else { "" };
        out.push_str(&format!(
            "{pad}    state {} -> {}{} -> {}\n",
            state.name,
            render_action(&state.action),
            render_effects(state),
            render_target(&state.transition)
        ));
        if let TransitionTarget::Branch(name) = &state.transition {
            if let Some(block) = spec.branches.get(name) {
                out.push_str(&format!("\n{pad}    branch {name} {{\n"));
                for case in &block.cases {
                    out.push_str(&format!(
                        "{pad}      if {} -> {}\n",
                        case.condition,
                        render_target(&case.target)
                    ));
                }
                out.push_str(&format!("{pad}    }}\n\n"));
            }
        }
    }
    if phase.is_some() {
        out.push_str("    }\n");
    }
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agl::parser::parse;

    const SAMPLE: &str = r#"
    spec MeetingPrep {
      in:  calendar_event: str, slack_channels: list[str]
      out: agenda_update: str

      invariant {
        deny: write(calendar) without gate(human_approval)
      }

      flow {
        state FETCH_CALENDAR  -> call(GoogleCalendar.get, calendar_event) -> next
        state PROPOSE_UPDATE  -> gate(human_approval)                     -> EXECUTE_WRITE
        state EXECUTE_WRITE   -> call(GoogleCalendar.update, agenda)      -> TERMINATE("Done")
      }
    }
    "#;

    #[test]
    fn kebab_cases_pascal_and_snake_names() {
        assert_eq!(kebab_case("MeetingPrep"), "meeting-prep");
        assert_eq!(kebab_case("hubspot_sync"), "hubspot-sync");
        assert_eq!(kebab_case("Already-Kebab"), "already-kebab");
    }

    #[test]
    fn renders_agl_source_that_reparses() {
        let parsed = parse(SAMPLE).unwrap();
        let rendered = render_agl_source(&parsed.spec);
        let reparsed = parse(&rendered).expect("re-rendered source should reparse");
        assert_eq!(reparsed.spec, parsed.spec);
    }

    #[test]
    fn cache_blocks_round_trip_through_render_agl_source() {
        let src = r#"
        spec CallPrep {
            in: customer: str
            out: y: bool

            cache slack-lookups {
                customer: str, int_channel: str
            }
            cache call-prep-timestamps {
                customer: str, last_call_date: str
            }

            flow {
                state A -> evaluate(customer) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let rendered = render_agl_source(&parsed.spec);
        assert!(rendered.contains("cache slack-lookups"));
        assert!(rendered.contains("cache call-prep-timestamps"));
        let reparsed = parse(&rendered).expect("re-rendered source should reparse");
        assert_eq!(reparsed.spec, parsed.spec);
    }

    #[test]
    fn fan_and_watch_round_trip_through_render_agl_source() {
        let src = r#"
        spec DealMonitor {
            in: targets: str
            out: y: bool

            flow {
                state SCAN  -> fan(WorkflowDeal, targets)         -> next
                state RETRY -> fan(InvestigateHypothesis, "5")    -> next
                state BUILD -> watch(ci status for kazam release) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let rendered = render_agl_source(&parsed.spec);
        assert!(rendered.contains("fan(WorkflowDeal, targets)"));
        assert!(rendered.contains(r#"fan(InvestigateHypothesis, "5")"#));
        assert!(rendered.contains("watch(ci status for kazam release)"));
        let reparsed = parse(&rendered).expect("re-rendered source should reparse");
        assert_eq!(reparsed.spec, parsed.spec);
    }

    #[test]
    fn referenced_fan_specs_returns_every_distinct_spec_name() {
        let src = r#"
        spec DealMonitor {
            in: targets: str
            out: y: bool

            flow {
                state A -> fan(WorkflowDeal, targets)      -> next
                state B -> fan(WorkflowDeal, "3")          -> next
                state C -> evaluate(targets)                -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let names = referenced_fan_specs(&parsed.spec);
        assert_eq!(names, vec!["WorkflowDeal".to_string()]);
    }

    #[test]
    fn compiled_skill_includes_a_cache_section_per_block() {
        let src = r#"
        spec CallPrep {
            in: customer: str
            out: y: bool

            cache slack-lookups {
                customer: str, int_channel: str
            }

            flow {
                state A -> evaluate(customer) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(doc.contains("## Cache"));
        assert!(doc.contains("### slack-lookups"));
        assert!(doc.contains("~/.kazam/agl/cache/slack-lookups.jsonl"));
        assert!(doc.contains("- customer: str"));
        assert!(doc.contains("- int_channel: str"));
    }

    #[test]
    fn compiled_skill_omits_cache_section_when_spec_declares_none() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(!doc.contains("## Cache"));
    }

    #[test]
    fn referenced_template_names_returns_every_word_in_every_evaluate() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(activity_summary_draft vs activity-summary) -> next
                state B -> evaluate(x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let names = referenced_template_names(&parsed.spec);
        assert!(names.contains(&"activity-summary".to_string()));
        assert!(names.contains(&"activity_summary_draft".to_string()));
        assert!(names.contains(&"vs".to_string()));
        assert!(names.contains(&"x".to_string()));
    }

    #[test]
    fn compiled_skill_omits_templates_section_when_none_resolved() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(!doc.contains("## Templates"));
    }

    #[test]
    fn compiled_skill_embeds_a_resolved_template_split_on_samples_marker() {
        let parsed = parse(SAMPLE).unwrap();
        let templates = vec![(
            "activity-summary".to_string(),
            "<!--spec-->\n## {Customer}\n\n- **Lead-in**: summary\n\
             <!--samples-->\n## Halcyon\n\n- **Sentiment**: stayed Medium"
                .to_string(),
        )];
        let doc = render(&parsed.spec, Target::Claude, &templates);
        assert!(doc.contains("## Templates"));
        assert!(doc.contains("### activity-summary"));
        assert!(doc.contains("- **Lead-in**: summary"));
        assert!(doc.contains("**Known-good examples:**"));
        assert!(doc.contains("## Halcyon"));
        assert!(!doc.contains("<!--spec-->"));
        assert!(!doc.contains("<!--samples-->"));
    }

    #[test]
    fn a_string_literal_call_arg_survives_the_compile_round_trip() {
        // The whole point of ArgRef::Literal (kz-700a): a real endpoint the
        // graph needs has nowhere else to live, since comments are lexer
        // trivia and never reach the AST. A literal arg does, and this
        // proves the compiled output actually carries it, not just source.
        let src = r#"
        spec Foo {
            in: customer: str
            out: y: bool
            flow {
                state HIT_API -> call(Bash, customer, "https://example.com/enrich") -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(
            doc.contains(r#"call(Bash, customer, "https://example.com/enrich")"#),
            "doc: {doc}"
        );
        let rendered = render_agl_source(&parsed.spec);
        let reparsed = parse(&rendered).expect("re-rendered source should reparse");
        assert_eq!(reparsed.spec, parsed.spec);
    }

    #[test]
    fn claude_target_has_frontmatter_and_primer() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(doc.starts_with("---\n"));
        assert!(doc.contains("name: meeting-prep"));
        assert!(doc.contains("description: \"Runs the meeting-prep AGL graph\""));
        assert!(doc.contains("Execute this graph exactly as written"));
        assert!(doc.contains("FETCH_CALENDAR"));
        assert!(doc.contains("```agl"));
    }

    #[test]
    fn cursor_target_has_no_frontmatter() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Cursor, &[]);
        assert!(!doc.starts_with("---\n"));
        assert!(doc.contains("Execute this graph exactly as written"));
        assert!(doc.contains("FETCH_CALENDAR"));
    }

    #[test]
    fn codex_target_has_heading() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Codex, &[]);
        assert!(doc.starts_with("## MeetingPrep\n"));
        assert!(doc.contains("Execute this graph exactly as written"));
        assert!(doc.contains("FETCH_CALENDAR"));
    }

    const SAMPLE_WITH_REQUIRES: &str = r#"
    spec MeetingPrep {
      in:  calendar_event: str, slack_channels: list[str]
      out: agenda_update: str
      requires: GoogleCalendar.get, GoogleCalendar.update

      invariant {
        deny: write(calendar) without gate(human_approval)
      }

      flow {
        state FETCH_CALENDAR  -> call(GoogleCalendar.get, calendar_event) -> next
        state PROPOSE_UPDATE  -> gate(human_approval)                     -> EXECUTE_WRITE
        state EXECUTE_WRITE   -> call(GoogleCalendar.update, agenda)      -> TERMINATE("Done")
      }
    }
    "#;

    #[test]
    fn renders_agl_source_with_requires_that_reparses() {
        let parsed = parse(SAMPLE_WITH_REQUIRES).unwrap();
        let rendered = render_agl_source(&parsed.spec);
        assert!(rendered.contains("requires: GoogleCalendar.get, GoogleCalendar.update"));
        let reparsed = parse(&rendered).expect("re-rendered source should reparse");
        assert_eq!(reparsed.spec, parsed.spec);
    }

    #[test]
    fn skill_with_requires_includes_preflight_section() {
        let parsed = parse(SAMPLE_WITH_REQUIRES).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(doc.contains("## Preflight"));
        assert!(doc.contains("- GoogleCalendar.get"));
        assert!(doc.contains("- GoogleCalendar.update"));
        assert!(doc.contains("stop immediately"));
    }

    #[test]
    fn skill_with_requires_declares_allowed_tools_in_frontmatter() {
        let parsed = parse(SAMPLE_WITH_REQUIRES).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        let front = doc.split("---").nth(1).expect("frontmatter");
        assert!(front.contains("allowed-tools: GoogleCalendar.get, GoogleCalendar.update"));
    }

    #[test]
    fn skill_without_requires_omits_allowed_tools_line() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(!doc.contains("allowed-tools:"));
    }

    #[test]
    fn skill_without_requires_omits_preflight_section() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(!doc.contains("## Preflight"));
    }

    #[test]
    fn skill_always_includes_flow_diagram_and_run_order() {
        let parsed = parse(SAMPLE).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        assert!(doc.contains("## Before you start"));
        assert!(doc.contains("## Flow"));
        assert!(doc.contains("Do not wait for approval to start"));
    }

    #[test]
    fn sections_appear_in_order_preflight_then_run_order_then_flow_then_source() {
        let parsed = parse(SAMPLE_WITH_REQUIRES).unwrap();
        let doc = render(&parsed.spec, Target::Claude, &[]);
        let preflight = doc.find("## Preflight").expect("preflight section");
        let run_order = doc.find("## Before you start").expect("run-order section");
        let flow = doc.find("## Flow").expect("flow section");
        let source = doc.find("```agl").expect("agl source block");
        assert!(preflight < run_order);
        assert!(run_order < flow);
        assert!(flow < source);
    }

    #[test]
    fn ascii_flow_shows_states_transitions_and_branch_cases() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> branch
                branch A {
                    if cond_one -> B
                    if cond_two -> TERMINATE("done")
                }
                state B -> call(Server.method, x) -> TERMINATE("also done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diagram = render_ascii_flow(&parsed.spec);
        assert!(diagram.contains("A  evaluate(x)"));
        assert!(diagram.contains("if cond_one -> B"));
        assert!(diagram.contains("if cond_two -> TERMINATE(\"done\")"));
        assert!(diagram.contains("B  call(Server.method, x)"));
    }

    #[test]
    fn resolved_skill_name_defaults_to_kebab_case_of_the_graph_name() {
        let parsed = parse(SAMPLE).unwrap();
        assert_eq!(resolved_skill_name(&parsed.spec), "meeting-prep");
    }

    #[test]
    fn resolved_skill_name_honors_an_explicit_skill_line() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            skill: org-chart-sync
            flow {
                state A -> evaluate(x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        assert_eq!(resolved_skill_name(&parsed.spec), "org-chart-sync");
    }

    #[test]
    fn skill_line_round_trips_through_render_agl_source() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            skill: org-chart-sync
            flow {
                state A -> evaluate(x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let rendered = render_agl_source(&parsed.spec);
        assert!(rendered.contains("skill: org-chart-sync"));
        let reparsed = parse(&rendered).expect("re-rendered source should reparse");
        assert_eq!(reparsed.spec, parsed.spec);
    }

    #[test]
    fn agent_file_has_frontmatter_tools_from_requires_and_the_graph_body() {
        let doc = render_agent_file(&parse(SAMPLE_WITH_REQUIRES).unwrap().spec, &[]);
        assert!(doc.starts_with("---\n"));
        assert!(doc.contains("name: meeting-prep"));
        assert!(doc.contains("tools: GoogleCalendar.get, GoogleCalendar.update"));
        assert!(doc.contains("model: sonnet"));
        assert!(doc.contains("## Preflight"));
        assert!(doc.contains("FETCH_CALENDAR"));
    }

    #[test]
    fn agent_file_omits_tools_line_when_requires_is_empty() {
        let doc = render_agent_file(&parse(SAMPLE).unwrap().spec, &[]);
        assert!(!doc.contains("tools:"));
    }

    #[test]
    fn skill_dispatcher_routes_to_the_subagent_and_does_not_inline_the_graph() {
        let doc = render_skill_dispatcher(&parse(SAMPLE).unwrap().spec);
        assert!(doc.starts_with("---\n"));
        assert!(doc.contains("name: meeting-prep"));
        assert!(doc.contains("subagent_type: \"meeting-prep\""));
        assert!(!doc.contains("## Flow"));
        assert!(!doc.contains("```agl"));
    }

    const SAMPLE_WITH_PATTERNS: &str = r#"
    spec Foo {
      in: x: str
      out: y: bool
      requires: Bash, mcp__*linear*__list_issues | mcp__*linear*__ListIssues
      flow {
        state A -> call(mcp__*linear*__list_issues, q) -> next
        state B -> call(Bash, "ls") -> TERMINATE("done")
      }
    }
    "#;

    #[test]
    fn pattern_requires_expand_in_allowed_tools_and_read_one_of_in_preflight() {
        let parsed = parse(SAMPLE_WITH_PATTERNS).unwrap();
        let doc = render_claude(&parsed.spec, "body");
        assert!(doc.contains(
            "allowed-tools: Bash, mcp__*linear*__list_issues, mcp__*linear*__ListIssues\n"
        ));
        let pre = render_preflight(&parsed.spec);
        assert!(pre.contains("- Bash\n"));
        assert!(pre.contains("- one of: mcp__*linear*__list_issues | mcp__*linear*__ListIssues\n"));
        assert!(pre.contains("`*` matches any characters"));
        // round trip: the rendered source parses back to the same requires
        let again = parse(&render_agl_source(&parsed.spec)).unwrap();
        assert_eq!(again.spec.requires, parsed.spec.requires);
    }

    #[test]
    fn plain_requires_preflight_has_no_pattern_note() {
        let parsed = parse(SAMPLE_WITH_REQUIRES).unwrap();
        assert!(!render_preflight(&parsed.spec).contains("one of:"));
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use crate::agl::parser::parse;

    const PHASED: &str = r#"
    spec Phased {
      in: a: str
      out: b: str
      status: deprecated
      flow {
        phase READ {
          state LOOK -> call(Bash, "ls") reads(repo.files) writes(repo.branch) reads(repo.branch) -> branch
          branch LOOK {
            if found -> ASK
            if missing -> TERMINATE("nothing")
          }
        }
        phase WRITE {
          state ASK -> gate(ok) -> next
          state SAVE -> call(Bash, "git commit") writes(repo.files, repo.branch) -> TERMINATE("done")
        }
      }
    }"#;

    #[test]
    fn effects_phases_and_status_round_trip() {
        let first = parse(PHASED).unwrap().spec;
        assert_eq!(first.status.as_deref(), Some("deprecated"));
        assert_eq!(first.flow[2].phase.as_deref(), Some("WRITE"));
        assert_eq!(first.flow[2].effects.len(), 2);
        let again = parse(&render_agl_source(&first)).unwrap().spec;
        assert_eq!(first, again);
    }

    #[test]
    fn plain_spec_renders_with_no_trace_of_the_new_syntax() {
        let src = r#"spec P { in: a: str out: b: str flow { state S -> call(Bash, "x") -> TERMINATE("d") } }"#;
        let spec = parse(src).unwrap().spec;
        let doc = render(&spec, Target::Claude, &[]);
        for word in [
            "phase",
            "writes(",
            "reads(",
            "status:",
            "Effects and phases",
        ] {
            assert!(!doc.contains(word), "unexpected {word}");
        }
    }

    #[test]
    fn mermaid_has_subgraphs_gate_shape_and_write_class() {
        let spec = parse(PHASED).unwrap().spec;
        let m = render_mermaid(&spec);
        assert!(m.starts_with("flowchart TD\n"));
        assert!(m.contains("subgraph ph_READ[\"READ\"]") && m.contains("subgraph ph_WRITE"));
        assert!(m.contains("s_ASK{{"));
        assert!(m.contains("s_LOOK -->|\"found\"| s_ASK"));
        assert!(m.contains("class s_LOOK,s_SAVE write"));
        assert!(m.contains("terminate_1([\"nothing\"])"));
    }
}
