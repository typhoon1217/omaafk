#!/bin/sh
# Packs the release tarball that packaging/aur/PKGBUILD installs.
# Usage: packaging/tarball.sh [DIR with the built omaafk and omaafk-gui]
set -eu
cd "$(dirname "$0")/.."
bin=${1:-target/release}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=omaafk-$version-x86_64-linux
work=dist/$name
rm -rf "$work"
mkdir -p "$work"
install -m 755 "$bin/omaafk" "$bin/omaafk-gui" "$work/"
install -m 644 LICENSE README.md packaging/omaafk-gui.desktop gui/assets/omaafk.svg "$work/"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" -C dist -cf - "$name" | gzip -n -9 > "dist/$name.tar.gz"
rm -rf "$work"
(cd dist && sha256sum "$name.tar.gz" | tee "$name.tar.gz.sha256")
