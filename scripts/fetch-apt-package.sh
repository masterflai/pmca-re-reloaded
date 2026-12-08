#!/usr/bin/env bash
set -euo pipefail

(( $# == 1 )) || { echo "usage: $0 OUTPUT_DEB" >&2; exit 1; }
output=$1
project=https://github.com/masterflai/pmca-re-reloaded
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
temp=$(mktemp -d)
trap 'rm -f -- "$temp/SHA256SUMS" "$temp/SHA256SUMS.sig" "$temp/project.pub" "$temp/package"; rmdir -- "$temp"' EXIT
fetch() {
  curl --fail --silent --show-error --location --retry 3 --max-time 120 --proto '=https' "$@"
}

tag=$(fetch https://api.github.com/repos/masterflai/pmca-re-reloaded/releases/latest \
  | jq -er 'select(.draft == false and .prerelease == false) | .tag_name')
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "unexpected stable tag: $tag" >&2; exit 1; }
asset="PMCA-RE.RELOADED_${tag#v}_amd64.deb"
base="$project/releases/download/$tag"
if [[ "$tag" == v1.19.0 ]]; then
  # This release predates the signed checksum list. Pin the reviewed asset.
  digest=07464977c08cb39bf9fa418929881af29bba86d567ba65a4ad6351bcee68aa5b
else
  jq -er .plugins.updater.pubkey "$root/crates/pmca-gui/src-tauri/tauri.conf.json" > "$temp/project.pub"
  fetch "$base/SHA256SUMS" --output "$temp/SHA256SUMS"
  fetch "$base/SHA256SUMS.sig" --output "$temp/SHA256SUMS.sig"
  node "$root/tools/verify-release-signature.mjs" "$temp/project.pub" "$temp/SHA256SUMS" "$temp/SHA256SUMS.sig"
  digest=$(awk -v asset="$asset" '$2 == asset || $2 == ("*" asset) { print $1 }' "$temp/SHA256SUMS")
fi
[[ "$digest" =~ ^[0-9a-f]{64}$ ]] || { echo "expected one SHA-256 for $asset" >&2; exit 1; }
fetch "$base/$asset" --output "$temp/package"
(cd "$temp" && printf '%s  package\n' "$digest" | sha256sum --strict --check)
test "$(dpkg-deb -f "$temp/package" Version)" = "${tag#v}"
cp -- "$temp/package" "$output"
