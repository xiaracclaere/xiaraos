#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${ROOT_DIR}/os/out"
ROOTFS="${OUT_DIR}/rootfs"

echo "[build-initramfs] Building release xiara-init and xiara-compositor..."
cargo build --release -p xiara-init -p xiara-compositor --manifest-path "${ROOT_DIR}/Cargo.toml"

rm -rf "${ROOTFS}"
mkdir -p "${ROOTFS}"/{bin,etc/xiaraui,dev,proc,sys,run,tmp,lib64,usr/lib64,usr/share/vulkan/icd.d,usr/share/X11}

cp "${ROOT_DIR}/target/release/xiara-init" "${ROOTFS}/init"
chmod 755 "${ROOTFS}/init"
cp "${ROOT_DIR}/target/release/xiara-compositor" "${ROOTFS}/bin/xiaraui"
chmod 755 "${ROOTFS}/bin/xiaraui"

if command -v seatd >/dev/null 2>&1; then
  cp "$(command -v seatd)" "${ROOTFS}/bin/seatd"
  chmod 755 "${ROOTFS}/bin/seatd"
fi

cp "${ROOT_DIR}"/ui/*.xiaraui "${ROOTFS}/etc/xiaraui/"
if [[ -d "${ROOT_DIR}/ui/assets" ]]; then
  mkdir -p "${ROOTFS}/etc/xiaraui/assets"
  cp -a "${ROOT_DIR}/ui/assets/." "${ROOTFS}/etc/xiaraui/assets/"
fi

# Copy Vulkan ICDs (Lavapipe + VirtIO Venus)
for icd in lvp_icd.x86_64.json virtio_icd.x86_64.json; do
  if [[ -f "/usr/share/vulkan/icd.d/${icd}" ]]; then
    cp "/usr/share/vulkan/icd.d/${icd}" "${ROOTFS}/usr/share/vulkan/icd.d/${icd}"
  fi
done

copy_lib_and_deps() {
  local target="$1"
  [[ -e "${target}" ]] || return 0
  ldd "${target}" 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i ~ /^\//) print $i}' | sort -u | while read -r lib; do
    if [[ -f "${lib}" ]]; then
      local dir
      dir="$(dirname "${lib}")"
      mkdir -p "${ROOTFS}${dir}"
      cp -nL "${lib}" "${ROOTFS}${lib}" 2>/dev/null || true
    fi
  done
}

# Dynamic linker
for ldso in /lib64/ld-linux-x86-64.so.2 /usr/lib64/ld-linux-x86-64.so.2; do
  if [[ -f "${ldso}" ]]; then
    mkdir -p "${ROOTFS}$(dirname "${ldso}")"
    cp -nL "${ldso}" "${ROOTFS}${ldso}" 2>/dev/null || true
  fi
done

copy_lib_and_deps "${ROOTFS}/init"
copy_lib_and_deps "${ROOTFS}/bin/xiaraui"
[[ -f "${ROOTFS}/bin/seatd" ]] && copy_lib_and_deps "${ROOTFS}/bin/seatd"

for drv in /usr/lib64/libvulkan_lvp.so /usr/lib64/libvulkan_virtio.so; do
  if [[ -f "${drv}" ]]; then
    cp -nL "${drv}" "${ROOTFS}${drv}" 2>/dev/null || true
    copy_lib_and_deps "${drv}"
  fi
done

# xkbcommon data so keyboard setup initializes cleanly (Fedora 45 uses xkeyboard-config-2)
for xkb_dir in /usr/share/xkeyboard-config-2 /usr/share/X11/xkb; do
  if [[ -d "${xkb_dir}" ]]; then
    mkdir -p "${ROOTFS}$(dirname "${xkb_dir}")"
    cp -a "${xkb_dir}" "${ROOTFS}${xkb_dir}"
  fi
done

# Create minimal /etc/passwd and /etc/group
printf 'root:x:0:0:root:/:/init\n' > "${ROOTFS}/etc/passwd"
printf 'root:x:0:\n' > "${ROOTFS}/etc/group"

# Symlink /lib -> /usr/lib, /lib64 -> /usr/lib64 if needed
echo "[build-initramfs] Packing ${OUT_DIR}/initramfs.cpio.zst..."
(
  cd "${ROOTFS}"
  find . -print0 | cpio --null -H newc -o --quiet | zstd -T0 -3 -f -o "${OUT_DIR}/initramfs.cpio.zst"
)
echo "[build-initramfs] Done: ${OUT_DIR}/initramfs.cpio.zst ($(du -h "${OUT_DIR}/initramfs.cpio.zst" | cut -f1))"
