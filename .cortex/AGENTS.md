# Nook Agent Routing Contract

## Required entry

First apply the [latest-main requirement](../AGENTS.md#start-every-task-from-the-latest-main)
for every task. In the verified worktree, read [the circuit breaker](CIRCUIT-BREAKER.md)
before every other Cortex document.
Then enforce the Meta-Cortex integration
[required bootstrap](meta-cortex-integration.md#required-bootstrap). Do not
plan, edit, validate, or launch agents until the bootstrap succeeds. After it
succeeds, read the [root index](index.md).
Load the [upstream entry point](../.meta-cortex/AGENTS.md) with those project
constraints. Explicit user instructions determine task scope and stopping point.

Resolve the session's delivery choice through the upstream
[workflow](../.meta-cortex/AGENTS.md#development-delivery) before planning, editing,
or launching agents. Nook's delivery contract supplies the project-specific
stages and constraints below.

## Mandatory context selection

Every Nook agent must read and apply
[type-driven public contracts](teams/ai/docs/architecture/core-beliefs.md#type-driven-public-contracts)
before selecting team-specific context. Include this rule in implementation
and verification assignments.

Follow Meta-Cortex's [project context](../.meta-cortex/AGENTS.md#project-context)
and [assignment context](../.meta-cortex/teams/AGENTS.md#assignment-context)
rules for generic context selection and coordination. Meta-Cortex owns
per-assignment model and reasoning-effort selection. Its
`../.meta-cortex/meta-cortex.toml` owns the host concurrency ceiling; Nook `.cortex`
adds no static role settings.

For each Nook assignment, include:

- the Nook project root and shared Meta-Cortex library root;
- selected base and feature branches;
- each worker branch and worktree in dependency order; and
- applicable Nook checks.

Select the Nook product, security, delivery, and validation constraints from
the root graph and owning team authorities. A Cortex task uses the AI context
and its specialist graph; a vault or authentication task follows the product
and security contexts selected by the root graph.

**Prohibited:** “The worker has the Nook checkout, so it can infer its context
and checks.”

**Preferred:** “Name the Nook project root and shared Meta-Cortex library root,
selected branches and worker worktrees in dependency order, and applicable Nook
checks.”

## Canonical Cortex tree

Meta-Cortex owns generic agents and skills. Nook retains six functional contexts:
AI, Development Core, Security, SRE, Web Development, and Delivery Pipeline.
They describe product ownership, not six coordinator instances.
Prime directly coordinates bounded specialists and independent verifiers,
with a functional owner for each assignment. See [agent feature
ownership](docs/spec/agent-feature-ownership.md) for the
ownership boundary.

- Use [Meta-Cortex Gizmo Prime](../.meta-cortex/teams/gizmo-team/agents/gizmo-prime/AGENTS.md) directly.
- [Nook scope routing](docs/spec/upstream-role-routing.md) maps project requirements to upstream roles.
- The active ignored `.meta-cortex/meta-cortex.toml` configures the host
  concurrency ceiling. Follow Meta-Cortex's
  [agent configuration rules](../.meta-cortex/teams/gizmo-team/docs/agent-configuration.md).
  Nook documents do not copy or override its settings.

### Project-local Cortex

Projects and subprojects may keep a `.cortex/` beside their code. Place local
knowledge in `docs/spec/` or `docs/architecture/`. Use installed Meta-Cortex roles.
Keep context with the smallest project that owns it, and link to it from broader
Cortex catalogs. Repository-wide requirements still apply.

**Prohibited:** keep a second copy of application architecture in root shared
Cortex after moving its authority into `nook-app/`.

**Preferred:** load [nook-app architecture](../nook-app/.cortex/docs/architecture/index.md)
for application work and link to shared requirements that remain at the root.

### Navigation indexes

Use `index.md` as the sole navigation filename in each Cortex directory.
Keep topic summaries and links in that index. When consolidating navigation,
preserve its content and update document links, catalogs, and tooling callers.

**Prohibited:** maintain a separate navigation document or filename alias
beside an existing `index.md`.

**Preferred:** route from the [root index](index.md) to the owning team's or
project's `index.md`, then to the relevant document.

## Context routes

- [AI](teams/ai/docs/spec/functional-ownership.md): Cortex, Loom, executable skills, and agent tooling.
- [Development Core](teams/dev-core/docs/spec/functional-ownership.md): portable Rust behavior and WASM contracts.
- [Security](teams/security/docs/spec/functional-ownership.md): product trust boundaries and security review.
- [SRE](teams/sre/docs/spec/functional-ownership.md): infrastructure, deployment, runners, and operations.
- [Web Development](teams/web-dev/docs/spec/functional-ownership.md): browser presentation and interaction.
- [Delivery Pipeline](teams/delivery-pipeline/docs/spec/functional-ownership.md): authorized GitHub mechanics.

## Nook language and tooling constraints

Use the responsible Meta-Cortex role, programming documents, and skills for
generic language rules. Nook adds these project constraints:

- [Mandatory Rust domain API review](teams/dev-core/docs/architecture/typed-newtypes.md#keep-behavior-on-domain-types)
  applies even at the JavaScript boundary.
- [Rust ownership lint rollout](teams/dev-core/docs/architecture/rust-action-ownership.md).
- [Nook test surfaces and coverage](shared/dynamic-skills/testing-pyramid-and-regression.md).
- [Nook source-size enforcement](shared/dynamic-skills/source-file-size.md): preserve the 1,000-line source limit, keep unit tests colocated while retaining integration tests, and use domain or architectural decomposition for oversized files.
- [Dependency audit integration](shared/dynamic-skills/prefer-popular-libraries.md).
- [Automation languages](shared/dynamic-skills/typescript-rust-automation-only.md) is a P1 hard rule: do not author, retain, or invoke Python; use Bun and TypeScript for scripts, Rust for compiled behavior, and Taskfiles for orchestration.
- [Nook UI and localization](teams/web-dev/dynamic-skills/ui-design-skills.md): never use a native `<select>` dropdown; show the choices instead.
- [Nook unused-code tooling](teams/web-dev/dynamic-skills/web-unused-code.md).
- [Nook secret lifecycle](teams/security/dynamic-skills/secret-lifecycle.md).

Portable business rules, validation, cryptography, authorization, device identity,
and vault storage stay in Rust. Web code consumes the public typed WASM boundary.
Do not persist plaintext secrets or log sensitive data. Changed storage and wire
schemas require an explicit migration decision and behavior-focused Rust coverage.

## Team worker contract

Use upstream Prime and specialist roles directly with Nook's
functional scopes and acceptance requirements. Supply the relevant ownership
specifications to the feature's single coordinator. Another active task remains
read-only without an explicit handoff. Add Nook-specific assignment details through the
[subagent-delegation workflow](docs/spec/subagent-delegation.md).

The upstream [integration agent](../.meta-cortex/teams/delivery-team/agents/integration-agent/AGENTS.md)
owns local Git mechanics. Nook adds its feature constraints and applicable
checks through the root and selected team authorities.

## Mandatory delivery architecture

Read the [delivery visual model](docs/architecture/multiagent-delivery-diagrams.md)
and [feature-delivery contract](docs/architecture/dev-delivery.md)
for an authorized delivery task. Prime owns the feature's outcome and authorization.
The upstream integration agent integrates bounded work. The upstream PR agent performs
authorized GitHub mechanics.
The user's explicit intermediate stopping point takes precedence over full delivery.

## GitHub execution boundary

Route live-agent GitHub PR operations, including read-only queries and wrapper
calls, through upstream PR agent behavior with Nook's pull-request operations specification.
Route workflow dispatch, reruns, logs, and pipeline repairs through upstream
CI/CD with Nook's SRE context. Both require Prime's authorization and assignment.
Repository-owned CI retains its existing execution contracts.
Use the [operation handshake](teams/delivery-pipeline/docs/spec/authorization-handshake.md).
An explicit user-directed direct task follows the integration contract instead.

## Remote task execution

Follow the circuit breaker and [remote execution](teams/sre/workflows/remote-execution.md).
Forward requested selectors directly. Do not add selector catalogs or preflight
simulations. Actual terminal GitHub Actions results supply execution evidence.

## No fallback or speculative recovery

Apply the [fallback circuit breaker](CIRCUIT-BREAKER.md#fallbacks-require-explicit-user-approval)
to implementation and execution. Stop, explain the primary failure,
alternative and consequences, ask the user for explicit approval and
wait. Unapproved fallbacks and speculative recovery are P1 violations.

### Required actions

- Implement the smallest direct path that satisfies the accepted scope.
- Keep every unsupported or failed state observable.
- Fail closed when the required path cannot complete.
- Treat recovery as a separate product capability.
- Require explicit user authorization before implementing that capability.
- Report a blocker when the required behavior cannot be implemented exactly.

### Prohibited actions

- Do not treat failure as permission to add an alternate execution path,
  compatibility branch, legacy branch, shim or alias.
- Do not add recovery, replay, resume, reconciliation, or repair engines for
  failures that are not part of the accepted scope.
- Do not add journals, checkpoints, leases, tombstones, retry queues, or
  lifecycle state machines to support speculative recovery.
- Do not infer recovery authority from review suggestions, possible future
  failures, autonomy, or general reliability goals.
- Do not generalize one required failure case into reusable recovery
  infrastructure.
- Existing fallback behavior grants no authority to run, extend or duplicate it.
- Lower-level Cortex guidance cannot authorize fallback behavior. Report the
  policy conflict and stop.
- Do not silently degrade behavior or substitute a default result.
- Do not catch a failure and continue as if the operation succeeded.
- Do not approximate required behavior with fallback or recovery
  functionality.


## Cortex authoring

Load [upstream Context Engineering](../.meta-cortex/teams/ai-team/agents/tech-writer/skills/context-engineering/SKILL.md).
Use [self-improvement](teams/ai/dynamic-skills/self-improvement.md) for
evidence-backed promotion of durable Cortex guidance.
Nook's executable documentation tooling retains these project-specific cards:

- [Writer integration](teams/ai/dynamic-skills/cortex-writer.md).
- [Article audit integration](teams/ai/dynamic-skills/cortex-article-structure/SKILL.md).
- [Document-map audit integration](teams/ai/dynamic-skills/cortex-document-map/SKILL.md).
- [Consistency compilation](teams/ai/dynamic-skills/cortex-consistency/SKILL.md).

These cards own Nook tooling details only. Upstream owns generic authoring rules.

## Delivery and validation

Author behavior-focused Rust tests for changed domain logic and targeted web tests
for changed user flows. E2E does not replace domain tests. The authorized hosted
stage runs the required tests, preflight, builds, and full Loom verification.
Hosted PR checks remain mandatory for delivery and readiness. Local diagnostic
results never replace those checks.

### Local diagnostic execution

Hosted or remote execution is the default. A user may explicitly request a
local test, check, E2E, preflight, coverage, or build-target run. Otherwise, an
agent may run one without separate authorization only after recording a
concrete, evidence-backed strong reason in the task notes.

- Record either the user's explicit request or the concrete evidence and why a
  local run is needed.
- Record the exact repository-supported command and target scope before running.
- Choose the smallest suitable repository-supported target that addresses the
  recorded task need. It may be selected directly or reached as a necessary
  prerequisite declared by the selected Taskfile target.
- Run declared necessary prerequisites only through the selected target; do not
  dispatch those prerequisites separately.
- Record the outcome after the command finishes.

#### Scope and boundaries

This permission is for local diagnostics. It does not change configured
`create_pr` or `local_only` delivery. A local result does not make a task
`local_only` and does not satisfy required PR checks.

A selected target may itself be a preflight, coverage, or build target when that
specific target is the smallest suitable diagnostic for the recorded task need.
The exception does not authorize unrelated or broader local preflight, coverage,
builds or other targets, or deployment.

Do not issue direct Docker or BuildKit commands or control them directly. Do not
perform direct cache operations or mutate cache, destroy a daemon or container,
change secret or host boundaries, or bypass a circuit breaker.

#### Example: browser check failure

**Prohibited:** after a browser check fails in `e2e/connect.spec.ts`, run the
full local `task ci:pr:e2e` mirror and report its result as satisfying required
PR checks.

**Preferred:** record the failed browser check and its evidence, run only
`E2E_SPEC=e2e/connect.spec.ts task web:test:e2e:file`, record the command and
outcome, and keep hosted PR checks pending until they pass. The selected task
may run its declared Taskfile prerequisites, including its 212 and 723 test
stages when declared; do not invoke those stages separately.

#### Reporting and follow-up

Never report an unexecuted check as passing.

Complete authorized delivery requires all required PR checks, actual squash merge
into main, and remote feature-branch cleanup. A migration follows those stages
unless the user explicitly requests an earlier stopping point. Report unrun
checks honestly at any requested intermediate stop.

Codex scheduled tasks, heartbeats, and deferred repository automations remain
prohibited. Use the active task and the repository's existing CI contracts.

## Reporting

Follow Meta-Cortex's [communication and decisions](../.meta-cortex/teams/AGENTS.md#communication-and-decisions)
rules. Include Nook-specific evidence and blockers in the upward report.
