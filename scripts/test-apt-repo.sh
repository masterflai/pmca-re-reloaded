#!/usr/bin/env bash
set -euo pipefail

builder="$(cd -- "$(dirname -- "$0")" && pwd)/build-apt-repo.sh"
verifier="$(dirname -- "$builder")/verify-apt-snapshot.sh"
temp=$(mktemp -d)
trap 'gpgconf --kill gpg-agent; rm -r -- "$temp"' EXIT
export GNUPGHOME="$temp/gnupg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-generate-key 'PMCA APT Test' rsa2048 sign 1d
key=$(gpg --batch --with-colons --fingerprint --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }')

fixture="$temp/package"
mkdir -p "$fixture/DEBIAN"
for version in 1.0.0 1.1.0 1.2.0~rc1; do
  cat > "$fixture/DEBIAN/control" <<EOF
Package: pmca-re-reloaded
Version: $version
Architecture: amd64
Maintainer: PMCA-RE RELOADED <noreply@example.invalid>
Description: PMCA APT test fixture
EOF
  dpkg-deb --root-owner-group --build "$fixture" "$temp/$version.deb"
done

if bash "$builder" "$temp/prerelease" "$key" "$temp/1.2.0~rc1.deb"; then
  echo 'A prerelease was accepted into stable' >&2
  exit 1
fi

mkdir -p "$temp/lists" "$temp/download"
touch "$temp/status"
apt_options=(
  -o "Dir::Etc::sourcelist=$temp/pmca.sources"
  -o Dir::Etc::sourceparts=-
  -o "Dir::State::lists=$temp/lists"
  -o "Dir::State::status=$temp/status"
  -o "APT::Sandbox::User=$(id -un)"
)

for version in 1.0.0 1.1.0; do
  repo="$temp/repo-$version"
  bash "$builder" "$repo" "$key" "$temp/$version.deb"
  bash "$verifier" "$repo" "$key" "$temp/publish-$version"
  repo="$temp/publish-$version"
  cat > "$temp/pmca.sources" <<EOF
Types: deb
URIs: file:$repo
Suites: stable
Components: main
Architectures: amd64
Signed-By: $repo/pmca-re-reloaded-archive-keyring.gpg
EOF
  apt-get "${apt_options[@]}" -o APT::Update::Error-Mode=any update
  (cd "$temp/download" && apt-get "${apt_options[@]}" download pmca-re-reloaded)
  cmp "$temp/$version.deb" "$temp/download/pmca-re-reloaded_${version}_amd64.deb"

  # Simulate an installed first version without altering the host dpkg database.
  if [[ "$version" == 1.0.0 ]]; then
    {
      sed 's/^Version:.*/Version: 1.0.0/' "$fixture/DEBIAN/control"
      printf 'Status: install ok installed\n'
    } > "$temp/status"
  fi
done
apt-get "${apt_options[@]}" --simulate --only-upgrade install pmca-re-reloaded \
  | grep -F 'Inst pmca-re-reloaded [1.0.0] (1.1.0'

if bash "$verifier" "$repo" 0000000000000000000000000000000000000000 "$temp/wrong-key"; then
  echo 'The publisher accepted an unpinned key' >&2
  exit 1
fi
printf 'modified package\n' >> "$repo/pool/main/p/pmca-re-reloaded/pmca-re-reloaded_1.1.0_amd64.deb"
if bash "$verifier" "$repo" "$key" "$temp/modified-package"; then
  echo 'The publisher accepted a modified package' >&2
  exit 1
fi

sed -i 's/^Origin:.*/Origin: Modified/' "$repo/dists/stable/InRelease"
if apt-get "${apt_options[@]}" -o APT::Update::Error-Mode=any update; then
  echo 'APT accepted modified signed metadata' >&2
  exit 1
fi
