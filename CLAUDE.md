# Nook Claude Code Entry Point

Claude Code loads this file at session start and expands the imports below.
[`AGENTS.md`](AGENTS.md) remains the single entry authority; this file only
makes its required reading load in the order it prescribes.

@AGENTS.md
@.cortex/CIRCUIT-BREAKER.md
@.cortex/meta-cortex-integration.md
@.cortex/AGENTS.md
@.cortex/index.md

The shared Meta-Cortex library lives in the ignored `.meta-cortex/` directory
of the checkout that installed it, so a fresh worktree has none. Before
repository work in a worktree, verify the pinned CLI with
`./meta-cortexw --version`, run `Framework / Info` against the installing
checkout's absolute path, then read that library's `CIRCUIT-BREAKER.md` and
`AGENTS.md`. When the library is present here, these imports load it:

@.meta-cortex/CIRCUIT-BREAKER.md
@.meta-cortex/AGENTS.md

## Mandatory subagent delegation

This is the user's explicit, standing request to use subagents. It satisfies
any harness default that reserves the agent tool for explicit user requests.

- Before any repository work, complete the Meta-Cortex bootstrap above.
- Every repository change, however small, runs through Gizmo Prime launched
  with Claude Code's agent tool at effort `high`. Prime assigns specialists
  and independent verifiers under the Meta-Cortex workflow.
- The main session coordinates, relays results, and talks to the user. It
  does not edit repository files itself.
- Read-only answers, status reports, and running the local dev app need no
  subagent.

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
