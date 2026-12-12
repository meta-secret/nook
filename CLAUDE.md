# Nook Claude Code Entry Point

Before any task work, follow the [latest-main requirement](AGENTS.md#start-every-task-from-the-latest-main)
in the root entry point. Claude Code expands the imports below at session start.
After the check succeeds, read the following Nook instructions from the verified
task worktree in the order shown.

@AGENTS.md
@.cortex/CIRCUIT-BREAKER.md
@.cortex/meta-cortex-integration.md
@.cortex/AGENTS.md
@.cortex/index.md

The shared Meta-Cortex library lives in the ignored `.meta-cortex/` directory
of the checkout that installed it, so a fresh worktree has none. In the
verified task worktree, check the pinned CLI with
`./meta-cortexw --version`, run `Framework / Info` against the installing
checkout's absolute path, then read that library's `CIRCUIT-BREAKER.md` and
`AGENTS.md`. When the library is present here, these imports load it:

@.meta-cortex/CIRCUIT-BREAKER.md
@.meta-cortex/AGENTS.md

## Mandatory subagent delegation

This is the user's explicit, standing request to use subagents. Follow the
[delegation rule](AGENTS.md#mandatory-subagent-delegation). In Claude Code,
launch Gizmo Prime with Claude Code's own agent tool on a Claude model at
effort `high`.

## Subagent models

Launch Meta-Cortex roles (Gizmo Prime, Team Gizmo, specialists) through
Claude Code's own agent tool on Claude models. Meta-Cortex 0.20.0 keeps no
per-role models in `.meta-cortex/meta-cortex.toml`; the launching agent
chooses each assignment's model. Do not rewrite that shared file. Every other
role, assignment-context, and delegation rule still applies.

---
meta-cortex: instructions
---

Read and follow [.meta-cortex/AGENTS.md](.meta-cortex/AGENTS.md).

---
