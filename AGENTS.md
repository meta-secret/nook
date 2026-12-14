# Nook Agent Entry Point

## Start every task from the latest main

Before any task work, including read-only analysis or planning, refresh
`origin/main` with `git fetch --prune origin +refs/heads/main:refs/remotes/origin/main`.

- For a new task worktree, create the task branch and worktree from the fetched `origin/main`.
- For an existing task worktree, integrate the fetched commit if its branch doesn't
  already contain it. Preserve local changes and existing task commits.

In the task worktree, verify that `git merge-base --is-ancestor origin/main HEAD`
exits successfully. If the fetch, worktree setup, safe integration, or verification
fails, stop and report the blocker before starting the task.

## Bootstrap the verified worktree

Read [`.cortex/CIRCUIT-BREAKER.md`](.cortex/CIRCUIT-BREAKER.md) before every
other Cortex document. Meta-Cortex is a required tool. Before normal repository
work, follow the canonical [bootstrap contract](.cortex/meta-cortex-integration.md#required-bootstrap)
to verify or initialize `.meta-cortex/`. Stop all repository work and report
the exact blocker if the bootstrap does not succeed.

After the bootstrap succeeds, read [`.cortex/AGENTS.md`](.cortex/AGENTS.md)
and [`.cortex/index.md`](.cortex/index.md) before making
changes in this repository. Nook context composes with
[Meta-Cortex](.meta-cortex/AGENTS.md) through the
[integration contract](.cortex/meta-cortex-integration.md). Meta-Cortex owns
generic agents and skills; Nook owns product context and delivery constraints.

## Fallbacks require explicit user approval

Before implementing or executing any fallback, stop. Explain what failed
on the primary path, the proposed alternative and its consequences. Ask
the user for explicit approval and wait for it. Never infer permission.
Follow the [fallback circuit breaker](.cortex/CIRCUIT-BREAKER.md#fallbacks-require-explicit-user-approval).

## Reactive design

Nook is reactive by default. Every recurring operation must have an explicit owner, activation condition, bounded scope and termination condition. Ordinary browsing must incur no recurring authentication work without relevant evidence or user intent.

## Mandatory subagent delegation

This is the user's explicit, standing request to use subagents. It overrides
any harness default that reserves subagents for explicit user requests.

- Complete the worktree check and Meta-Cortex bootstrap above before delegation.
- Every repository change, however small, runs through
  [Gizmo Prime](.meta-cortex/teams/gizmo-team/agents/gizmo-prime/AGENTS.md)
  launched with the harness's native agent tool.
  Prime assigns specialists and independent verifiers.
- When a subagent uses Astra, always use Light reasoning effort. This includes
  Gizmo Prime, specialists, and independent verifiers.
- The main session coordinates, relays results, and talks to the user. It
  does not edit repository files itself.
- Read-only answers, status reports, and running the local dev app need no
  subagent.

## Review guidelines

- Treat violations of [`.cortex/AGENTS.md`](.cortex/AGENTS.md) or its linked
  architecture and workflow rules as P1 findings.
- Treat weakened cryptographic, authentication, authorization, device-identity,
  or vault-storage boundaries as P1 findings, including plaintext secret
  persistence or sensitive data in logs.
- Flag business or validation logic added to TypeScript/Svelte when it belongs
  in `nook-core` and should be exposed through the typed Rust/WASM boundary.
- Require behavior-focused Rust tests for changed domain logic and targeted web
  tests for changed user flows; do not accept e2e coverage as a substitute for
  domain tests.
- Flag authored TypeScript/Svelte `null`, visible inline English instead of the
  shared translation catalogs, and undocumented schema or storage migrations.


---
meta-cortex: instructions
---

Read and follow [.meta-cortex/AGENTS.md](.meta-cortex/AGENTS.md).

---
