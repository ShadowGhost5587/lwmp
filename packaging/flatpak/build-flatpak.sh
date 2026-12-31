#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MANIFEST="${ROOT_DIR}/packaging/flatpak/io.github.lwmp.Player.yml"
TMP_MANIFEST="${ROOT_DIR}/.io.github.lwmp.Player.build.yml"
BUILD_DIR="${ROOT_DIR}/build-dir"
REPO_DIR="${ROOT_DIR}/repo"
BUNDLE_PATH="${ROOT_DIR}/lwmp.flatpak"

if ! command -v flatpak-builder >/dev/null 2>&1; then
  echo "Error: flatpak-builder is not installed on this system." >&2
  exit 1
fi

cd "${ROOT_DIR}"

HAD_CARGO_CFG=0
if [ -f .cargo/config.toml ]; then
  HAD_CARGO_CFG=1
  cp .cargo/config.toml .cargo/config.toml.bak
fi

cleanup() {
  rm -f "${TMP_MANIFEST}"
  if [ "${HAD_CARGO_CFG}" -eq 1 ] && [ -f .cargo/config.toml.bak ]; then
    mv .cargo/config.toml.bak .cargo/config.toml
  else
    rm -f .cargo/config.toml
    rmdir .cargo 2>/dev/null || true
  fi
}
trap cleanup EXIT

echo "Vendoring Cargo dependencies for offline Flatpak build..."
mkdir -p .cargo
cargo vendor --locked vendor > .cargo/config.toml

echo "Validating desktop entry and AppStream metadata..."
desktop-file-validate packaging/flatpak/io.github.lwmp.Player.desktop
appstreamcli validate --no-net packaging/flatpak/io.github.lwmp.Player.metainfo.xml

# flatpak-builder --sandbox requires local source dirs to sit inside the manifest directory.
sed 's|path: \.\./\.\.|path: .|' "${MANIFEST}" > "${TMP_MANIFEST}"

echo "Building Flatpak package..."
flatpak-builder \
  --force-clean \
  --sandbox \
  --user \
  --install-deps-from=flathub \
  --repo="${REPO_DIR}" \
  "${BUILD_DIR}" \
  "${TMP_MANIFEST}"

echo "Creating redistributable single-file Flatpak bundle: ${BUNDLE_PATH}"
flatpak build-bundle "${REPO_DIR}" "${BUNDLE_PATH}" io.github.lwmp.Player

echo "Done! Install with:"
echo "  flatpak install --user -y ${BUNDLE_PATH}"
echo "Run with:"
echo "  flatpak run io.github.lwmp.Player"
