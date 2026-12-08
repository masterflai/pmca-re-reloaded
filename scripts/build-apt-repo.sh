#!/usr/bin/env bash
set -euo pipefail

die() { printf '%s\n' "$*" >&2; exit 1; }

(( $# >= 3 )) || die "usage: $0 NEW_OUTPUT_DIR SIGNING_KEY_FINGERPRINT PACKAGE.deb [PACKAGE.deb ...]"
output=$1
key=$2
shift 2
[[ "$key" =~ ^([[:xdigit:]]{40}|[[:xdigit:]]{64})$ ]] || die "use a full OpenPGP key fingerprint"

for tool in apt-ftparchive dpkg-deb gpg gpgv; do
  command -v "$tool" >/dev/null || die "required tool not found: $tool"
done

for deb in "$@"; do
  [[ -f "$deb" ]] || die "package not found: $deb"
done
mkdir -- "$output"
pool="$output/pool/main/p/pmca-re-reloaded"
mkdir -p -- "$pool" "$output/dists/stable/main/binary-amd64"
for deb in "$@"; do
  name=$(dpkg-deb -f -- "$deb" Package)
  version=$(dpkg-deb -f -- "$deb" Version)
  arch=$(dpkg-deb -f -- "$deb" Architecture)
  [[ "$name" == pmca-re-reloaded && "$arch" == amd64 ]] || die "unexpected package or architecture: $deb"
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "only final releases belong in stable: $deb"
  target="$pool/${name}_${version}_${arch}.deb"
  [[ ! -e "$target" ]] || die "duplicate package version: $version"
  cp -- "$deb" "$target"
done

cd -- "$output"
suite=dists/stable
index="$suite/main/binary-amd64/Packages"
apt-ftparchive packages pool > "$index"
gzip -n -c "$index" > "$index.gz"
{
  printf 'Valid-Until: %s\n' "$(LC_ALL=C date -u -d '+14 days' -R)"
  apt-ftparchive \
    -o 'APT::FTPArchive::Release::Origin=PMCA-RE RELOADED' \
    -o 'APT::FTPArchive::Release::Label=PMCA-RE RELOADED' \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release "$suite"
} > Release
mv -- Release "$suite/Release"
gpg --batch --export "$key" > pmca-re-reloaded-archive-keyring.gpg
[[ -s pmca-re-reloaded-archive-keyring.gpg ]] || die "could not export the requested public key"
gpg --batch --local-user "$key" --digest-algo SHA256 \
  --output "$suite/InRelease" --clearsign "$suite/Release"
gpgv --keyring "$PWD/pmca-re-reloaded-archive-keyring.gpg" "$suite/InRelease"
