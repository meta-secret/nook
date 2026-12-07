# syntax=registry.dev.nokey.sh/docker/dockerfile:1.27.0@sha256:bde3983e9c939224420ddaf6b784cc30e09b035a4dea01f581230c50809f372e

# Slim nook-web image: web-base (Bun/Node/Task, no browser), cached node_modules, and the tiny
# host-exported WASM/coverage artifact directory. It never inherits the Rust toolchain or target/.
# Workspace source is still sealed into the image; there is no runtime bind mount on the common path.
#
# `task setup` first exports web-artifacts to a temporary host directory while web-deps builds in
# parallel. Bake then injects web-base, web-deps, and that small host directory as named contexts.

FROM web-runtime AS nook-web-source

WORKDIR /meta-secret/nook

# Only these small outputs cross the Rust/web boundary. The Rust target/, Cargo registry, and
# compiler toolchain remain exclusively in the builder's local BuildKit content store.
COPY --from=web-deps /meta-secret/nook/nook-app/nook-web/nook-web-app/node_modules /meta-secret/nook/nook-app/nook-web/nook-web-app/node_modules
COPY --from=web-deps /meta-secret/nook/nook-app/nook-web/nook-web-research/node_modules /meta-secret/nook/nook-app/nook-web/nook-web-research/node_modules
RUN ln -s nook-web-app/node_modules /meta-secret/nook/nook-app/nook-web/node_modules
# Playwright uses its own revisioned ffmpeg path for video recording. Browser images provide
# Debian's ffmpeg package; link that binary into the revision declared by the installed Playwright
# package. Browser-free web images have no ffmpeg and intentionally skip this step.
RUN if command -v ffmpeg >/dev/null 2>&1; then \
      revision="$(node -p "require('./nook-app/nook-web/nook-web-app/node_modules/playwright-core/browsers.json').browsers.find((browser) => browser.name === 'ffmpeg').revision")"; \
      install -d "/opt/nook/ms-playwright/ffmpeg-${revision}"; \
      ln -s /usr/bin/ffmpeg "/opt/nook/ms-playwright/ffmpeg-${revision}/ffmpeg-linux"; \
    fi
COPY --from=web-artifacts /coverage /opt/nook/coverage

# Workspace source, copied as late as possible so the cached web dependency layers above are never
# invalidated by a source edit. .dockerignore excludes target/, node_modules, dist/, and the
# generated wasm pkg placeholders so the handoff below is the sole WASM source of truth.
# BuildKit keys COPY from the source content. Do not add a commit/revision
# barrier here: it would invalidate identical source on every workflow run.
COPY . .

RUN test -f nook-app/Taskfile.yml \
    && test ! -d nook-core \
    && test ! -f Cargo.toml \
    && test ! -e /usr/local/cargo \
    && test ! -d nook-app/target \
    && if [ -n "${PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH:-}" ]; then \
         test -x "$PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH"; \
       fi

# WASM handoff nests companion under /nook-wasm/nook-companion-wasm so CI can ship both packages
# through the existing artifact path. Apply after COPY . . so a host placeholder directory cannot
# clobber the generated packages.
COPY --exclude=nook-wasm-next --from=web-artifacts /nook-wasm /tmp/nook-wasm-handoff
RUN mkdir -p \
      /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm \
      /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm \
    && find /tmp/nook-wasm-handoff -mindepth 1 -maxdepth 1 ! -name nook-companion-wasm \
      -exec cp -a {} /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm/ \; \
    && cp -a /tmp/nook-wasm-handoff/nook-companion-wasm/. \
      /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm/ \
    && test -s /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm \
    && test -s /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm_bg.wasm \
    && rm -rf /tmp/nook-wasm-handoff

# Seed a throwaway git repo of the copied source so in-container write tasks (task format,
# rust:coverage:update) can emit their changes as `git diff` for the user to apply on the host
# (the image is sealed — no bind mount, so tasks never write host files directly).
RUN git init -q \
    && git config user.email nook@local \
    && git config user.name nook \
    && git add -A \
    && git commit -q -m "nook-web source snapshot" >/dev/null

# CI verification and production builds are sibling stages. The CI-only final target joins their
# results, so lint/check/tests run in parallel with the builds without weakening either gate.
FROM nook-web-source AS nook-web-verify

RUN CI=1 timeout --kill-after=10s 10m task _ci:pr \
    && install -d /opt/nook \
    && touch /opt/nook/web-verified

# PR static checks and unit tests share prepared sources, dependencies and WASM.
# Neither consumes the other's result; the PR validation join requires both.
FROM nook-web-source AS pr-web-verification
RUN task _format:check \
    && task --parallel web:static:container _lint:parallel _compile:parallel

FROM nook-web-source AS pr-web-tests
ARG VITEST_MAX_WORKERS
RUN CI=1 task _unit:parallel

# Build the production web dist and browser extension at image time so both artifacts are present in
# every container. The Cloudflare preview deploy and GitHub Pages extraction read
# nook-app/nook-web/nook-web-app/dist; the extension bundle can be extracted from
# nook-app/nook-web/nook-web-extension/dist for manual browser loading.
FROM nook-web-source AS nook-web-build

# Production Vite base path (GitHub Pages / Cloudflare use "/"). Keep each
# build argument after the shared source/verification graph so deployment
# metadata cannot invalidate checks or tests.
ARG VITE_BASE=/
ARG VITE_SITE_URL=
ARG VITE_PUBLIC_APP_URL=
ARG VITE_SIMPLE_APP_URL=
ARG VITE_SENTINEL_APP_URL=
RUN cd nook-app/nook-web/nook-web-app \
    && VITE_BASE="${VITE_BASE}" \
    VITE_SITE_URL="${VITE_SITE_URL}" \
    VITE_PUBLIC_APP_URL="${VITE_PUBLIC_APP_URL}" \
    VITE_SIMPLE_APP_URL="${VITE_SIMPLE_APP_URL}" \
    VITE_SENTINEL_APP_URL="${VITE_SENTINEL_APP_URL}" \
    bun run build
# The Simple vault the extension pairs with: a target name or URL. Empty
# selects the default target owned by companion WASM.
ARG NOOK_EXTENSION_VAULT=
ARG NOOK_EXTENSION_CHANNEL=production
ARG NOOK_EXTENSION_VERSION=1.0.0
ARG NOOK_EXTENSION_COMMIT=
ARG NOOK_EXTENSION_SITE_URL=https://nokey.sh/
RUN cd nook-app/nook-web/nook-web-extension \
    && NOOK_EXTENSION_VAULT="${NOOK_EXTENSION_VAULT}" \
    NOOK_EXTENSION_CHANNEL="${NOOK_EXTENSION_CHANNEL}" \
    NOOK_EXTENSION_VERSION="${NOOK_EXTENSION_VERSION}" \
    NOOK_EXTENSION_COMMIT="${NOOK_EXTENSION_COMMIT}" \
    bun run build \
    && NOOK_EXTENSION_VAULT="${NOOK_EXTENSION_VAULT}" \
    NOOK_EXTENSION_CHANNEL="${NOOK_EXTENSION_CHANNEL}" \
    NOOK_EXTENSION_VERSION="${NOOK_EXTENSION_VERSION}" \
    NOOK_EXTENSION_COMMIT="${NOOK_EXTENSION_COMMIT}" \
    NOOK_EXTENSION_SITE_URL="${NOOK_EXTENSION_SITE_URL}" \
    bun run package:deployment

FROM nook-web-build AS nook-web
COPY --from=web-artifacts /nook-wasm/nook-wasm-next /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm-next

# Export the already-built static applications without requiring a container
# runtime. Main uploads this filesystem as the deployment handoff, so the
# Pages job never repeats verification or recompiles the web applications.
FROM scratch AS nook-web-deploy-artifacts

COPY --from=nook-web-build /meta-secret/nook/nook-app/nook-web/nook-web-app/dist /nook-app/nook-web/nook-web-app/dist
COPY --from=nook-web-build /meta-secret/nook/nook-app/nook-web/nook-vault-simple/dist /nook-app/nook-web/nook-vault-simple/dist
COPY --from=nook-web-build /meta-secret/nook/nook-app/nook-web/nook-vault-sentinel/dist /nook-app/nook-web/nook-vault-sentinel/dist

# Small runtime handoff to the existing runner, never a registry image. Keep
# Cargo artifacts and the image's synthetic Git metadata inside BuildKit.
FROM nook-web-deploy-artifacts AS pr-browser-artifacts
COPY --from=web-artifacts /nook-wasm/nook-wasm-next /nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm-next
COPY --from=nook-web-source /meta-secret/nook/nook-app/nook-web/nook-web-app/node_modules /nook-app/nook-web/nook-web-app/node_modules
COPY --from=nook-web-source /meta-secret/nook/nook-app/nook-web/nook-web-research/node_modules /nook-app/nook-web/nook-web-research/node_modules
COPY --from=nook-web-source /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm /nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm
COPY --from=nook-web-source /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm /nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm
COPY --from=nook-web-build /meta-secret/nook/nook-app/nook-web/nook-web-extension/dist /nook-app/nook-web/nook-web-extension/dist

# Hosted PR CI selects this target. Copying the marker creates an explicit BuildKit dependency on
# the sibling verification stage while preserving the same sealed runtime image and build outputs.
FROM nook-web-build AS nook-web-ci

COPY --from=nook-web-verify /opt/nook/web-verified /opt/nook/web-verified

# No ENTRYPOINT: the image is sealed (source + web deps + generated WASM baked in), so `docker run`
# invokes the task command directly (e.g. `docker run <img> task check`).

# Native Windows consumes only portable production preview/WASM outputs.
# Keep Linux dependencies in BuildKit; Windows installs its own native modules.
FROM nook-web-source AS windows-edge-web-build
RUN task _web:build:parallel:e2e
RUN cd nook-app/nook-web/nook-vault-simple \
    && VITE_E2E_EXPOSE_VAULT=true VITE_VAULT_IDLE_TIMEOUT_MS=300000 VITE_VAULT_IDLE_WARNING_MS=0 bun run build \
    && cd ../nook-vault-sentinel \
    && VITE_E2E_EXPOSE_VAULT=true VITE_VAULT_IDLE_TIMEOUT_MS=300000 VITE_VAULT_IDLE_WARNING_MS=0 bun run build
ARG NOOK_EXTENSION_CHANNEL=production
ARG NOOK_EXTENSION_COMMIT=
RUN cd nook-app/nook-web/nook-web-extension \
    && NOOK_EXTENSION_VAULT=http://127.0.0.1:5174/ \
    NOOK_EXTENSION_CHANNEL="${NOOK_EXTENSION_CHANNEL}" \
    NOOK_EXTENSION_COMMIT="${NOOK_EXTENSION_COMMIT}" \
    bun run build \
    && bun run e2e:mock-auth:build
RUN cd nook-app/nook-web/nook-web-research && bun run build

FROM scratch AS windows-edge-web-artifacts
COPY --from=web-artifacts /nook-wasm/nook-wasm-next /nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm-next
COPY --from=windows-edge-web-build /meta-secret/nook/nook-app/nook-web/nook-web-app/dist /nook-app/nook-web/nook-web-app/dist
COPY --from=windows-edge-web-build /meta-secret/nook/nook-app/nook-web/nook-vault-simple/dist /nook-app/nook-web/nook-vault-simple/dist
COPY --from=windows-edge-web-build /meta-secret/nook/nook-app/nook-web/nook-vault-sentinel/dist /nook-app/nook-web/nook-vault-sentinel/dist
COPY --from=windows-edge-web-build /meta-secret/nook/nook-app/nook-web/nook-web-extension/dist /nook-app/nook-web/nook-web-extension/dist
COPY --from=windows-edge-web-build /meta-secret/nook/nook-app/nook-web/nook-web-extension/e2e/mock-auth/dist /nook-app/nook-web/nook-web-extension/e2e/mock-auth/dist
COPY --from=windows-edge-web-build /meta-secret/nook/nook-app/nook-web/nook-web-research/dist /nook-app/nook-web/nook-web-research/dist
COPY --from=nook-web-source /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm /nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm
COPY --from=nook-web-source /meta-secret/nook/nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm /nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm
