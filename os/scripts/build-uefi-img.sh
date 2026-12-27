#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${ROOT_DIR}/os/out"
KERNEL="${OUT_DIR}/bzImage"
INITRD="${OUT_DIR}/initramfs.cpio.zst"
IMG="${OUT_DIR}/xiaraos-uefi.img"

if [[ ! -f "${KERNEL}" || ! -f "${INITRD}" ]]; then
  echo "Missing bzImage or initramfs.cpio.zst in ${OUT_DIR}" >&2
  exit 1
fi

KSIZE=$(stat -c%s "${KERNEL}")
ISIZE=$(stat -c%s "${INITRD}")
TOTAL_MB=$(( (KSIZE + ISIZE) / 1048576 + 32 ))

rm -f "${IMG}"
truncate -s "${TOTAL_MB}M" "${IMG}"
mkfs.vfat -F 32 -n XIARAOS "${IMG}"

mmd -i "${IMG}" ::/EFI
mmd -i "${IMG}" ::/EFI/BOOT
mcopy -i "${IMG}" "${KERNEL}" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "${IMG}" "${INITRD}" ::/initramfs.cpio.zst

STARTUP_NSH="${OUT_DIR}/startup.nsh"
printf '\\EFI\\BOOT\\BOOTX64.EFI initrd=\\initramfs.cpio.zst console=ttyS0\r\n' > "${STARTUP_NSH}"
mcopy -i "${IMG}" "${STARTUP_NSH}" ::/startup.nsh
rm -f "${STARTUP_NSH}"

echo "[build-uefi-img] Done: ${IMG} ($(du -h "${IMG}" | cut -f1))"
mdir -i "${IMG}" ::/EFI/BOOT
