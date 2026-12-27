#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
KERNEL_DIR="${ROOT_DIR}/os/kernel"
SRC_DIR="${KERNEL_DIR}/linux-src"
OUT_DIR="${ROOT_DIR}/os/out"
CONFIG_FRAG="${KERNEL_DIR}/xiara_x86_64.config"

mkdir -p "${KERNEL_DIR}" "${OUT_DIR}"

if [[ ! -f "${SRC_DIR}/Makefile" ]]; then
  echo "[build-kernel] Fetching latest 6.12 LTS release metadata..."
  TARBALL_URL="${KERNEL_URL:-}"
  if [[ -z "${TARBALL_URL}" ]]; then
    TARBALL_URL="$(curl -fsSL https://www.kernel.org/releases.json | \
      grep -oE 'https://cdn\.kernel\.org/pub/linux/kernel/v6\.x/linux-6\.12\.[0-9]+\.tar\.xz' | head -n 1)"
  fi
  echo "[build-kernel] Downloading ${TARBALL_URL}"
  TARBALL="${KERNEL_DIR}/linux.tar.xz"
  curl -fL "${TARBALL_URL}" -o "${TARBALL}"
  rm -rf "${SRC_DIR}"
  mkdir -p "${SRC_DIR}"
  tar -xf "${TARBALL}" -C "${SRC_DIR}" --strip-components=1
  rm -f "${TARBALL}"
fi

echo "[build-kernel] Configuring XiaraOS kernel..."
make -C "${SRC_DIR}" x86_64_defconfig
"${SRC_DIR}/scripts/kconfig/merge_config.sh" -m -O "${SRC_DIR}" "${SRC_DIR}/.config" "${CONFIG_FRAG}"
make -C "${SRC_DIR}" olddefconfig

echo "[build-kernel] Compiling bzImage with $(nproc) threads..."
make -C "${SRC_DIR}" -j"$(nproc)" bzImage

cp "${SRC_DIR}/arch/x86/boot/bzImage" "${OUT_DIR}/bzImage"
echo "[build-kernel] Done: ${OUT_DIR}/bzImage ($(du -h "${OUT_DIR}/bzImage" | cut -f1))"
