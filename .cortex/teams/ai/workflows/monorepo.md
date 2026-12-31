# Cross-Package Changes

## Delivery and ownership

Use [mission delivery](../../../docs/spec/mission-delivery.md) and the
[dev contract](../../../docs/architecture/dev-delivery.md). Use the
upstream integration agent for local workspaces, branch integration, and cleanup.
AI workers do not publish or promote branches.

## Implementation procedure

1. Identify the lowest package that should own the behavior.
2. Put portable logic and domain models in `nook-core`; keep browser I/O and JS-friendly conversion in `nook-wasm`.
3. Expose typed core DTOs/enums through WASM when possible instead of recreating their tags in TypeScript.
4. Consume generated WASM APIs directly when they are already ergonomic; add wrappers under `nook-app/nook-web/nook-web-shared/src/vault-app/lib` only for UI/browser glue, localization, or reactive state.
5. Keep shadcn-svelte UI primitives and default styling in `nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/ui` and `nook-app/nook-web/nook-web-shared/src/vault-app/app.css`.
6. Add or update tests in the owning package (`nook-core` Rust tests for domain logic; Playwright for UI flows).
7. Add new app routine commands to the nearest owning Taskfile: web-family tasks under `nook-app/nook-web/Taskfile.yml` , Docker tasks under `nook-app/nook-platform/docker/Taskfile.yml`, CI tasks under `nook-app/ci/Taskfile.yml`, and repo-level non-app commands under the root `Taskfile.yml` or root `.task/`.
8. Update `.cortex` docs when architecture or workflow changes.
9. Finish the scoped worker branch through the upstream local feature workflow.
10. Return authored tests and interface evidence to Prime.
11. Have the integration agent merge the finished worker branch and validate
    the combined feature.
12. Have Prime route feature-branch publication through PR Lifecycle and required
    workflow execution through upstream CI/CD with Nook SRE context.
13. Route corrections through the responsible team and repeat validation.
14. Hand publication and full slow checks to the Prime.

## Package boundaries

Dependency direction must stay:

```
nook-core → nook-wasm → nook-web
```

- Do not make `nook-core` depend on `nook-wasm`, browser, Svelte, Bun,
  IndexedDB, HTTP, or session concepts.
  - `wasm-bindgen` annotations on simple core DTOs and enums are allowed when
    they preserve one typed domain model across Rust and web.
- Use Bun for Nook web and Loom JavaScript tooling.
- Use remote Task execution for compilation and feature PR required checks.
- Do not introduce npm flows or lockfiles into Bun-owned packages.

## New vault item type checklist

Portable work belongs in `nook-core` first so web, mobile, and CLI can share it:

1. `nook-app/nook-platform/nook-core/src/secrets/secret_types.rs` — enum variant + payload struct + `SecretValue` parse/serialize.
2. In `nook-app/nook-platform/nook-core/src/secrets/secret_view.rs`, extend
   `SecretPayloadYaml::try_from(&fields)` for the new `SecretFormFields`
   variant. Update list and search helpers in
   `secret_view/secret_record_presentation.rs`.
3. In `nook-app/nook-platform/nook-wasm/src/secret_api/secret_record.rs`,
   expose the new fields on `NookSecretRecord`. Convert each owned record
   with `NookSecretRecord::from(record)`.
4. `nook-app/nook-platform/nook-core` tests — payload round-trips and validation (no TS mirror tests).
5. `nook-app/nook-web` — form + detail UI only; use `build_secret_yaml` and
   wasm getters, not duplicated TS schemas.
6. Playwright — user flow coverage when the type is exposed in the vault UI.

See [Rust and WebAssembly](../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md) §4 for the boundary pattern.
