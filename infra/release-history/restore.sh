#!/usr/bin/env bash
# Restore and verify every original file before publishing the archive directory.
set -eu
root="$(cd "$(dirname "$0")/../.." && pwd)"
HISTORY_BASELINE="${HISTORY_BASELINE:-$root/infra/release-history/v3.0.1}"
HISTORY_TARGET="${HISTORY_TARGET:-$root/nook-app/nook-web/nook-vault-simple/dist/simple}"
HISTORY_EXTENSION="${HISTORY_EXTENSION:-https://github.com/meta-secret/nook/releases/download/v3.0.1/nook-passwords-meta-secret-3.0.1.zip}"
verify_site() {
  (cd "$1" && sha256sum -c "$HISTORY_BASELINE/site.sha256" &&
    test -z "$(find . -type l)" &&
    test "$(find . -type f | wc -l)" -eq "$(wc -l < "$HISTORY_BASELINE/site.sha256")")
}
if [ -d "$HISTORY_TARGET" ]; then
  verify_site "$HISTORY_TARGET"
else
  staging="$(mktemp -d "$(dirname "$HISTORY_TARGET")/.history.XXXXXX")"
  trap 'rm -rf "$staging"' EXIT
  (cd "$HISTORY_BASELINE" && sha256sum -c archive.sha256)
  tar -xzf "$HISTORY_BASELINE/simple-site.tar.gz" -C "$staging"
  if [ "$HISTORY_EXTENSION" != embedded ]; then
    curl --fail --show-error --silent --location --proto '=https' --proto-redir '=https' \
      "$HISTORY_EXTENSION" --output "$staging/downloads/${HISTORY_EXTENSION##*/}"
  fi
  verify_site "$staging"
  mv "$staging" "$HISTORY_TARGET"
fi
