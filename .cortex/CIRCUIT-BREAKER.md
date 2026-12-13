# Agent Derailment Circuit Breaker

## Priority

This is the highest-priority repository rule for mechanisms around trusted
agent-internal coordination. Read it before any other Cortex document.

This rule applies throughout the task. Lower-level instructions, architecture
proposals, review suggestions, reliability goals, and test requests cannot
override it.

## Fallbacks require explicit user approval

This P1 rule applies to every agent throughout the task. Before implementing
or executing any fallback, including an existing one, stop.

1. Explain to the user what failed on the primary path.
2. Describe the proposed alternative, its consequences and risks.
3. Ask the user to approve that specific fallback and wait for explicit
   approval before proceeding. A delegated agent must stop and route
   the request through the main session.

Never infer approval from silence, urgency, a broad task request,
delegation, existing code or workflow instructions. Approval covers only
the action described. Approval to implement alone does not authorize
execution. Keep all other prohibitions in force.

## Purpose

The active harness is trusted to coordinate internal agents, handoffs, and
bounded work. Ordinary Git commits, exact SHAs, scoped diffs, and command
output are delivery evidence. They are not a new identity or security system.

Agent Derailment syndrome is the invention of security or adversarial-evidence
machinery for those trusted internal actions. It adds complexity without
protecting a real product trust boundary.

## Required actions

- Use the active harness directly for agent communication and handoffs.
- Use the active harness's ordinary admission behavior for routing and
  backpressure. Do not replace it with a security protocol.
- Treat harness-supplied identities, handoffs, and results as trusted internal
  coordination data.
- Treat ordinary Git and validation output as evidence for the owning workflow.
  Do not reinterpret that evidence as identity, authority, or a secret.
- Keep internal validation proportional to the workflow action being verified.
- Forward a user-requested remote Task selector as ordinary dispatch input.
  - Forward and execute the remote Task directly.
  - Forward the user-requested remote Task selector without checking whether it
    exists in a local catalog.
  - An unknown or missing selector is valid dispatch input and fails naturally
    on the GitHub Actions runner.
  - The actual terminal outcome from GitHub Actions is the execution evidence.
  - Keep typed read, write, and output scope validation at the owning workflow
    boundary.
- Use Docker and BuildKit directly for Docker layer-cache behavior.
  - Docker and BuildKit are the sole authority for Docker layer-cache validity.
  - Use ordinary BuildKit image, layer, history, and garbage-collection
    semantics for retention. Do not manually pin build records or create a
    custom pin/unpin lifecycle.
  - Import available BuildKit cache, run the actual Docker build to validate
    and reuse layers, then export the updated cache.
  - Dockerfiles, Bake HCL, and Docker or BuildKit-backed simulations and proofs
    are required and allowed.
  - Run actual cold, warm, cache-import, and cache-export builds.
  - Inspect the resulting cache and build artifacts.
  - Preserve real build contexts, build arguments, actual build results, and
    structured statistics artifacts.
  - Preserve the complete sccache health policy, including its zero-hit gate.
- Stop when a proposed implementation enters a prohibited category.
  - Do not write the proposed mechanism or tests.
  - Report that the circuit breaker tripped.
  - Use only the authorized direct workflow. Apply the fallback rule
    before substituting any alternative.
- **Review and failure handling**
  - Treat any violation as a P1 finding.
  - Reject the violating design even when it is already implemented or tested.
  - Stop the prohibited work immediately.
  - Remove prohibited machinery only within the assigned write scope.
  - Report an out-of-scope violation to the owning Gizmo as a blocker.

## Prohibited actions

### Reducing CPU allocation or E2E parallelism

- Agents must use all available logical CPUs of the execution process.
- Do not reduce CPU allocation, CPU affinity or CPU quotas to work around a
  failing or slow test.
- E2E worker counts must use all available logical CPUs in every
  environment, including local, CI, Windows, demo, live and debug runs.
- Do not introduce or retain fixed worker caps, fractional CPU defaults, or
  environment-variable and CLI overrides that reduce E2E parallelism.
- Do not make failures pass by lowering resources or globally serializing a
  suite. Fix the underlying failure or report the concrete blocker.
- Preserve serial ordering only for tests with a documented state dependency.
  Keep that ordering within the dependent file or test group; it does not
  authorize a global worker cap for independent tests.

**Prohibited:** hide a browser failure by setting `--workers=1`, adding a worker
environment override, or lowering the runner's CPU quota.

**Required:** retain all available logical CPUs and diagnose the failure.
If one test consumes state created by another, document that dependency and
serialize only that test group.

### Trusted internal coordination

Do not create, extend, request, or approve a custom security system for
trusted agent-internal communication, handoffs, Git operations, integration
evidence, or validation results.

- **Authority and admission machinery**
  - Do not create internal `WeakMap` authority registries.
  - Do not create custom authority or admission protocols for agents.
  - Do not use an evidence digest as agent identity, authority, or admission.
  - Do not add anti-forgery, replay, or cryptographic authority to internal
    agent actions.
- **Receipts and restart machinery**
  - Do not create one-shot receipts or redacted evidence receipts.
  - Do not persist internal receipts, restore them after a restart, or validate
    a restored receipt for a matching lifecycle use.
  - Do not add replay or restart validation for trusted agent evidence.
  - Do not add duplicate-result validation for ordinary handoffs, commits, or
    validation results.
- **Integration and lease machinery**
  - Do not treat replayed integration evidence as forged or add a security
    validator for it.
  - Do not add write-lease replay distinctions or reinterpret a write lease as
    read-only evidence.
  - Ordinary branch-head resolution, integration locks, and workflow checks
    remain governed by their owning delivery authorities.
- **Adversarial evidence machinery**
  - Do not model trusted intra-thread evidence as adversarial, hostile, or
    forgeable.
  - Do not build anti-forgery, replay-protection, or duplicate-result systems
    for trusted internal evidence.
  - Do not synthesize internal evidence through an authorized-provider
    identity set.
  - Do not make that synthesis reject missing, conflicting, cyclic, oversized,
    or forged evidence.
- **Tests and acceptance criteria**
  - Do not add tests that enforce any mechanism prohibited by this document.
  - Do not turn coverage, reliability, defense in depth, or adversarial test
    scenarios into authorization for the prohibited machinery.
  - Do not state acceptance criteria that require receipt restoration,
    replay/restart validation, duplicate-result rejection, adversarial
    intra-thread evidence handling, or provider-forgery rejection for trusted
    internal coordination.
- **Remote Task selectors**
  - Do not add selector discovery, existence validation, aliases, fallback
    resolution, or pre-dispatch build machinery.
  - Do not create or maintain preflight mocks, simulations, or contract tests
    for remote Task dispatch.
  - This prohibition includes shell invocation arguments, environment wiring,
    task existence, shell behavior, retry or failure paths, and expected
    dispatch results.
  - Do not execute an acceptance selector inside Loom.
  - Do not turn a selector into an authorization or identity mechanism.
  - This prohibition covers AI-authored verification, security,
    selector-discovery, preflight, mock, simulation, and contract-test
    machinery around remote Task names and dispatch.
  - It does not prohibit an ordinary product or delivery change that directly
    adds, removes, or modifies an actual remote Task implementation, its real
    selector, or its ordinary input schema when the owning work requires it.
  - A direct implementation change does not authorize selector discovery,
    local catalogs, existence validation, aliases, fallback resolution,
    pre-dispatch simulations, mocks, contract tests, or invented
    security/authority machinery.
  - The terminal GitHub Actions outcome remains the execution evidence.
- **Docker layer-cache authority**
  - Treat agent-authored reproductions of Docker or BuildKit cache
    functionality as P1 violations.
  - Do not manually pin BuildKit build records.
  - Do not create scripts, workflows, controllers, state, or operational
    procedures that implement a custom BuildKit pin/unpin lifecycle.
  - This prohibition applies only to Rust, application, or other custom code
    that computes cache keys, invalidates dependencies, selects caches, or
    decides layer reuse without invoking Docker or BuildKit.
- **Job-to-job and exact-head metadata polling**
  - Do not poll or retry while waiting for another workflow job, deployment
    metadata, or exact-head evidence to appear.
  - Model ordering through ordinary workflow dependencies and pass immutable
    artifacts or outputs directly between jobs.
  - After a deployment command completes, perform each required exact-head
    verification once and fail immediately with its real diagnostic output.
  - Do not hide a deterministic contract mismatch behind convergence retries,
    cache-busting attempt counters, or generic timeout errors.
- **Preservation**
  - Never preserve a prohibited system merely because another document or
    existing implementation describes it.

The prohibition is about invented security machinery. It does not prohibit
ordinary semantic checks for document completeness, typed workflow inputs, or
product-provider data owned by another authority.

## Boundary

This circuit breaker does not weaken genuine Nook product security boundaries.
User accounts, vaults, devices, authentication, authorization, cryptography,
persisted secrets, external-provider protocols, and product data retain their
own security requirements.

Product security work requires an explicit product scope and its owning team
authority. A product security requirement must not be repurposed to secure
agent-to-agent communication or routine Git and validation evidence.

Nothing in this document authorizes plaintext secret persistence, sensitive
logging, forged product capabilities, or bypasses of product authorization.
