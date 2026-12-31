#!/usr/bin/env bash
# Builds the RPM for this Fedora or Nobara into dist/.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
version="$(cargo pkgid -p memocho | sed 's/.*[#@]//')"
work="$root/target/rpm"
licenses="$work/THIRD-PARTY-LICENSES.txt"

./scripts/build-release.sh
mkdir -p "$work" dist
./scripts/third-party-licenses.py "$(rustc --print host-tuple)" "$licenses"
rpmbuild -bb --quiet packaging/memocho.spec \
    --define "_topdir $work" \
    --define "root $root" \
    --define "licenses $licenses" \
    --define "app_version $version" \
    --define "_buildhost localhost"
if grep -qF "$HOME" target/dist/memocho; then
    echo "The program mentions $HOME" >&2
    exit 1
fi
cp "$work/RPMS/$(uname -m)/memocho-$version-"*.rpm dist/
ls -l dist/memocho-"$version"-*.rpm
