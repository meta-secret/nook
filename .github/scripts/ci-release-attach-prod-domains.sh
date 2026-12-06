#!/usr/bin/env bash
# Attach and verify isolated production Simple/Sentinel domains.
#
# Required env:
#   CLOUDFLARE_API_TOKEN, CLOUDFLARE_ACCOUNT_ID, RELEASE_SHA
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

: "${CLOUDFLARE_API_TOKEN:?CLOUDFLARE_API_TOKEN is required}"
: "${CLOUDFLARE_ACCOUNT_ID:?CLOUDFLARE_ACCOUNT_ID is required}"
: "${RELEASE_SHA:?RELEASE_SHA is required}"
: "${RELEASE_TAG:?RELEASE_TAG is required}"

api() {
  curl -fsS \
    -H "Authorization: Bearer $CLOUDFLARE_API_TOKEN" \
    -H "Content-Type: application/json" \
    "$@"
}
api_json() {
  response="$(api "$@")"
  printf '%s' "$response" | jq -e '.success == true' >/dev/null
  printf '%s' "$response"
}
zone_id="$(api_json 'https://api.cloudflare.com/client/v4/zones?name=nokey.sh' | jq -er '.result[0].id')"
alias_manifest=".nook/simple-release-links/hosts.json"
specs=("simple.nokey.sh:nokey-simple" "sentinel.nokey.sh:nokey-sentinel")
release_hosts="$(jq -er 'keys[]' "$alias_manifest")"
if [[ "${1:-}" == release-links ]]; then
  specs=()
  while IFS= read -r host; do
    specs+=("$host:nokey-simple-release-links")
  done <<< "$release_hosts"
fi
previous_project=""
for spec in "${specs[@]}"; do
  domain="${spec%%:*}"
  project="${spec#*:}"
  app_kind="${domain%%.*}"
  pages_host="$project.pages.dev"
  if [ "$project" != "$previous_project" ]; then
    project_url="https://api.cloudflare.com/client/v4/accounts/$CLOUDFLARE_ACCOUNT_ID/pages/projects/$project"
    domains="$(api_json "$project_url" | jq -ce '.result.domains | arrays')"
    previous_project="$project"
  fi
  if ! jq -e --arg domain "$domain" 'index($domain) != null' <<< "$domains" >/dev/null; then
    api_json -X POST \
      --data "$(jq -nc --arg name "$domain" '{name: $name}')" \
      "https://api.cloudflare.com/client/v4/accounts/$CLOUDFLARE_ACCOUNT_ID/pages/projects/$project/domains" >/dev/null
  fi
  records="$(api_json "https://api.cloudflare.com/client/v4/zones/$zone_id/dns_records?name=$domain")"
  record_id="$(printf '%s' "$records" | jq -r '.result[0].id // empty')"
  payload="$(jq -nc --arg name "$domain" --arg content "$pages_host" '{type:"CNAME",name:$name,content:$content,ttl:1,proxied:true}')"
  if [ -z "$record_id" ]; then
    api_json -X POST --data "$payload" "https://api.cloudflare.com/client/v4/zones/$zone_id/dns_records" >/dev/null
  elif [ "$(printf '%s' "$records" | jq -r --arg content "$pages_host" '.result[0].type == "CNAME" and .result[0].content == $content and .result[0].proxied == true')" != true ]; then
    if [ "$project" = nokey-simple-release-links ]; then
      echo "Existing DNS record for $domain conflicts with the release link project" >&2
      exit 1
    fi
    api_json -X PUT --data "$payload" "https://api.cloudflare.com/client/v4/zones/$zone_id/dns_records/$record_id" >/dev/null
  fi
  if [ "$project" = nokey-simple-release-links ]; then
    reached="$(curl --silent --show-error --output /dev/null --write-out '%{http_code} %{redirect_url}' "https://$domain/")"
    target_path="$(jq -er --arg domain "$domain" '.[$domain]' "$alias_manifest")"
    if [ "$reached" != "302 https://simple.nokey.sh$target_path" ]; then
      echo "Release domain $domain returned an unexpected redirect: $reached" >&2
      exit 1
    fi
    continue
  fi
  headers="$(mktemp)"
  body="$(mktemp)"
  root_status="$(curl -sS -L -D "$headers" -o "$body" -w '%{http_code}' "https://$domain/" || true)"
  release_status="$(curl -sS -L -o "$body.release" -w '%{http_code}' "https://$domain/release.json" || true)"
  release_commit="$(jq -r '.commit // empty' "$body.release" 2>/dev/null || true)"
  if [ "$root_status" != 200 ] \
    || ! grep -Fq "name=\"nook-app-kind\" content=\"$app_kind\"" "$body" \
    || ! grep -Fiq 'content-security-policy:' "$headers" \
    || ! grep -Fiq 'x-content-type-options: nosniff' "$headers" \
    || [ "$release_status" != 200 ] \
    || [ "$release_commit" != "$RELEASE_SHA" ]; then
    rm -f "$headers" "$body" "$body.release"
    echo "$domain failed release verification (root=$root_status, release=$release_status, commit=${release_commit:-missing}, expected=$RELEASE_SHA)" >&2
    exit 1
  fi
  if [ "$app_kind" = simple ]; then
    pinned="https://$domain/releases/$RELEASE_TAG"
    curl -fsS "$pinned/release.json" | jq -e --arg sha "$RELEASE_SHA" --arg tag "$RELEASE_TAG" '.tag == $tag and .commit == $sha' >/dev/null
    for route in releases/ releases/ru; do
      for mount in "https://$domain" "$pinned"; do
        curl -fsS "$mount/$route" -o "$body"
        grep -Fq 'id="nook-release-build"' "$body"
        grep -Fq "$RELEASE_SHA" "$body"
        grep -Fq 'src="../assets/' "$body"
      done
    done
    curl -fsS "$pinned/identity/devices" -o "$body"
    grep -Fq 'name="nook-app-kind" content="simple"' "$body"
  fi
  rm -f "$headers" "$body" "$body.release"
  extension_status="$(curl -sS -o /dev/null -w '%{http_code}' "https://$domain/extension-connect")"
  if [ "$app_kind" = simple ] && [ "$extension_status" != 200 ]; then
    echo "Simple Vault extension route returned HTTP $extension_status" >&2
    exit 1
  fi
  if [ "$app_kind" = sentinel ] && [ "$extension_status" != 404 ]; then
    echo "Sentinel Vault extension route must return HTTP 404, received $extension_status" >&2
    exit 1
  fi
done
