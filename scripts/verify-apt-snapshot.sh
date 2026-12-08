#!/usr/bin/env bash
set -euo pipefail

(( $# == 3 )) || { echo "usage: $0 SNAPSHOT PRIMARY_FINGERPRINT NEW_OUTPUT_DIR" >&2; exit 1; }
source_dir=$1
fingerprint=${2^^}
output=$3
[[ "$fingerprint" =~ ^([0-9A-F]{40}|[0-9A-F]{64})$ ]] || { echo "invalid APT key fingerprint" >&2; exit 1; }
temp=$(mktemp -d)
trap 'rm -f -- "$temp/Release" "$temp/status" "$temp/pubring.kbx" "$temp/trustdb.gpg"; rmdir -- "$temp"' EXIT
export GNUPGHOME="$temp"
[[ -f "$source_dir/pmca-re-reloaded-archive-keyring.gpg" && ! -L "$source_dir/pmca-re-reloaded-archive-keyring.gpg" &&
   -f "$source_dir/dists/stable/InRelease" && ! -L "$source_dir/dists/stable/InRelease" ]] ||
  { echo "snapshot must contain regular keyring and InRelease files" >&2; exit 1; }
keyring=$(realpath -- "$source_dir/pmca-re-reloaded-archive-keyring.gpg")

keys=$(gpg --no-options --no-default-keyring --no-auto-check-trustdb --trust-model always \
  --batch --with-colons --show-keys "$keyring" \
  | awk -F: '$1=="pub" { primary=1 } $1=="fpr" && primary { print $10; primary=0 }')
[[ "$keys" == "$fingerprint" ]] || { echo "snapshot keyring does not contain exactly the pinned primary key" >&2; exit 1; }
gpgv --keyring "$keyring" --status-fd 1 --output "$temp/Release" \
  "$source_dir/dists/stable/InRelease" > "$temp/status"
awk -v key="$fingerprint" '$2=="VALIDSIG" && ($3==key || $NF==key) { valid=1 } END { exit !valid }' \
  "$temp/status" || { echo "signature is not from the pinned APT key" >&2; exit 1; }

node "$(dirname -- "$0")/verify-apt-snapshot.mjs" "$source_dir" "$temp/Release" "$output"
