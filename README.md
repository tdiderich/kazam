# Kazam

**Give coding agents a workspace that survives the chat.**

New session? Pick up where you left off instead of explaining the repo and the plan again. Kazam keeps your tasks, decisions, and codebase context in local files you can inspect.

## What you can do

- **[Find the right code faster.](docs/workflows.md#start-in-an-existing-repo)** Ask a question about your repo and get a short brief with relevant files and line numbers.
- **[Hand off work without losing context.](docs/workflows.md#task-tracking)** Save what changed, what’s blocked, and what to do next for you or the next agent.
- **[Turn repeatable work into reusable skills.](.claude/skills/kazam-agl/SKILL.md)** Write the steps and approval points once, then compile them for Claude Code, Cursor, or Codex.
- **[Show the result without reformatting it.](docs/workflows.md#show-a-chart-in-the-terminal-or-export-an-svg)** Use one YAML file to render a chart or diagram in the terminal, as an SVG, or on a page.
- **[Build docs your team can keep current.](docs/workflows.md#build-a-knowledge-site)** Publish static pages with review dates and a place for people to leave corrections.

## Get started

[Download Kazam](https://github.com/tdiderich/kazam/releases/tag/latest) or see the [install options](docs/workflows.md#install). Try a handoff from your repo:

```sh
kazam save "Fixed token validation" --next "Add a test for expired tokens"
# In the next session, from the same repo:
kazam load
```

The next session sees what changed and what to do next.

## For agents and deeper setup

Start with the [workflow guide](docs/workflows.md) to find examples and setup for each feature. Use the [CLI reference](docs/cli-reference.md) for flags, `kazam agents` for the [YAML authoring guide](AGENTS.md.template), or jump straight to the [AGL skill](.claude/skills/kazam-agl/SKILL.md) or [visualization skill](.claude/skills/kazam-viz/SKILL.md).

## Open-source Curata

[Curata OSS](https://github.com/tdiderich/curata) is an MIT-licensed Next.js dashboard for browsing, annotating, and managing Kazam pages. You can self-host it with Docker Compose.

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [MIT license](LICENSE)
