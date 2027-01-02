# Core Beliefs: Agent-First Operating Principles

## Overview

These are the core engineering beliefs that guide the development of Nook. Because this codebase is primarily managed and developed by AI agents, we optimize our structures, documentation, and tooling for agentic clarity and mechanical enforcement.

---

## Design mobile first and adapt to desktop

Design every Nook interaction for a narrow screen first. A person must
be able to complete the task there. Use extra space to keep related
information in view, shorten navigation and support efficient keyboard use.
Keep a single reactive flow across layouts so resizing preserves ongoing work.
Apply the [adaptive UI rules](../../../web-dev/dynamic-skills/ui-design-skills.md#adaptive-layout)
to new screens and changes to existing ones.

## 1. Optimize for AI Legibility First

- **Context is scarce:** Large, monolithic documentation files crowd out active code and task context.
- Repository documentation should follow **progressive disclosure**.
- Use a small, stable entry point (`AGENTS.md`) that points to deeper, structured documents only when needed.
- **Locality & Discoverability:** Code structure should be self-revealing.
- If an architecture choice or decision is not captured in the repository, it does not exist for the agent.
- Hidden context includes chat transcripts, PR comments, and external docs.

## 2. Enforce Invariants Mechanically, Don't Micromanage Implementations

- **System of Checks:** We do not tell agents to "try harder" or rely on prose instructions to enforce rules.
- We write automated checks that fail early and loud.
- Checks include linters, formatting rules, unit tests, Svelte diagnostics, Knip unused-code detection, and jscpd clone detection.
- **Actionable Failures:** When a script or test fails, the output must be clear.
- It must offer actionable remediation instructions so the agent can self-correct immediately.
- **Fix the finding:** A failing Knip, jscpd, lint, test, coverage, or CI gate is a required fix in the same task.
- It is not a license to raise thresholds, add authored-code ignores, or defer.
- See [quality.md § Fix check findings](../../../sre/workflows/quality.md#fix-check-findings--not-silence-them).

## 3. Strict boundaries & Parse at the Boundary

- **No YOLO Data Probing:** We avoid guessing data shapes or traversing weakly-typed objects.
- Data must be parsed and validated at the system boundary.
- Example: when passing data between Rust and JS/Svelte.
- **Predictable Structure:** Each package has a strict layer of responsibility.
- Shared dependency-light application primitives flow from `nook-app-common` into portable auth/domain crates.
- Then through `nook-core` (Rust logic) ➔ `nook-wasm` (bindgen) ➔ `nook-web` (UI).
- Any cross-layer leakage is disallowed.

### Type-driven public contracts

Give distinct domain values distinct types so human and AI callers can read
their obligations from the signature.

- In all Nook Rust code, represent [closed sets](../../../dev-core/docs/architecture/typed-newtypes.md#closed-sets-in-rust)
  with enums, including inside private code. Compare variants directly.
  For discriminated payloads, derive Serde on the enum and let its tag
  select the payload. Keep wire spellings at the boundary.
- Follow [typed Rust outcomes](../../../dev-core/docs/architecture/typed-newtypes.md#typed-outcomes-in-rust)
  when validating inputs or deciding which outcomes may share a response.
- Apply [typed Rust errors](../../../dev-core/docs/architecture/typed-newtypes.md#typed-errors-in-rust)
  to production code, including build scripts and tools. Keep `anyhow`
  in tests only.
- First [reject raw extraction from domain values](../../../dev-core/docs/architecture/typed-newtypes.md#keep-behavior-on-domain-types).
  Then apply the [mandatory Rust conversion review](../../../dev-core/docs/architecture/typed-newtypes.md#use-from-and-tryfrom-for-conversions)
  to every authored Rust function, including private helpers and constructors.
- Put state-specific data on its enum variant, such as a rejection reason
  on `Rejected`. Use Rust typestate for legal transitions. For example,
  expose `submit(self)` only on `Request<Draft>` and return `Request<Submitted>`.
- Check cross-field invariants at the boundary. A constructor can check that
  a requested count fits within the available count, then return a value with
  private fields so callers can reuse that validated relationship.

When policy determines which result a caller may use, carry it in the result
type. In this illustrative Rust interface, `SmallerIdWins` and `LargerIdWins`
implement `TieBreak`. The log module constructs `MergedLog<P>` during merge.

```rust
trait LogApi {
    fn merge<P: TieBreak>(left: &Log, right: &Log) -> MergedLog<P>;
    fn publish(log: MergedLog<SmallerIdWins>);
}
```

- Rust rejects passing a `MergedLog<LargerIdWins>` to `publish`. Skip tests
  for calls that the types make impossible.
- The type records the chosen policy. Reversing a private comparison can
  still return the wrong winner with the same signature. Test a real tie
  between two different event IDs. Assert the winning ID under each policy.
  Check determinism by repeating the merge with identical inputs.
- Validate incoming wire logs before constructing domain values. Exercise
  malformed event IDs and actual storage failures at the boundary. Run
  affected consumer contract tests when observable behavior changes.

- For durable Rust types, follow the
  [persisted type rules](../../../../../nook-app/nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#rules-for-persisted-types).
  Check each independently versioned child and its storage adapter.
  Verify mixed-version reads where supported. Document the reason
  for any frozen encoding.

## 4. Centralize Tooling behind a Single Command Surface

- **Task runner as the API:** We use Taskfile as the single interface for all development tasks.
- Root `Taskfile.yml` is the repo entrypoint.
- App tasks live in `nook-app/Taskfile.yml`.
- App-wide tasks live in `nook-app/Taskfile.yml`; CI tasks in `nook-app/ci/Taskfile.yml`.
- Docker tasks live in `nook-app/nook-platform/docker/Taskfile.yml` and `nook-app/nook-web/docker/Taskfile.yml`.
- Web-family tasks live in `nook-app/nook-web/Taskfile.yml` and `nook-web-extension/Taskfile.yml`.
- Agents do not run raw compiler, bundler, or environment commands.
- Required hosted PR checks remain mandatory for feature readiness. Follow the
  root [delivery and validation policy](../../../../AGENTS.md#delivery-and-validation)
  for any local test, check, or E2E diagnostic; local results do not replace
  hosted evidence.
- Author behavior tests and retain their required PR-check execution.
- Routine local feedback remains scoped rustfmt and bounded inexpensive TS diagnostics.
- Follow the [dev contract](../../../../docs/architecture/dev-delivery.md).

## 5. Pay Down Tech Debt Continuously

- **Technical Debt is High-Interest:** Stale dependencies, unpinned versions, and deprecated configurations are treated as bugs.
- We pay down minor technical debt continuously in small increments.
- We do not let it compound into large, disruptive refactoring jobs.

## 6. Maximize Reuse via Rust

- **Rust-First Domain Assets:** Domain rules live in their portable Rust owner (`nook-auth2` or `nook-core`).
- Features own their categorized English and Russian messages. The portable `nook-i18n` crate assembles the bundled catalogs and provides translation utilities.
- We plan to build CLI tools and mobile clients in the future.
- Implementing these features in Rust ensures they can be shared across platforms.
- Relying on TypeScript or other frontend-specific implementations for domain logic or localized resources makes sharing impossible.

## 7. Close Every Task Concisely

- Report the outcome once with essential evidence and unresolved blockers.
- Keep elapsed time in required delivery records unless the user requests it.
- See [feature delivery evidence](../../../../docs/architecture/dev-delivery.md#evidence).

## 8. Deliver Through One Feature Pull Request

- Each feature coordinator follows [mission delivery](../../../../docs/spec/mission-delivery.md).
- Specialists own scoped implementation and authored tests.
- Prime owns feature compilation, review, and feature pull-request delivery decisions.
- A manually run Prime owns publication, slow PR validation, and merge readiness.
- PR Lifecycle Agent executes bounded operations under the owning controller's packets.
- The upstream integration agent owns local feature-branch integration.
- PR Lifecycle squash-merges the tested feature branch into `main`.
- Preserve linear `main` history and delete the merged remote feature branch.

## 9. Unit Tests Own Domain Correctness; E2e Is Smoke Only

- **~99% of functional coverage belongs in Rust unit and integration tests.**
- Crates: `nook-replication`, `nook-event-log`, `nook-core`, and `nook-auth2`.
- Causal DAG and replica mechanics belong in `nook-replication`.
- Event authorization, projection replay, and epoch-conflict metadata belong in `nook-event-log`.
- Encryption workflows remain `nook-core` domain tests.
- None of these may be inferred from Playwright.
- **E2e validates thin UI paths:** unlock, save, provider sync, conflict screens.
- Treat e2e failures as integration regressions.
- Treat missing Rust tests for new domain behavior as a coverage gap to fix immediately.
- **Line coverage threshold:** `task rust:coverage:check` enforces a **90%** line floor (`nook-app/nook-platform/nook-core/coverage-floor.json`).
- Below 90%, agents add Rust tests in the same task.
- Above 90%, prioritize behavioral tests over chasing every line.
- **Prefer type-safe domain APIs** (newtypes, type-state markers at boundaries) when they prevent invalid states without obscuring the code.
- Simplicity wins over pattern theatrics.

## 10. Grow Cortex Dynamically

- **`.cortex` is a living knowledge base**, not a frozen snapshot.
- Apply [agent self-improvement](../../dynamic-skills/self-improvement.md) when
  substantial work produces reusable evidence.
- Apply [Cortex Writer](../../dynamic-skills/cortex-writer.md) to persistent prose.
- Apply [Cortex consistency](../../dynamic-skills/cortex-consistency/SKILL.md) to every
  promoted claim.
- For user-facing requirements, item schemas, or UX flows, read and update the specification in its owning `.cortex/docs/spec/` (see [product specification lifecycle](../../dynamic-skills/product-spec-lifecycle.md)).
- For recurring refactor or code-organization lessons, add or update the canonical project skill registry under [project skill registry](../../dynamic-skills) and follow [dynamic-skills.md](../../workflows/dynamic-skills.md).
- Add a new file only when the topic is substantial and has no natural home.
- Update [architecture catalog](index.md) or [AGENTS.md](../../../../../AGENTS.md) links when adding docs.
- **Root README is part of the same hygiene:** when a change alters package layout, dependency flow, sync/storage model, unlock/enrollment UX, public Task commands, or other facts the root [`README.md`](../../../../../README.md) advertises, **update the README in the same PR**.
- Keep the README a concise public summary.
- Put depth in `.cortex`.
