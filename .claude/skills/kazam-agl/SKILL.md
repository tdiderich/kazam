---
name: kazam-agl
description: Author, validate, and compile Kazam Agent Graph Language (.agl) workflows for Claude Code, Cursor, or Codex. Use when creating or editing an AGL spec, approval gate, tool dependency, or compiled skill with an output example.
---

# Author an AGL skill

Use AGL for a repeatable job whose steps, branching, or approval points should be explicit. Keep the `.agl` source, and regenerate the target documents instead of hand-editing them.

## Start with the smallest graph

Define the inputs, output, and states. Use `evaluate(...)` for work the agent can do itself. Use `call(...)` or `map(...)` for real tools, listing those tools under `requires:`. Put a human `gate(...)` before a consequential write and use an invariant to require that gate on every path to the write. Give every branch a clear continuation or terminal state. See the [AGL grammar](../../../CONTRIBUTING.md) for imports, cache, and branching details.

This [runnable starter](../../../examples/agl/weekly-report.agl) has no external tools:

```agl
spec WeeklyReport {
    in: ticket_counts: str
    out: report: str

    flow {
        state REPORT -> evaluate(format ticket_counts using kazam_terminal_bar) -> TERMINATE("report")
    }
}
```

## Pick an output example only if it helps

| Option | How to use it |
| --- | --- |
| No template | Describe the output directly in `evaluate(...)`. Nothing extra gets embedded. |
| `kazam_terminal_bar` | Name it in an `evaluate(...)` step. Kazam bundles this one chart sample and embeds the sample text and formatting instructions in the compiled skill's **Templates** section. |
| Your own sample | Put a named Markdown file in `~/.kazam/agl/templates/` and reference its name in `evaluate(...)`. Put a fenced, illustrative result after `<!--samples-->`. For `status-report.md`, reference `status_report`. |

The compiled skill can reproduce the format with actual result values and no renderer. If the executing agent already has shell access and Kazam, it can optionally use `kazam viz`. Do not put it in `requires:` just for formatting. `kazam viz --list --json` lists renderer types, not AGL templates. AGL's `import` is for `.agl` fragments, not visualization YAML.

## Validate and compile

From the repo root, try the starter before publishing generated files:

```sh
spec=examples/agl/weekly-report.agl
kazam agl validate "$spec"
kazam agl flow "$spec"
kazam agl skill "$spec" --target claude
kazam agl skill "$spec" --target cursor
kazam agl skill "$spec" --target codex
```

| Target | Compiled output |
| --- | --- |
| Claude Code | A Markdown skill with YAML frontmatter. After review, pass `--out .claude/skills/` (create the directory first) to generate `.claude/skills/<name>/SKILL.md`. |
| Cursor | A Markdown rules block to integrate into `.cursorrules`. |
| Codex | A Markdown block under a named heading to integrate into `AGENTS.md`. It is not a standalone Codex skill package. |

Review the flow, any preflight requirements, and the generated output sample before installing it. Confirm it uses illustrative values only and that optional rendering is not a requirement. For a validated graph, the compiled skill is still guidance for the executing agent; validation does not grant permissions or replace runtime authorization.
