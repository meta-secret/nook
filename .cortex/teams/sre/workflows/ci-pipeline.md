# CI / GitHub Actions Pipeline

## Agent delivery applicability

Follow the [dev delivery contract](../../../docs/architecture/dev-delivery.md) for
feature compilation and the manually run Prime's slow PR cycle.
Local test, check, and E2E diagnostics follow the root
[delivery and validation policy](../../../AGENTS.md#delivery-and-validation).
Runtime workflow details below do not override that policy or grant permission
for broad feature-stage checks.

## Overview

System of record for how Nook validates changes in GitHub Actions. Agents must understand this split before changing workflows or e2e.

Nook Workbench stores development issues only. Issue changes do not create Nook
branches, PRs, product validation, or recursive Main builds. See
[issues](../../../docs/spec/issues.md).

## Central CI entrypoint

[`ci.yml`](../../../../.github/workflows/ci.yml) owns PR, Main, scheduled,
and manual ecosystem execution in one Actions run named `CI`.

- Main's secret-free classifier reads changed paths without executing source.
- PR policy runs inside the preparation job; Main keeps its policy workflow.
- A validation label activates product checks for subsequent PR commits.
- The router reads current labels to avoid stale event ordering.
- Removing the validation label disables product checks on later pushes.
- Main product work retains its separate path selection.
- PR replacement and close events use native concurrency.
- PR base-branch changes revalidate; close events start no validation job.
- Main runs remain serialized to protect cache publication.
- The PR preparation job retains its 240-minute envelope.
  Other workflows retain their individual bounded job limits.
- Privileged completion publishers remain separate trusted workflows.
- Manual remote execution and release workflows remain separate.
- Operators may dispatch `main.yml` directly on `main` with
  `product_changed=true` to rerun the complete Main product validation and
  gated development deployment without creating a source commit.

## Workflow map

### Workflow details

**`remote.yml`**

- One or more selected Taskfile commands on one configured ARC runner.
  The explicit `ci-pr-e2e-suite` image consumer uses the browser-only scale set.
  Generic runtime tasks remain on the mixed container scale set.
- Checkout, Docker setup, and cache connection happen once per batch.
- Selected tasks run sequentially and report individual results.
- Git-commit-scoped Zot writes (`-git-<sha>`), with Main used only while the
  exact scope is absent.
- Read-only SeaweedFS compiler-object access.
- No merge authorization.

**`pr.yml`**

- A read-only scope job selects validation, authentication and research work.
- Independent jobs prepare browser artifacts and verify source, tests, coverage
  and heavy gates. Browser jobs wait only for the artifact producer.
- Full browser validation uses independent web and three extension-shard jobs.
- Requested research E2E runs in the existing web job; research-only validation
  selects that job without the ordinary web or extension suites.
- The final job joins scope, the selected producers and every selected browser
  result before preview. Its check name depends on the PR state. See
  [browser validation before merge](#browser-validation-before-merge).
- `nook-app/ci/pr.yml` and its Bake overlay define phases and internal concurrency.
- Each verification target retains its own preparation and failure boundaries.
- Labels `ci:validate` and `ci:full-e2e` persist across commits.
- Product-path and research changes request product validation automatically.
- Feature PRs with only documentation or policy paths require the authorized `ci:validate` or
  `ci:full-e2e` label mutation to select product validation; without one they
  run tooling verification, preflight, and Loom in the same job.
- Pages preview uses the final job's composite action; coverage remains inside
  the Docker/BuildKit solve.
- An immutable `browser.tar` artifact carries production output to browser jobs
  and preview. PR validation transfers no Nook image or registry layer cache.

**`repository-policy.yml`**

- Runs preflight and Loom policy for Main pushes; PR policy runs in verification.
- Validates the checked-out tree without fetching or comparing a base SHA and
  without classifying changed paths.
- Delegates repository-owned commands to the repository-policy Task surfaces;
  the workflow retains only Actions setup and trust-boundary wiring.
- Verifies source architecture, formatting contracts, Loom formatting, lint,
  types, tests, Cortex structure, authored TypeScript state, and Loom API
  contracts.
- Trusted same-repository human PRs and Main use private ARC and BuildKit.
  Fork and Dependabot PRs use secret-free hosted checks.
- Remains separate from Main product orchestration.
- Enforces the authored source-file limit.
- Enforces Rust unit-test colocation.

**`web-research.yml`**

- Checks and builds the isolated research package.
- Deploys path-applicable PR previews and Main updates to Cloudflare Pages.
- Records the deployment and comments the PR preview URL.

**`main.yml`**

- Runs from the central CI caller after a product-changing Main push or from an
  explicit `workflow_dispatch` with `product_changed=true`.
- Owns merged-head ecosystem cache seeding and local cache telemetry.
- Runs dependency policy, deterministic tests, fuzz, Kani, and Dylint in one
  ecosystem job. Task starts the check groups concurrently on one BuildKit
  shard and records every group result before failing the aggregate.
- Native Rust, WASM, and browser-free web verification use the configured ARC scale set.
- Native Rust finishes preflight before its build. Main web alone overlaps
  preflight with private WASM preparation in one owning producer. WASM export
  and its run-attempt stamp finish before Node tests, web artifact verification,
  and private browser construction start. Browser construction uses the existing
  `type=cacheonly` output on the same builder and inputs.
- Every private task and logger must succeed before any registry cache, browser
  image, or GitHub handoff publication starts, including preflight cache export.
  A failure terminates and joins owned work. Existing compiler-cache writes and
  sccache health policy remain unchanged; they are not shared publication gates.
  Preflight has no host output, WASM alone recreates its joined output directory,
  and web export owns a separate deployment directory. Cleanup never removes
  those directories while a child uses them.
- Cache-publication assertions remain inside the verified producers. A failed
  cache publisher fails its producer, while a verified browser image and
  uploaded handoffs still allow downstream tests. Private verification or image
  publication failure blocks those consumers. Native and PR ordering is unchanged.
- Local-provider web e2e and two extension shards consume the verified browser
  image in separate pods. Each extension shard uses native available CPU capacity.
  For example, `E2E_SHARD=1/2 task _extension:test:e2e:shard` runs one half.
- Each browser E2E solve is read-only.
- Deploys to `dev.nokey.sh` and `*.dev.nokey.sh` only after both browser e2e
  suites, native verification, ecosystem checks and cache gates succeed.
  Dispatching a feature branch exercises validation without development deployment.

**`release.yml`**

- Restores scoped BuildKit caches, pins an immutable tag, verify/e2e.
- Deploys `nokey.sh` plus independent `simple.nokey.sh` and `sentinel.nokey.sh` artifacts.
- Does not attach or verify `simple.meta-secret.io`. That custom domain is
  attached by hand to the `nokey-simple` project and every production deploy of
  the project serves it. `CLOUDFLARE_API_TOKEN` needs no `meta-secret.io` zone
  access.
- Packages a second production extension paired with `simple.meta-secret.io`
  (`NOOK_EXTENSION_VAULT: meta-secret`, its own extension identity, manual ZIP)
  into the Simple vault artifact beside the default `nokey` package. It verifies
  the `nokey` package on `nokey.sh` and the meta-secret package on the immutable
  `nokey-simple` Pages deployment, never fetching the alias host, once each, and
  attaches both packages' files to the release.
- Publishes GitHub Release.

**`rust-dependency-updates.yml`**

- Audits every direct dependency in each Rust root.
- The roots are `nook-app/nook-platform/`, its fuzz workspace, and `preflight/`.
- Uploads an artifact when outdated direct dependencies need manual triage.

**`e2e-pr.yml`**

- Debug e2e on a PR branch (`e2e-pr` / `e2e` / `sync-live`).

```mermaid
flowchart LR
  branch[Exact pushed branch head] --> remote_yml[remote.yml focused task batch]
  PR[Ready pull request] --> label[Validation label]
  label --> ci_yml[ci.yml]
  ci_yml --> pr_yml[pr.yml reusable]
  pr_yml --> preview[Cloudflare isolated aliases]
  pr_yml --> pr_deployment[github-pages deployment status]

  merge[Feature PR squash-merges to main] --> ci_yml
  ci_yml --> main_yml[main.yml reusable or manual]
  main_yml --> main_verify[Verify + build + e2e]
  main_yml --> cf_dev[Cloudflare Pages isolated dev]
  release[Semver tag or manual version + ref] --> release_yml[release.yml]
  release_yml --> release_verify[Verify + build + e2e]
  release_yml --> pages[GitHub Pages public site]
  release_yml --> simple_cf[Cloudflare Simple Vault]
  release_yml --> sentinel_cf[Cloudflare Sentinel Vault]

  manual_e2e[Manual PR e2e] --> e2e_live[sync-live e2e]

```

## Workflow concurrency policy

Cancellation is scoped to work that a newer run actually supersedes:

- PR validation uses `pr-<number>`. A push makes earlier exact-head evidence
  stale. Native concurrency cancels the older active run on synchronization
  or a base-ref edit. Product validation stays label-gated.
- Unrelated labels and non-base edits use isolated concurrency groups.
- Rust specialist PR execution shares the central CI run.
- Web research shares central CI cancellation.
- Central event registration is independent of changed-path classification.
- Separate PRs continue to receive independent required checks.
- Do not replace this with a global PR group, which would cancel other contributors' required checks on push.
- Main is serialized: an active run completes to protect its cache writers, while the single pending slot coalesces bursts to the newest merged revision.

### Concurrency scopes

- **Central CI (`ci.yml`)**
  - Scope: `main`, `pr-<number>`, or an event-specific run group.
  - Cancel active run: Yes for pull requests; no for main, scheduled, and
    manually dispatched runs.
  - Reason: A newer PR event supersedes stale head validation, while trusted
    cache-publication runs retain serialized completion semantics.
- **Remote task (`remote.yml`)**
  - Scope: ref, selected task, and dispatch nonce.
  - Cancel active run: No.
  - Reason: Selected task batches complete sequentially without interrupting
    their prepared BuildKit state.
- **Manual PR e2e (`e2e-pr.yml`)**
  - Scope: PR number and suite.
  - Cancel active run: Yes.
  - Reason: A repeated run of the same explicitly selected suite supersedes its
    older debug build.
- **Web research (`web-research.yml`)**
  - Scope: workflow-triggered preview or branch execution.
  - Cancel active run: Workflow-owned; untrusted validation remains isolated
    from trusted ARC work.
- **Stateful publisher (`release.yml`)**
  - Scope: publisher-specific group or source run identity.
  - Cancel active run: No.
  - Reason: Do not interrupt release deployment or evidence handoff state.

## Production release strategy

Production releases use immutable semantic-version tags. The tag records the
exact source commit; the GitHub Release records that the tagged build passed the
production gate and was deployed atomically as the public `nokey.sh` site plus
the `simple.nokey.sh` and `sentinel.nokey.sh` vault applications. The same
Simple artifact is also served at `simple.meta-secret.io` for organizations that
block `.sh` domains. It is a custom domain attached once, by hand, to the
`nokey-simple` Pages project with a proxied CNAME in the `meta-secret.io` zone.
The release neither attaches nor verifies it, so an alias problem cannot stop a
`nokey.sh` release. After a release, check that
`https://simple.meta-secret.io/release.json` reports the release commit.

Preferred release flow:

1. Open **Actions → Release production → Run workflow** on the default branch.
2. Choose the bump using the [release version policy](../../../../nook-app/nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#choosing-a-release-version).
   Enter the version (for example, `3.1.1`, optionally prefixed with `v`)
   and the branch, tag, or commit to release (`main` by default).
3. The requested source passes the main-equivalent production gate. For a new
   manual release, the workflow creates `v3.1.1` only after that gate succeeds.
   It verifies existing tags against the requested commit.
4. The tagged source is deployed to GitHub Pages and writes its version and
   commit to `nokey.sh/release.json`.
5. Only after deployment succeeds does the workflow publish the GitHub Release.

- **Version inventory.** Run `task release:manifest:write` when a package
  or writer schema changes. Commit the generated `release-manifest.json`.
  Run `task release:manifest:check` to compare it to the source manifests
  and Rust writer versions. Compare the compiled `Versioned` registrations
  with the trusted prior snapshot as described in the [registry audit](../../../../nook-app/nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#comparing-against-a-previous-snapshot).
  The offline manifest includes the complete `formatRegistry` history.
  For a new tag, packaging writes
  `release-manifest.json` at the root of the Simple distribution before
  archiving it. The release attaches the same bytes as
  `nook-release-manifest.json`. See the [inventory fields](../../../../nook-app/nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#reading-a-release-inventory).
- **Archive retention.** Before deployment, the publisher stages the verified
  Simple distribution as `nook-simple-site.tar.gz` on the GitHub Release.
  Each deployment restores every required archive alongside the v3.0.1 build.
  A missing archive or digest mismatch stops publication.
  See the [Simple release contract](../../../../nook-app/.cortex/docs/spec/simple-vault-migration.md).
- **Hosting capacity.** Each exact release uses one custom domain on the
  release-links Pages project. Each bundled file counts toward the Simple
  project's deployment limit. See [Cloudflare Pages limits](https://developers.cloudflare.com/pages/platform/limits/).

Pushing a `v*.*.*` tag manually is also supported and enters the same validation
and deployment path. A rerun is idempotent when the version and source commit are
unchanged. If a deployment fails, keep the tag and rerun it after fixing the
workflow or infrastructure; the absence of a GitHub Release shows that the tag
has not completed production release. Rollbacks use a new patch version targeting
the last compatible commit, never a moved or reused tag.

The workflow does not rewrite Cargo or package manifest versions. The deployment
version is the immutable tag, avoiding a CI-generated source mutation that would
make the deployed artifact differ from its tagged commit.

## Provider selection (`NOOK_E2E_SYNC_PROVIDER`)

The **same sync spec files** run against different backends. CI swaps providers by setting one environment variable per job:

- **`NOOK_E2E_SYNC_PROVIDER`**
  - Supported values: `file`, `local`, `google-drive`, `github`, `icloud`
  - Default value: `file`

Registry and factories live in `nook-app/nook-web/nook-web-app/e2e/sync-provider.ts`:

- **`createSyncTarget()`** — isolated e2e remote (reads provider from env)
- **`connectSyncGenesisDevice()` / `connectSyncVault()`** — provider-aware connect
- **`live/sync.smoke.spec.ts`** — explicit real-provider smoke
- **`live/google-drive-shared-grant.smoke.spec.ts`** — opt-in real Drive
  shared-folder create + `permissions.create` (+ optional joiner verify);
  skips unless `NOOK_GOOGLE_E2E_ACCESS_TOKEN` and `NOOK_GOOGLE_E2E_JOINER_EMAIL`
  are set.
- **`local` is a legacy alias for `file`** in e2e; new tests should use
  `file` when they need the default local file-backed provider explicitly.

**Main and release CI (`e2e`):** default to the `file` provider. The e2e remote stores
event files in a real temp directory while Playwright serves the oauth-file HTTP
calls, so default sync tests exercise local file-backed replication without
external API quota.

**Manual (`sync-live`):** dispatch `e2e-pr.yml` with the `sync-live` suite.
The workflow defaults `NOOK_E2E_SYNC_PROVIDER` to `github`; local runs may
select another configured provider explicitly.

Live credentials per provider:

- **`github`**
  - Credential: `NOOK_GITHUB_PAT`
- **`google-drive`**
  - Credential: `NOOK_GOOGLE_E2E_ACCESS_TOKEN` (private sync smoke, when wired)

Shared-folder grant live smoke environment (issue #289; not the private sync matrix row):

- **`NOOK_GOOGLE_E2E_ACCESS_TOKEN`**
  - Purpose: Owner token with `drive.file`
- **`NOOK_GOOGLE_E2E_JOINER_EMAIL`**
  - Purpose: Email granted writer on the folder
- **`NOOK_GOOGLE_E2E_JOINER_ACCESS_TOKEN`**
  - Purpose: Optional joiner token to verify access under that folder ID

No-live-provider mode uses Playwright route handlers (`sync-stub.ts`,
`drive-stub.ts`, `file-sync-stub.ts`) — no API quota. For the default `file`
provider, those handlers read and write real event files under a temp directory.

## Runner placement

Trusted PR producers use `nook-k0s-container`. Artifact preparation and
verification retain the persistent node-local BuildKit shard on the build pool.
Full browser suites use the browser-only
scale set on Rise-S-2 without BuildKit access. The final
validation job stays on the mixed scale set and checks the
complete result join. Fork and Dependabot jobs remain secret-free on
GitHub-hosted runners. Jobs may select different nodes; artifacts carry the
same source revision across them.

The mixed ARC container hook injects a Docker client, not a daemon or socket,
and allows job Pods to reach their node-local BuildKit Service.
The browser-only hook has no BuildKit client mount, init container, environment,
or ingress permission. Publish the
source-free `web-e2e-base` through the trusted remote
`ci:pr:runner:publish` task and configure `NOOK_PR_RUNNER_IMAGE` with its
immutable GHCR digest. PR jobs authenticate with their scoped package-read
token, including secret-free forks. Deploy that hook
and NetworkPolicy before enabling the workflow. Main, release and explicit
remote workflows retain their existing image and portable Zot contracts.
PR solves disable registry cache imports and exports; compiler-object sccache,
telemetry, error/fallback policy and the warm-cache zero-hit gate remain.

**Browser-only routing:**

- `NOOK_BROWSER_RUNS_ON` selects `nook-k0s-browser` for these trusted consumers.
- PR full-browser and selected research jobs consume the producer's immutable `browser.tar`.
- Main web and extension jobs consume their prepared image.
- `e2e-pr.yml` consumes its prepared browser image.
- Remote's explicit `ci-pr-e2e-suite` consumer uses the browser-only pool.
- PR preparation, including focused auth and research source checks/build, stays build-capable.
- Final preview, generic Remote runtime tasks, release, and research deploy jobs
  retain mixed placement because their existing paths are not browser-only.

See [ARC placement](../docs/architecture/arc-kata-runner-platform.md#compute-and-placement)
for pool ceilings, queue behavior, retained caches, and rollout constraints.

**Focused remote jobs:**

- `preflight`, `rust:ci`, and `arc:runtime` may use disposable ordinary Pods in
  on its selected node.
- `arc:runtime` proves a remote BuildKit result can be exported without a
  Docker daemon, Podman, DinD, or host socket.
- Runtime-backed selectors build a run-scoped image on the general ARC set.
  They then execute their internal daemonless task inside an ordinary Pod
  created by the applicable mixed or browser-only container hook.
- No cluster Pod hosts or controls Docker, Podman, DinD, or another nested
  runtime. BuildKit is build-only. Browser tasks run Playwright directly inside
  the selected Pod image.
- These selectors are `web:build`, `web:e2e`, `extension:e2e`, `check`,
  `ci:pr`, and `ci:pr:e2e`.
- Each runtime-backed selector must be dispatched alone. Mixed batches are
  rejected before repository commands execute.
  tasks use the container scale set.
- Common Rust test and web/extension check image targets remain available to
  local workflows.
- Their Docker-backed task selectors are not exposed through ARC until a direct
  ordinary-Pod implementation exists.
- Trusted Linux build and validation jobs run on ARC. Hosted exceptions are
  `ci.yml#scope` metadata admission and `web-research.yml#validate-untrusted`
  fork/Dependabot validation on `ubuntu-latest`, plus the manual Windows lane's
  `e2e-windows.yml#source` metadata admission on `ubuntu-latest` and
  `e2e-windows.yml#edge` native Edge execution on `windows-latest`.
- The Windows lane's Linux artifact producer remains on ARC. Its hosted source
  job resolves the authorized ref, checks it out, and records the Git SHA;
  it does not execute selected-source scripts or Task commands.

**BuildKit cache propagation:**

- Cache records imported by a named target are local to that target's solve.
- They do not propagate through a named build context into an outer source leaf.
- Importing exact and Main together can select Main's parent and orphan an exact
  source leaf, even when the exact importer is listed first.
- An exact-only importer replays the leaf across both linked and internal parents.
- Product dependency and source stages therefore live together in
  `nook-app/nook-platform/docker/rust/base/Dockerfile`.
- Product source Bake targets must not override those internal stages with
  `target:` contexts.
- Standalone dependency restore and publisher targets use the same Dockerfile.
- `nook-app/nook-platform/docker/rust/docker-bake.hcl` owns the Rust Zot
  cache scopes and the direct WASM consumer import.
- `nook-app/nook-web/docker/web.docker-bake.hcl` owns final web/e2e image
  cache scopes.
- `nook-app/nook-web/docker/toolchain.docker-bake.hcl` owns the web-deps
  cache scope.
- `preflight/docker-bake.hcl` owns the preflight Zot cache scope.
- Loadable `nook-web*` tags live in
  `nook-app/nook-web/nook-web-app/docker-bake.hcl`.
- Loadable `nook-rust*` tags live in the platform core/wasm bake files.
- `nook-app/docker-bake.hcl` stays thin: shared GHA/registry/sccache
  variables, `_sccache`, and cross-lineage prepare groups.
- Main publishes the portable WASM dependency fingerprint from its verified ARC solve.
- Repository invariants in `preflight/tests/sccache_s3.rs` and `preflight/tests/vault_app_isolation.rs` enforce the topology and proof.

**PR validation and artifact handoff:**

- Local `ci:pr:validate` in `nook-app/ci/pr.yml` joins `ci:pr:verification`
  and `ci:pr:browser`. Hosted jobs run those branches independently. Verification
  joins formatting, tooling, dependency policy, product checks, repository policy
  and delivery helpers.
- The `pr-checks` Bake group runs Rust/WASM/web checks and tests, coverage,
  Dylint, deterministic ecosystem tests, fuzz and Kani concurrently.
  Each target waits for its own Docker preparation stages.
- Web static checks and unit tests derive from the same prepared source stage.
  The five surfaces and the web lint (oxlint, the success-contract check, and
  ESLint for Svelte) run concurrently through Task; each surface
  retains its complete TypeScript and Svelte checks. Vitest uses available CPU
  parallelism by default. The repository variable `VITEST_MAX_WORKERS` can set
  an explicit worker count, such as `8`, for the PR test target.
  Native coverage retains its
  existing Docker lineage and per-package floor enforcement.
- The browser branch exports production artifacts as a tar archive when built.
  It copies them into a separate checkout under `PR_ARTIFACT_DIR/runtime`.
  Browser tests never mutate the original checkout while BuildKit reads it.
- The producer retains focused authentication and requested research format,
  check and build commands. Research E2E runs in the existing web matrix slot
  with its own 10-minute step budget, unchanged tests, retries and worker policy.
  Research-only validation selects only that slot and skips the ordinary web suite.
  Main and local `web:research:verify` retain source checks followed by E2E.
  Full browser validation runs in a separate matrix after the producer succeeds.
  Its web job and three extension shards have separate filesystems and browser ports.
  Each extension shard uses all available logical CPUs for Playwright workers;
  `fail-fast: false` retains every result.
- The producer uploads `browser.tar` once, including requested research output.
  Each browser job and the final preview job restore that immutable artifact.
- The final job requires successful scope and verification. Artifact preparation
  must succeed when product validation is selected and be skipped otherwise.
  The browser matrix must succeed when full browser validation or research E2E
  is selected, and be skipped otherwise. Failed or cancelled branches block preview.
- Artifact import and preview deployment follow the complete validation join.
  For example, a failed static check blocks preview even if browser tests pass.
- Product and requested research uploads run concurrently after validation.
  Both must succeed before publishing their outputs. GitHub comments and
  deployment records remain ordered after that upload join.
- Before uploading Simple, staging checks that `release.json` and the
  `nook-release-build` script in `index.html` both identify the same preview
  build (channel, exact PR head SHA, preview tag, and base tag). Staging adds
  `Cache-Control: no-store` for `/release.json` in the Pages `_headers` file.
- After deployment, CI checks the public site, Simple, and Sentinel aliases
  once. A failed check fails verification without polling or retries. For
  Simple, CI requests `/release.json` with `Cache-Control: no-cache, no-store`
  and a 15-second timeout. It requires HTTP 200 without following redirects,
  an exact metadata match, and the expected build in the served HTML shell.
  On a metadata mismatch, CI reports the expected SHA, the observed SHA or
  `invalid commit`, and sanitized values of `Age`, `Cache-Control`,
  `CF-Cache-Status`, and `CF-Ray` limited to 96 characters each.
- Scope detection runs before either producer, without
  compiler or deployment credentials. Each producer initializes its own metadata
  and local-cache settings after BuildKit and Node setup.
- Policy-only PRs retain verification and the final gate; artifact preparation
  and browser jobs are skipped.
- BuildKit remains the cache authority. Browser consumers do not rebuild output
  or transfer registry cache.
- `task infra:bake-cache:prove-pr` exercises real cold/warm Docker solves and
  verification/test failures at the joined publication boundary.
- Compare hosted run timings before claiming a measured improvement.

The web dependency stage runs `bun install --frozen-lockfile` directly in its
Dockerfile layer. It has no host or BuildKit daemon cache mount; the frozen
lockfile and immutable Docker layer are the cache and reproducibility boundary.

PR web solves use browser-free `web-base`. The job itself uses a digest-pinned,
source-free Debian Trixie `web-e2e-base` infrastructure image with system
Chromium, ffmpeg and Xvfb. It also carries the pinned SeaweedFS `weed` binary,
which Playwright starts as the local S3 server. The ABI matches the exported
Rust reporter.
Publish this stable runner only on tooling changes, never per PR. A tooling
change such as `weed` needs the trusted remote `ci:pr:runner:publish` task and
a new `NOOK_PR_RUNNER_IMAGE` digest before the dependent PR opens.
The ARC S3 health probe is a separate uncached solve. It retries once only when
the Dockerfile frontend vertex itself reports a transient authorization TLS
timeout. Later build vertices and genuine S3 health failures fail closed.

### Browser validation before merge

- Product drafts run product verification and preview. Authentication-sensitive
  changes also run focused extension tests. Ready product PRs run product
  verification, full web E2E and all three extension shards.
- Research-only PRs run research verification and browser tests in both states.
- Documentation-only and policy-only PRs run repository policy checks in both states.

Marking a product PR ready starts full browser validation on its current head.
Opening it ready and pushing a new commit while ready also run the full suites.
Mixed changes follow all applicable scopes. The privacy policy and terms of
service shipped with the app count as product changes. The `ci:full-e2e` label
explicitly requests the full suites in any scope or PR state, including early
testing on a draft.

Drafts report `PR validation / Draft verification and preview`. Ready PRs
report `PR validation / Merge readiness`. The strict required check on
`main` must pass for a branch up to date with its base before merge.

- The full web job includes isolated application servers. Three extension
  shards run separately after artifact preparation.
- Research E2E runs in the web browser job.
- All selected suites must succeed before preview deployment.
- Extension tests keep their automatically selected Xvfb display.
  Worker counts use Node's `availableParallelism()` for web and extension suites.

### Runner allocation

- **`pr.yml`, `main.yml`, `release.yml`**
  and Dependabot code alone uses GitHub-hosted isolation.
  - Purpose: Elastic delivery with persistent node-local BuildKit and private Zot recovery.
  - Runner: ARC for trusted sources; GitHub-hosted only for untrusted sources.
  - Purpose: Independent architecture and package verification
- **`e2e-pr.yml`, `web-research.yml`**
  - Runner: general ARC plus container ARC for Playwright
  - Purpose: Manual and research work scales independently

## Why local-provider e2e vs sync-live

Real provider API calls are slow and brittle at CI scale. Nook therefore:

1. **`e2e` project** — IndexedDB flows plus sync-provider specs through isolated e2e remotes. One Playwright process, fully parallel, one preview server.
2. **`stable` project** — IndexedDB-only specs for fast manual/debug runs. Workers use the capacity reported by Node's `availableParallelism()`.
3. **`unstable` project** — local provider/sync specs. It runs separately with the same native worker-capacity policy.
4. **`sync-live` project** — Specs under `e2e/live/` hit the **real provider API** using `NOOK_GITHUB_PAT`. Minimal smoke; explicit manual runs only.

When adding Google Drive or other sync providers, add local e2e remote specs to
the `e2e` list and thin live smoke specs to `e2e/live/`.

## Parallelism and isolation

All E2E configurations use Node's `availableParallelism()` for their worker
budget. Apply [worker capacity and dependent tests](browser-validation.md#worker-capacity-and-dependent-tests)
to local, CI, Windows, demo, live-provider and debug runs.

Spec files that need ordering use `test.describe.configure({ mode: 'serial' })`
only for documented state dependencies within the file. This does not reduce
the worker budget for independent tests. The local-provider `stable` and `unstable` groups use
`fullyParallel: true` in separate invocations without fixed worker counts.

## Rust dependency updates

[`rust-dependency-updates.yml`](../../../../.github/workflows/rust-dependency-updates.yml)
runs weekly and can be started manually. It runs pinned `cargo-outdated`
tooling with `--workspace --root-deps-only` in every Rust root and uploads an
artifact when direct dependencies are outdated. Updates are handled manually.

**One web server per Playwright process is enough.** CI serves static `dist/` via `vite preview`; workers share that HTTP endpoint. Isolation is at the browser layer:

- Each test gets a fresh browser context → separate IndexedDB / `localStorage`.
- Local-provider e2e sync uses `page.route()` with a unique remote id per suite, so it shares no remote state.
- S3 e2e is the exception: one local S3 server per Playwright run, a second `webServer` entry on a fresh temporary data directory. Each test isolates itself with a key prefix of its own in the shared bucket.
- The Nook server is stateless; vault data never lives on the Nook server in e2e.

Do **not** spin up multiple Nook servers for parallel e2e unless debugging port conflicts locally with `reuseExistingServer`.

The Playwright project catalog and command grouping live in
[Browser Validation](browser-validation.md).

## Task commands

Product checks run remotely in the Prime's slow PR cycle. Feature
feedback requires a separate build-only capability. The root
`Taskfile.yml` is the repo entrypoint; app commands are included through
`nook-app/Taskfile.yml`, with
cross-package app tasks in `nook-app/ci/Taskfile.yml`, Docker tasks in
`nook-app/nook-platform/docker/Taskfile.yml`, and web-family tasks in
`nook-app/nook-web/Taskfile.yml` and package Taskfiles under
`nook-web-extension/` / `nook-platform/`:

```bash
# Routine feature-local feedback: scoped rustfmt and bounded TS diagnostics
# Other local test, check, or E2E diagnostics follow the root policy.

# Broad local mirrors for human debugging; agents use the root policy's narrow
# diagnostic exception and never treat local results as merge gates.
task check                          # format, clippy, unit tests, wasm-bindgen tests, web build (dev/no-opt wasm)
WASM_BUILD_MODE=dev task ci:pr       # prepare → no-opt WASM → verify ‖ build (no browser e2e)
task ci:pr:e2e                       # full local-provider web e2e + extension e2e

# E2e projects
task web:test:e2e                   # full local-provider e2e (main gate; optional local debug)
task web:test:e2e:pr                # fast e2e-pr subset (manual/debug only)

# WASM tests
task wasm:test                      # wasm-bindgen smoke tests in Node (PR/main gate)
task wasm:test:browser              # browser-only wasm tests (manual/debug)

# Single spec — preferred during optional fix/debug (E2E_SPEC paths relative to nook-app/nook-web/)
E2E_SPEC=e2e/connect.spec.ts task web:test:e2e:file

# Main CI equivalent
task ci:main:e2e                    # one container, full e2e project

# Manual live GitHub (needs NOOK_GITHUB_PAT in env or .env.test.local)
task web:test:e2e:sync-live

# Legacy aliases
task web:test:e2e:github            # → sync-live
```

## Rust package coverage

`nook-app/nook-platform/nook-core/coverage-floor.json` is the exhaustive package
registry. Every testable first-party package has an independent hosted failure
decision; fuzz harnesses and vendored sources require an explicit exclusion.
PR #1319 staged companion WASM at 18, authenticator-domain at 87, and
`nook-wasm` at 51 percent. The current registry raises
authenticator-domain to 90 percent.

**Image build:**

- Source-sensitive layers are ordered by Rust dependency edge.
- Leaf and foundation crates are copied in dependency order. This includes
  `nook-app-common`, `nook-i18n`, `nook-authenticator-domain`, `nook-auth2`,
  `nook-replication`, `nook-event-log`, and `nook-companion-core`. Each is
  linted and coverage-tested before `nook-core`.
- The `nook-core` coverage run uses `--no-clean`.
- A report for each portable package enforces its registry floor; the combined
  report is artifact-only and cannot mask a package failure. Artifacts are
  written to `/opt/nook/coverage/nook-core` in the image.
- WASM validation branches from one immutable test base into separate nook and
  companion compiler stages. Each keeps its own native and WASM coverage profiles
  and enforces the unchanged package floor. The public compiler target joins both
  successful branches before runtime consumers can import their result stamps;
  compiler credentials remain confined to the compiler `RUN` mounts.
- Nook browser coverage compiles one instrumented artifact, then uses native
  `manager::` and complementary `--skip manager::` selections in two immutable
  browser leaves. The native `--list` inventories must form a disjoint complete
  union, including future test names, with unchanged ignored-test behavior.
  Each harness retains its 60-second deadline and native workers. Distinct raw
  profiles join the retained native profiles before one unchanged package-floor
  report; neither browser branch alone can publish the coverage stamp.
- The shared test base still contains both package sources. This overlap removes
  a serial verification dependency; it does not isolate package cache inputs or
  establish a measured runtime improvement.
- The rust-dylint lane independently covers `nook_domain_api` at 90 percent.
- Preflight enforces its own floor from the canonical repository source root.
- Coverage-floor updates require complete independent hosted package results;
  the portable aggregate diagnostic is not an update authority.

**PR CI locality and reruns:**

- Each producer retains one checkout and one BuildKit connection.
- Browser preparation overlaps source verification, tests and heavy gates.
  Its upload waits for selected focused authentication and research source checks/build.
  Full validation reuses its web job's artifact download for research E2E;
  research-only validation adds one browser artifact download.
- Trusted ARC artifact preparation and verification retain default Local routing;
  the fixed-home opt-in is inactive. Producers can use different builders and
  repeat shared build dependencies. Native BuildKit decides reuse; no cross-node deduplication or
  timing improvement is guaranteed.
- Generated files cross jobs in the immutable browser artifact.
- Failed-job reruns retain the scope, producer and browser dependencies.
  Consumers use the producer's artifact-name output, including its original attempt.
  BuildKit decides which producer layers reuse cache.
- There is no artifact-promotion bypass or sibling-job polling.
- Future runs may select another node and start cold.

**Main serialization:**

- Main serializes workflow runs so cache writers advance one verified
  default-branch lineage. Independent lanes within a run may overlap.
- ARC jobs reuse the persistent BuildKit content store on their selected node.
- Verified Main ARC jobs publish portable source, tool, and WASM dependency refs.
- Zot exports provide cold-node recovery.
- Registry cache exporters and their proof/simulation counterparts force their
  existing compression format, including the native default where no format is
  specified. In BuildKit 0.32.2 this selects one compression chain instead of
  enumerating inherited variants. Missing variants can require recompression
  and additional CPU, memory and disk space on the first export. This mitigation
  does not establish the cause of the observed OOM or a measured speedup; imports,
  cache modes, publication gates and proofs remain unchanged.
  Main no longer stages or uploads a commit-keyed coverage artifact for PR
  comparison. Repository coverage remains enforced by the Docker/BuildKit
  coverage solve and package floors in the verified Rust graph.

## Agent host vs GitHub-hosted execution

**Trusted delivery CI uses isolated ARC with persistent BuildKit layers.**

- Trusted same-repository PR native Rust plus Rust ecosystem jobs and Main build
  producers run in disposable ARC Pods.
- Fork and Dependabot pull requests run on fresh `ubuntu-latest` VMs. Trusted
  mixed container workloads use `nook-k0s-container`. Known immutable browser
  consumers use the separate browser-only scale set.
- On ARC, the shared setup creates a `remote` Buildx builder connected to the
  persistent rootless BuildKit shard on the selected node. The fixed home worker 0
  binding remains inactive; its dormant guards never fall back to Local on failure.
- Image-backed browser jobs use a two-stage Kubernetes path. `nook-k0s` builds
  and pushes the exact-source image. ARC lifecycle hooks then create an ordinary
  job Pod from that immutable image on the browser-only scale set.
- ARC image jobs keep the Actions runner workspace as the hook-level working
  directory. They enter the prepared image's `/meta-secret/nook` source inside
  the shell command; Main browser jobs and the research deploy job copy that
  image's `.github` tree into the workspace before running repository tasks.
  The hook can then synchronize repository-local action definitions back to
  the runner after the step. The prepared source path exists only in the job
  image; exposing it as the hook working directory makes the runner-side
  synchronizer attempt to create that root-level path and fail with `EACCES`,
  while leaving the workspace action tree absent makes its post-step copy
  exhaust its retries after otherwise passing browser suites.
- Main web overlaps preflight and private WASM preparation under the complete
  private-success gate described above. Registry caches, the browser image, and
  immutable GitHub handoffs publish only afterward. Development deployment
  remains gated by successful cache publication and all test consumers.
- Main's portable WASM cache writer uses an ARC solve. Static
  contracts require the release and clippy dependency vertices in its
  exact Dockerfile lineage. Zot then proves child manifest digest/size plus
  every declared blob's size and SHA-256 by streaming it completely. The
  separate Bake+Zot simulation proves clean-builder import behavior. Main does
  not create an ephemeral BuildKit daemon merely to repeat that simulation.
- Cold nodes restore separate Zot scopes for stable and source-sensitive
  Rust/WASM layers, web dependencies, browser-free web, and e2e web. ARC jobs
  reuse their selected persistent BuildKit shard.
- Neither placement uses GitHub Actions cache storage for BuildKit layers.
- PR CI keeps producer-local BuildKit state without registry cache transfer.
- Requested browsers run after successful verification and tests.
- Preview restores exported production artifacts after E2E.
- Fork/Dependabot validation remains secret-free and never deploys previews.
- PR Rust tests enforce each package's coverage floor inside the Docker/BuildKit
  solve; no base revision comparison or PR coverage report is produced.
- Use remote CI as the **sole PR product validation gate**.

**Prime remote commands:**

- Ordinary specialists format every changed file in their allowed scope and
  finish their assigned worker branches. They report the branch and focused
  evidence to Prime. They do not push, dispatch remote work, or operate
  external PR/check state.
- Prime coordinators route those branches through the upstream integration agent,
  wait for its feature branch, integration outcome, and checks, and then request
  repeatable required PR-check evidence.
- The build-only command contract must be integrated before feature acceptance.
- Only the Prime's feature pull-request cycle uses the full slow PR workflow.
- Preserve the existing e2e opt-ins and security-required focused checks.
- Focused tasks are optional for that head and never replace complete
  validation.
- Humans may run `task pr:review-local` as an advisory local Codex review. It
  does not dispatch hosted review and never gates validation or readiness.
- Ordinary pushes do not start `pr.yml`.
- Every later push requires another explicit validation before readiness.
- Every actionable comment already present must be addressed and resolved.
- Claude, CodeRabbit, Cursor Bugbot, and other optional services are not
  requested or awaited.

**Ephemeral but cache-aware delivery jobs:**

- Trusted same-repository PR jobs, Main, releases, and manual jobs use ARC.
- Main verifies each lane and publishes portable source, tool, and WASM dependency refs.
- Cold ARC nodes use the same portable Zot contract.
- Empty `cache-from=` and `cache-to=` overrides are prohibited across Taskfiles and scripts.
- Protected default-branch Zot refs remain available to every node and hosted
  job. ARC jobs reuse a warm local shard before registry transfer.
- Same-repository PR jobs authenticate with the Remote registry identity; Zot ACLs deny that identity write access to `nook/buildcache/**`.
- PR Bake exporters write only git-commit refs under `nook/remote-buildcache/**`.
- Docker setup probes each full-graph exact ref separately.
- Existing exact refs are imported alone. Missing refs use dependency
  fingerprints and trusted Main.
- Fork pull requests receive no registry credentials.
- Native coverage and WASM source-sensitive layers have separate Zot refs in addition to the manifest-only dependency refs, so non-Rust pushes do not repeat unchanged Cargo compilation.

**SeaweedFS sccache:**

- Trusted Main Rust/WASM producers and explicitly dispatched same-repository Remote tasks use authenticated SeaweedFS S3 `sccache`.
- Compiler vertices receive the bucket-scoped build identity only through stable
  BuildKit secret IDs. Credentialed trusted Rust/WASM jobs fail closed before
  compilation when those credentials or the healthy remote sccache service are
  unavailable; only secret-free fork and Dependabot lanes use the direct
  compiler fallback.
- Secret contents do not participate in Docker cache checksums, so secret-free solves can still restore Main's exported vertices.
- Release, browser-only, and arbitrary-ref workflows do not receive those credentials.
- Fork pull requests also stay secret-free.
- A first cold trusted publish may miss while recording authoritative compiler
  writes. A changed-head successor must report compiler hits; repeated
  changed-head zero-hit evidence is terminal cache failure.
- Each workflow run and retry loads its sealed web and e2e results under run-scoped Docker image tags; concurrent jobs must never replace one another's runtime image between build and deploy.
- `task sccache:ensure` fails closed when credential files are missing or SeaweedFS is unhealthy, so a local misconfiguration cannot silently cold-compile.
- Secret-free fork jobs set `SCCACHE_OPTIONAL=1` through `nook-cache-connect`; the wrapper then bypasses sccache without replacing cargo-chef or changing build correctness.

**Deploy and release:**

- Main deploys `dist/site`, Simple, and Sentinel independently to `dev.nokey.sh`,
  `simple.dev.nokey.sh`, and `sentinel.dev.nokey.sh` from the verified handoff.
- Deployment uses pinned host-native Wrangler with Node. It does not require a
  Docker runtime or a second image solve.
- The combined `dist` tree is reserved for the internal PR/local/e2e harness; `/site/`, `/simple/`, and `/sentinel/` are not routes on the public development landing origin.
- `release.yml` runs the main-equivalent gate, deploys an immutable semantic-version tag to GitHub Pages for the public `nokey.sh` site and to independent Cloudflare Pages projects for Simple and Sentinel, then verifies app identity, security headers, exact commit, and extension-route presence/absence before publishing the GitHub Release.

**Zot registry policy:**

- Delivery BuildKit caches use authenticated `type=registry` refs on `registry.dev.nokey.sh` (Zot behind Traefik HTTPS + htpasswd), not GitHub Actions cache storage.
- Local Task Bake restores git-commit remote-buildcache scopes when remote registry credentials exist.
- Explicit local build tasks may upload source-free Rust/WASM dependency stages
  to unique candidate tags. The shared formatter never reads or writes those
  caches.
- The Main-defined Remote workflow completely downloads each
  candidate.
- It uploads and downloads a hosted-normalized tag before atomically assigning
  the stable content-fingerprint tag in the same OCI repository.
- PR jobs import only the verified stable tag, never a local candidate.
- The sealed web source stage changes the parent of `COPY . .` for every commit.
  A Main final-image cache therefore cannot substitute a stale source snapshot.
- Main and release jobs import neither candidate nor stable formatter tags.
- Hosted promotion independently fingerprints the exact committed source SHA.
- Prime still dispatches build, proof, and required validation tasks remotely.
  Local test, check, and E2E diagnostics follow the root policy; local results
  never replace hosted PR checks.
- Commit-scoped local publish requires a clean worktree. Dirty builds remain
  local and cannot poison the committed PR scope.
- The formatter dependency candidate is the exception because its targets
  contain no authored source.
- It still skips upload whenever the Dockerfile, Bake graph, publisher,
  promotion workflow, or guard is dirty.
- A failed candidate upload or hosted validation leaves the prior stable tag
  unchanged and PR jobs fall back to Main.
- Opt out with `NOOK_REGISTRY_CACHE=0`.
- For ordinary Docker builds, cache restoration is an optimization and a
  missing cache can fall back to a correct cold build. The Remote
  `build:compile` contract separately fails before compilation when the
  authenticated registry API, present cache manifests, or referenced blobs
  are inaccessible, and fails on cache export errors. An absent exact
  current/parent commit manifest alone remains a normal BuildKit miss; BuildKit
  still decides cache validity and reuse.
- Main ARC producers publish shared Zot cache manifests after lane verification.
- Explicit Remote tasks import a present git-commit ref alone.
- If that scope is absent, they seed it from source-free dependencies and Main.
- They export only Remote refs.
- Remote `build:compile` is the lineage exception: BuildKit imports both
  unversioned immutable current-head and first-parent `nook-build-compile`
  refs, then exports its single rooted graph to the current-head ref. BuildKit
  owns layer reuse and invalidation from the actual Docker inputs; no manual
  schema suffix or custom dependency fingerprint is used.
- The Remote credential can update only `nook/remote-buildcache/**`. It has read-only access to Zot's public mirror repositories, including Main's `nook/buildcache/**` path and mirrored tool images used to bootstrap hosted BuildKit.
- Same-repository Remote tasks use that registry identity for git-commit
  exporters under `nook/remote-buildcache/**`.
- General ARC pull requests remain registry-read-only and reuse Main plus
- Release and PR browser E2E jobs remain BuildKit-read-only.
- Fork pull requests do not receive credentials.
- There is no host `:5000` listener and no `kubectl port-forward` for the registry.

**Main deploy verification:**

- `main.yml` attaches and upserts the three custom domains.
- It points the landing and both vault domains at their projects' `development` branch aliases so the main-channel build cannot replace a production deployment.
- It verifies landing-only routing, app identity markers, security headers, and the Simple/Sentinel extension boundary.
- It records one `development` deployment whose primary URL is `https://dev.nokey.sh/` and whose payload contains all three origins.
- Before live probes, the workflow purges the affected URLs so a cached fallback cannot survive a deployment switch.
- Extension metadata, ZIP, and checksum verification adds an attempt-specific exact-commit query to every mutable artifact URL and retries convergence on PR, main, and release.
- This prevents a fresh metadata response from being paired with an older edge-cached archive that reused the same channel filename.
