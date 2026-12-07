#!/usr/bin/env bash
# Verify the actual reader on its pinned mount and the deployment-wide chooser.
set -euo pipefail
origin="${1:?Simple origin required}"
tag="${2:?Release tag required}"
sha="${3:?Release commit required}"
pinned="$origin/releases/$tag"
body="$(mktemp)"
trap 'rm -f "$body"' EXIT

curl -fsS "$pinned/release.json" | jq -e --arg sha "$sha" --arg tag "$tag" '.tag == $tag and .commit == $sha' >/dev/null
for route in vault identity/devices; do
  curl -fsS "$pinned/$route" -o "$body"
  grep -Fq 'name="nook-app-kind" content="simple"' "$body"
  grep -Fq 'id="nook-release-build"' "$body"
  grep -Fq "$sha" "$body"
done

for route in releases/ releases/ru; do
  curl -fsS "$origin/$route" -o "$body"
  grep -Fq 'id="nook-release-build"' "$body"
  grep -Fq "$sha" "$body"
  grep -Fq 'src="../assets/' "$body"

  curl -fsS "$pinned/$route" -o "$body"
  grep -Fq "<meta http-equiv=\"refresh\" content=\"0;url=/$route\">" "$body"
done
