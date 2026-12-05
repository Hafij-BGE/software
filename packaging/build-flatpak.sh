#!/usr/bin/env bash
# Builds a Flatpak bundle (.flatpak) of Craft Suite from a .deb made by packaging/build-deb.sh.
#
# Usage: packaging/build-flatpak.sh CRAFT_SUITE_DEB [OUT_DIR]   (OUT_DIR default: dist/)
#
# Needs flatpak and flatpak-builder with the org.gnome.Platform//48 and org.gnome.Sdk//48
# runtimes (GitHub Actions uses the flatpak-github-actions gnome-48 image). Installs with
# `flatpak install --user craft-suite-<version>.flatpak`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEB="$(realpath "$1")"
OUT="$(realpath -m "${2:-$ROOT/dist}")"
ID=io.github.HafijBGE.CraftSuite
DIR="$ROOT/packaging/flatpak"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK" "$DIR/stage"' EXIT

rm -rf "$DIR/stage"
mkdir -p "$DIR/stage" "$OUT"
if command -v dpkg-deb >/dev/null; then
  dpkg-deb -x "$DEB" "$DIR/stage"
else
  # No dpkg (the Fedora-based Flatpak image): a .deb is an ar archive holding data.tar.*.
  python3 -I - "$DEB" "$DIR/stage" <<'PY'
import io, sys, tarfile
deb, dest = sys.argv[1], sys.argv[2]
data = open(deb, "rb").read()
assert data[:8] == b"!<arch>\n", "not a .deb"
pos = 8
while pos < len(data):
    name = data[pos:pos + 16].decode().strip().rstrip("/")
    size = int(data[pos + 48:pos + 58].decode().strip())
    body = data[pos + 60:pos + 60 + size]
    if name.startswith("data.tar"):
        tarfile.open(fileobj=io.BytesIO(body)).extractall(dest, filter="tar")
        break
    pos += 60 + size + (size % 2)
else:
    sys.exit("no data.tar in the .deb")
PY
fi
cp "$DIR/install.sh" "$DIR/stage/"
VERSION="$(cat "$DIR/stage/usr/share/craft-suite/VERSION")"

flatpak-builder --force-clean --disable-rofiles-fuse --repo="$WORK/repo" "$WORK/build" "$DIR/$ID.yml"
# Every library the programs need comes from the runtime or the app.
missing="$(flatpak-builder --run "$WORK/build" "$DIR/$ID.yml" sh -c 'for f in /app/bin/*; do ldd "$f"; done' | grep 'not found' || true)"
if [ -n "$missing" ]; then
  echo "missing libraries in the Flatpak:" >&2
  echo "$missing" | sort -u >&2
  exit 1
fi
flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
  "$WORK/repo" "$OUT/craft-suite-${VERSION//+/-}.flatpak" "$ID"
echo "==> wrote $OUT/craft-suite-${VERSION//+/-}.flatpak"
