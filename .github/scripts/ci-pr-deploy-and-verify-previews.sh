#!/usr/bin/env bash
# Deploy and verify Cloudflare Pages preview aliases for a deployment tag.
#
# Required env:
#   DEPLOYMENT_TAG, HEAD_SHA
#   CLOUDFLARE_API_TOKEN, CLOUDFLARE_ACCOUNT_ID
# Optional env:
#   CF_PAGES_BRANCH (defaults to pr-$DEPLOYMENT_TAG)
#   GITHUB_OUTPUT — when set, writes preview_url/site_url/simple_url/sentinel_url/extension_url
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

: "${DEPLOYMENT_TAG:?DEPLOYMENT_TAG is required}"
: "${HEAD_SHA:?HEAD_SHA is required}"
: "${CLOUDFLARE_API_TOKEN:?CLOUDFLARE_API_TOKEN is required}"
: "${CLOUDFLARE_ACCOUNT_ID:?CLOUDFLARE_ACCOUNT_ID is required}"

deployment_tag="$DEPLOYMENT_TAG"
if [[ ! "$deployment_tag" =~ ^[a-z0-9]([a-z0-9-]{0,58}[a-z0-9])?$ ]]; then
  echo "::error::DEPLOYMENT_TAG must be a safe Cloudflare preview identifier (lowercase letters, numbers, and hyphens; 1-60 characters)" >&2
  exit 1
fi

preview_branch="${CF_PAGES_BRANCH:-pr-$deployment_tag}"
if [[ ! "$preview_branch" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]]; then
  echo "::error::CF_PAGES_BRANCH must be a safe Cloudflare preview identifier (lowercase letters, numbers, and hyphens; 1-63 characters)" >&2
  exit 1
fi
export CF_PAGES_BRANCH="$preview_branch"
site_url="https://$preview_branch.nokey-sh.pages.dev"
simple_url="https://$preview_branch.nokey-simple.pages.dev"
sentinel_url="https://$preview_branch.nokey-sentinel.pages.dev"

deploy_dir="$(mktemp -d)"
trap 'rm -rf "$deploy_dir"' EXIT

if [ "${NOOK_HOST_PAGES_DEPLOY:-}" = "1" ]; then
  wrangler_bin="${NOOK_WRANGLER_BIN:-$ROOT/nook-app/nook-web/nook-web-app/node_modules/.bin/wrangler}"
  if [ ! -f "$wrangler_bin" ]; then
    echo "::error::Dependency-locked Wrangler is missing from the verified web artifact" >&2
    exit 1
  fi
  node .github/scripts/ci-pr-stage-simple-release.ts
  # Prove the exported, lockfile-resolved CLI before four deploy processes use it.
  # No package-manager install or mutable registry lookup belongs in this path.
  node nook-app/nook-web/nook-web-app/node_modules/.bin/wrangler --version >/dev/null
fi

deploy_pages() {
  project="$1"
  dist="$2"
  log="$3"
  # Background in this shell so the caller's $! remains a waitable child. Do not
  # capture this function through command substitution.
  if [ "${NOOK_HOST_PAGES_DEPLOY:-}" = "1" ]; then
    CF_PAGES_PROJECT_NAME="$project" \
      CF_PAGES_PRODUCTION_BRANCH=main \
      CF_PAGES_DIST_DIR="$dist" \
      bash "$ROOT/.github/scripts/ci-pr-host-pages-deploy.sh" \
      >"$log" 2>&1 &
  else
    CF_PAGES_PROJECT_NAME="$project" \
      CF_PAGES_PRODUCTION_BRANCH=main \
      CF_PAGES_DIST_DIR="$dist" \
      task ci:pr:deploy-preview VITE_BASE=/ WASM_BUILD_MODE=dev \
      >"$log" 2>&1 &
  fi
}

deploy_pages nook nook-app/nook-web/nook-web-app/dist "$deploy_dir/unified.log"
unified_pid=$!
deploy_pages nokey-sh nook-app/nook-web/nook-web-app/dist/site "$deploy_dir/site.log"
site_pid=$!
deploy_pages nokey-simple nook-app/nook-web/nook-vault-simple/dist "$deploy_dir/simple.log"
simple_pid=$!
deploy_pages nokey-sentinel nook-app/nook-web/nook-vault-sentinel/dist "$deploy_dir/sentinel.log"
sentinel_pid=$!

wait_for_deploy() {
  pid="$1"
  label="$2"
  log="$3"
  set +e
  wait "$pid"
  status=$?
  set -e
  cat "$log"
  if [ "$status" -ne 0 ]; then
    echo "::error::$label preview deploy failed (exit $status)"
    exit "$status"
  fi
}

wait_for_deploy "$unified_pid" "Unified" "$deploy_dir/unified.log"
wait_for_deploy "$site_pid" "Site" "$deploy_dir/site.log"
wait_for_deploy "$simple_pid" "Simple" "$deploy_dir/simple.log"
wait_for_deploy "$sentinel_pid" "Sentinel" "$deploy_dir/sentinel.log"

deployment_url_from_log() {
  local log="$1"
  sed -E 's/\x1b\[[0-9;]*[a-zA-Z]//g' "$log" \
    | grep -oE 'Deployment complete! Take a peek over at https://[^ ]+' \
    | sed 's/Deployment complete! Take a peek over at //' \
    | tail -1
}

site_deployment_url="$(deployment_url_from_log "$deploy_dir/site.log")"
if [[ ! "$site_deployment_url" =~ ^https://[0-9a-f]{8}\.nokey-sh\.pages\.dev$ ]]; then
  echo "::error::Site preview deploy did not emit a canonical immutable nokey-sh deployment URL"
  exit 1
fi

clean="$(sed -E 's/\x1b\[[0-9;]*[a-zA-Z]//g' "$deploy_dir/unified.log")"
preview_url="$(printf '%s' "$clean" | grep -oE 'NOOK_PREVIEW_URL=https://[^ ]+' | sed 's/NOOK_PREVIEW_URL=//' | tail -1)"
if [ -z "$preview_url" ]; then
  echo "::error::Unified preview deploy did not emit NOOK_PREVIEW_URL"
  exit 1
fi

body="$(mktemp)"
headers="$(mktemp)"
verify_pages_aliases() {
  site_status="$(curl --connect-timeout 3 --max-time 8 -sS -o "$body" -w '%{http_code}' "$site_url/" || true)"
  retired_status="$(curl --connect-timeout 3 --max-time 8 -sS -D "$headers" -o /dev/null -w '%{http_code}' "$site_url/simple/" || true)"
  site_ok=false
  if [ "$site_status" = "200" ] \
    && grep -Fq '<title>Nook — Keys, not accounts</title>' "$body" \
    && grep -Fq "$simple_url/" "$body" \
    && grep -Fq "$sentinel_url/" "$body" \
    && [ "$retired_status" = "404" ] \
    && tr -d '\r' < "$headers" | grep -Eiq '^cache-control:.*no-store'; then
    site_ok=true
  fi

  simple_status="$(curl --connect-timeout 3 --max-time 8 -sS -D "$headers" -o "$body" -w '%{http_code}' "$simple_url/" || true)"
  simple_extension="$(curl --connect-timeout 3 --max-time 8 -sS -o /dev/null -w '%{http_code}' "$simple_url/extension-connect" || true)"
  simple_ok=false
  if [ "$simple_status" = "200" ] \
    && grep -Fq '<meta name="nook-app-kind" content="simple"' "$body" \
    && tr -d '\r' < "$headers" | grep -Eiq '^content-security-policy:' \
    && tr -d '\r' < "$headers" | grep -Eiq '^x-content-type-options:[[:space:]]*nosniff' \
    && [ "$simple_extension" = "200" ]; then
    simple_ok=true
  fi

  sentinel_status="$(curl --connect-timeout 3 --max-time 8 -sS -D "$headers" -o "$body" -w '%{http_code}' "$sentinel_url/" || true)"
  sentinel_extension="$(curl --connect-timeout 3 --max-time 8 -sS -o /dev/null -w '%{http_code}' "$sentinel_url/extension-connect" || true)"
  sentinel_ok=false
  if [ "$sentinel_status" = "200" ] \
    && grep -Fq '<meta name="nook-app-kind" content="sentinel"' "$body" \
    && tr -d '\r' < "$headers" | grep -Eiq '^content-security-policy:' \
    && tr -d '\r' < "$headers" | grep -Eiq '^x-content-type-options:[[:space:]]*nosniff' \
    && [ "$sentinel_extension" = "404" ]; then
    sentinel_ok=true
  fi

  [ "$site_ok" = true ] && [ "$simple_ok" = true ] && [ "$sentinel_ok" = true ]
}

verification_passed=false
verification_attempts="${NOOK_PREVIEW_VERIFY_ATTEMPTS:-6}"
verification_delay_seconds="${NOOK_PREVIEW_VERIFY_DELAY_SECONDS:-5}"
if [[ ! "$verification_attempts" =~ ^[1-9][0-9]*$ ]] \
  || [[ ! "$verification_delay_seconds" =~ ^[0-9]+$ ]]; then
  echo "::error::Preview verification retry settings must be non-negative integers with at least one attempt"
  exit 1
fi
for ((attempt = 1; attempt <= verification_attempts; attempt++)); do
  if verify_pages_aliases; then
    verification_passed=true
    break
  fi
  if [ "$attempt" -lt "$verification_attempts" ]; then
    echo "::notice::Pages aliases have not converged after verification attempt $attempt/$verification_attempts (site=$site_status/$retired_status, simple=$simple_status/$simple_extension, sentinel=$sentinel_status/$sentinel_extension)"
    sleep "$verification_delay_seconds"
  fi
done

if [ "$verification_passed" != true ]; then
  echo "::error::Isolated Pages aliases failed verification (site=$site_status/$retired_status, simple=$simple_status/$simple_extension, sentinel=$sentinel_status/$sentinel_extension)"
  exit 1
fi
node .github/scripts/ci-pr-verify-simple-release.ts "$simple_url"
expected_extension_channel="pr-$deployment_tag"
extension_archive="nook-passwords-${expected_extension_channel}.zip"
EXTENSION_METADATA_URL="$site_deployment_url/downloads/extension.json" \
EXTENSION_FETCH_ORIGIN_URL="$site_deployment_url/" \
EXTENSION_CACHE_BUST="$HEAD_SHA" \
EXPECTED_EXTENSION_CHANNEL="$expected_extension_channel" \
EXPECTED_EXTENSION_COMMIT="$HEAD_SHA" \
EXPECTED_EXTENSION_SITE_URL="$site_url/" \
EXPECTED_SIMPLE_VAULT_URL="$simple_url/" \
EXPECTED_SENTINEL_VAULT_URL="$sentinel_url/" \
EXPECTED_EXTENSION_INSTALL_METHOD="manual_zip" \
  bash nook-app/nook-web/nook-web-extension/scripts/verify-deployment.sh
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    echo "preview_url=$preview_url"
    echo "site_url=$site_url"
    echo "simple_url=$simple_url"
    echo "sentinel_url=$sentinel_url"
    echo "extension_url=$site_url/downloads/$extension_archive"
  } >> "$GITHUB_OUTPUT"
fi
