// Rust toolchain base + ecosystem gates + platform Zot cache scopes.
// Hosted CI seeds rust_base_cache_* before dependency scopes consume it.
// Ecosystem Bake targets seed their own scopes so policy-tools, fuzz/dylint,
// and deterministic compiles are reused without folding that tooling into product rust-base.
// Main seeds those scopes with the trusted registry writer; PRs only write
// isolated remote-buildcache refs.
// Nightly, dylint, and fuzz are stages of one Dockerfile. This keeps the exact
// toolchain lineage inside each mode=max leaf scope and removes the linked
// nightly context whose nested identity rebuilt cargo-dylint. Source COPY steps
// stay after the shared tool stage. rust-base remains the only linked context.
// Dedicated *-publish targets write mode=max refs under write_cache_repository
// plus GHA_CACHE_SCOPE_SUFFIX (Main: nook/buildcache; isolated: …-git-<sha>).
// Registry writers force the selected zstd chain instead of enumerating inherited variants.
// Missing zstd variants can require recompression; this is not a measured OOM or latency fix.
// Empty cache-from= and cache-to= overrides are prohibited.
// Shared GHA_CACHE_* / NOOK_REGISTRY_CACHE_HOST / write_cache_repository live in
// nook-app/docker-bake.hcl and are merged via NOOK_BAKE_FILES.

variable "FUZZ_SECONDS" {
  default = "20"
}

// Main and pull requests derive this immutable scope from every file that defines the WASM
// dependency graph and compiler environment. A new graph gets a new registry ref instead of
// overwriting the last complete dependency export with a different lineage.
rust_base_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-base-v2${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-base-v2:buildcache,ignore-error=true",
]

rust_base_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-base-v2${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Source-sensitive cargo-dylint leaf. Own scope only.
// Do not cache-from nightly: that shorter parent orphans the dylint RUN (Clippy
// driver fetch) even when the leaf scope imports. mode=max embeds nightly.
// v4 leaves the earlier implicit-compression generation behind. The preceding
// v3 already removed thin indexes that orphaned nested nightly installs.
rust_ecosystem_dylint_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-dylint-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-ecosystem-dylint-v4:buildcache,ignore-error=true",
]

rust_ecosystem_dylint_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-dylint-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Source-sensitive cargo-fuzz smoke leaf. Own scope only; same short-chain rule
// as dylint. Dylint's job remains the sole shared nightly writer.
// v4 retains the existing cache scope while inherited layers keep their compression.
rust_ecosystem_fuzz_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-fuzz-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-ecosystem-fuzz-v4:buildcache,ignore-error=true",
]

rust_ecosystem_fuzz_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-fuzz-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Pinned cargo-deny/cargo-audit install image. Own scope so other ecosystem
// exports cannot replace the tools index. mode=max embeds rust-base; do not also
// import rust-base or the short chain steals the parent and tools RUNs miss.
// v5 rotates past thin and implicit-compression indexes. A present exact ref is
// imported alone. A cold
// isolated scope uses the fat Main policy-tools index as its trusted seed.
// Workspace deny/audit runs as a cache-only child target. This avoids exporting
// the tools image to a Docker tarball and loading it into a daemon.
rust_ecosystem_policy_tools_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-policy-tools-v5${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-ecosystem-policy-tools-v5:buildcache,ignore-error=true",
]

rust_ecosystem_policy_tools_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-policy-tools-v5${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Proptest/Insta/Loom compile layers on top of rust-platform (source over cooked deps).
// Falls back through the trusted complete native source graph so PR-isolated
// deps/base cannot orphan the deterministic toolchain graph. Omit rust-base:
// the source graph's mode=max export embeds it.
rust_ecosystem_deterministic_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-deterministic-v2${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-ecosystem-deterministic-v2:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-native-source-v4:buildcache,ignore-error=true",
]

rust_ecosystem_deterministic_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-deterministic-v2${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Kani uses its own compiler, so sccache cannot safely wrap the proof build.
// Cache the complete toolchain + source proof graph as one mode=max scope.
rust_ecosystem_kani_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-kani-v2${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-ecosystem-kani-v2:buildcache,ignore-error=true",
]

rust_ecosystem_kani_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-ecosystem-kani-v2${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Product native deps. Exact dependency scopes remain the narrowest restore for
// isolated publishers. Main's complete mode=max source graph embeds the same
// current cooks, so dependency-only readers use it instead of a stale parallel
// deps publication. v4 leaves thin and implicit-compression indexes behind.
rust_deps_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-native-source-v4:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-deps-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
]

rust_deps_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-deps-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// WASM chef cooks. Prefer own deps scopes. Never import shorter rust-base or
// native rust-deps: those short-chain and orphan cook RUNs. Longer source-v3
// indexes embed the cook layers (mode=max), so they are a soft fallback when
// the fingerprinted deps scope is still empty after a cook-input rotation.
rust_wasm_deps_write_scope = "nook-rust-wasm-deps-v6${GHA_CACHE_SCOPE_SUFFIX}"

rust_wasm_deps_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/${rust_wasm_deps_write_scope}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-wasm-source-v3:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-wasm-source-v3${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
]

rust_wasm_deps_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/${rust_wasm_deps_write_scope}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// Native source restores its own full graph. Do not import rust-base: that
// shorter parent orphans source RUNs even when mode=max embeds the chain.
// v4 leaves thin and implicit-compression indexes behind.
// A present exact or Main source graph is imported alone. Listing rust-deps in
// the same solve can select that shorter parent and orphan crate COPY+RUN
// layers. Cold fallback keeps source-free cooks only while Main source is absent.
rust_native_source_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-native-source-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-native-source-v4:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-deps-v4:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-deps-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
]

rust_native_source_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-native-source-v4${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// WASM source layers restore their own scope plus wasm-deps. Do not import
// rust-base or native rust-deps here: those shorter parents orphan source RUNs.
// A present exact or Main source graph is imported alone. Cold fallback keeps
// source-free WASM cooks only while Main source is absent.
rust_wasm_source_cache_from = GHA_CACHE_ENABLED == "" ? [] : [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-wasm-source-v3${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/nook/buildcache/nook-rust-wasm-source-v3:buildcache,ignore-error=true",
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-wasm-deps-v6${GHA_CACHE_SCOPE_SUFFIX}:buildcache,ignore-error=true",
]

rust_wasm_source_cache_to = GHA_CACHE_WRITE_ENABLED != "" ? [
  "type=registry,ref=${NOOK_REGISTRY_CACHE_HOST}/${write_cache_repository}/nook-rust-wasm-source-v3${GHA_CACHE_SCOPE_SUFFIX}:buildcache,mode=${GHA_CACHE_EXPORT_MODE},compression=zstd,force-compression=true,timeout=10m",
] : []

// -----------------------------------------------------------------------------
// Rust Dockerfile dependency graph. These paths are the graph's physical
// hierarchy; the target contexts below are the actual BuildKit edges.
//
// rust-base is the shared foundation. Product, nightly, and policy targets
// consume it. The compile graph is kept in compile/docker-bake.hcl because it
// also consumes the independent web-base foundation.
rust_base_dockerfile = "nook-app/nook-platform/docker/rust/base/Dockerfile"
rust_nightly_dockerfile = "nook-app/nook-platform/docker/rust/ecosystem/nightly/Dockerfile"
rust_policy_dockerfile = "nook-app/nook-platform/docker/rust/ecosystem/policy/Dockerfile"

// Context parent for ecosystem/product leaves. No cache-from and no cache-to:
// importing the short rust-base index while nesting nightly/policy orphans their
// expensive RUNs even after Main nightly FALLBACK restored them.
target "rust-base" {
  inherits   = ["_sccache"]
  context    = "."
  dockerfile = rust_base_dockerfile
  target     = "rust-base"
  platforms  = ["linux/amd64"]
}

// Feature-owned language files, preserving their paths without product source or toolchains.
target "i18n-catalog-inputs" {
  context    = "."
  dockerfile = rust_base_dockerfile
  target     = "i18n-catalog-inputs"
  platforms  = ["linux/amd64"]
}

// Read-only warmer for the rust-base Zot scope (docker:rust-base).
target "rust-base-restore" {
  inherits   = ["rust-base"]
  cache-from = rust_base_cache_from
}

// Explicit writer for the rust-base Zot scope. Context consumers use rust-base
// (no cache-from/cache-to) so linked leaf bakes cannot thin-export or orphan.
target "rust-base-publish" {
  inherits = ["rust-base-restore"]
  cache-to   = rust_base_cache_to
}

target "rust-ecosystem-policy-tools" {
  context    = "."
  dockerfile = rust_policy_dockerfile
  target     = "rust-ecosystem-policy-tools"
  platforms  = ["linux/amd64"]
  contexts = {
    rust-base = "target:rust-base"
  }
  cache-from = rust_ecosystem_policy_tools_cache_from
  cache-to   = rust_ecosystem_policy_tools_cache_to
  output     = ["type=cacheonly"]
}

target "rust-ecosystem-dependency-policy" {
  context    = "."
  dockerfile = rust_policy_dockerfile
  target     = "rust-ecosystem-dependency-policy"
  platforms  = ["linux/amd64"]
  args = {
    WORKSPACE        = ""
    POLICY_RUN_NONCE = ""
  }
  contexts = {
    rust-base = "target:rust-base"
  }
  cache-from = rust_ecosystem_policy_tools_cache_from
  output     = ["type=cacheonly"]
}

target "rust-fuzz-smoke" {
  inherits   = ["_sccache"]
  context    = "."
  dockerfile = rust_nightly_dockerfile
  target     = "rust-fuzz-smoke"
  platforms  = ["linux/amd64"]
  args = {
    FUZZ_SECONDS = FUZZ_SECONDS
  }
  contexts = {
    rust-base = "target:rust-base"
    i18n-catalog-inputs = "target:i18n-catalog-inputs"
  }
  cache-from = rust_ecosystem_fuzz_cache_from
  cache-to   = rust_ecosystem_fuzz_cache_to
  output     = ["type=cacheonly"]
}

target "rust-dylint" {
  inherits   = ["_sccache"]
  context    = "."
  dockerfile = rust_nightly_dockerfile
  target     = "rust-dylint"
  platforms  = ["linux/amd64"]
  contexts = {
    rust-base = "target:rust-base"
    i18n-catalog-inputs = "target:i18n-catalog-inputs"
  }
  cache-from = rust_ecosystem_dylint_cache_from
  cache-to   = rust_ecosystem_dylint_cache_to
  tags       = ["nook-rust-dylint:local"]
  output     = ["type=image,push=false"]
}

target "rust-dylint-build" {
  inherits = ["rust-dylint"]
  target = "rust-dylint-build"
  cache-to = []
}

target "rust-dylint-self-test" {
  inherits = ["rust-dylint"]
  target = "rust-dylint-self-test"
  cache-to = []
}

target "rust-dylint-native" {
  inherits = ["rust-dylint"]
  target = "rust-dylint-native"
  cache-to = []
}

target "rust-dylint-wasm" {
  inherits = ["rust-dylint"]
  target = "rust-dylint-wasm"
  cache-to = []
}

target "rust-ecosystem-deterministic" {
  inherits   = ["_sccache"]
  context    = "."
  dockerfile = rust_base_dockerfile
  target     = "rust-ecosystem-deterministic"
  platforms  = ["linux/amd64"]
  cache-from = rust_ecosystem_deterministic_cache_from
  cache-to   = rust_ecosystem_deterministic_cache_to
  output     = ["type=cacheonly"]
}

target "rust-kani" {
  context    = "."
  dockerfile = rust_base_dockerfile
  target     = "rust-kani"
  platforms  = ["linux/amd64"]
  cache-from = rust_ecosystem_kani_cache_from
  cache-to   = rust_ecosystem_kani_cache_to
  output     = ["type=cacheonly"]
}
