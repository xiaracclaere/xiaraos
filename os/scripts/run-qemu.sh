#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${ROOT_DIR}/os/out"
KERNEL="${OUT_DIR}/bzImage"
INITRD="${OUT_DIR}/initramfs.cpio.zst"
APPS_IMG="${OUT_DIR}/xiara-apps.ext4"
DATA_IMG="${OUT_DIR}/xiara-data.ext4"

if [[ ! -f "${KERNEL}" ]]; then
  echo "Missing ${KERNEL}. Run os/scripts/build-kernel.sh first." >&2
  exit 1
fi
if [[ ! -f "${INITRD}" ]]; then
  echo "Missing ${INITRD}. Run os/scripts/build-initramfs.sh first." >&2
  exit 1
fi

KVM_ARGS=()
if [[ -w /dev/kvm ]]; then
  KVM_ARGS=(-enable-kvm -cpu host)
else
  KVM_ARGS=(-cpu max)
fi

APPS_ARGS=()
if [[ -f "${APPS_IMG}" ]]; then
  APPS_ARGS=(-drive "file=${APPS_IMG},if=virtio,format=raw,readonly=on")
fi

NET_ARGS=(-netdev user,id=net0 -device virtio-net-pci,netdev=net0)

if [[ "${1:-}" == "--smoke-test" ]]; then
  LOG_FILE="/tmp/xiara_qemu_smoke.log"
  rm -f "${LOG_FILE}"
  timeout 45s qemu-system-x86_64 \
    "${KVM_ARGS[@]}" -m 4G -smp 4 \
    -kernel "${KERNEL}" \
    -initrd "${INITRD}" \
    "${APPS_ARGS[@]}" \
    -append "console=ttyS0,115200 rootfstype=tmpfs XIARA_MAX_FRAMES=5 XIARA_POWEROFF=1" \
    -vga none \
    -device virtio-gpu-pci \
    -device virtio-keyboard-pci \
    -device virtio-tablet-pci \
    -display none \
    -serial "file:${LOG_FILE}" \
    -no-reboot
  cat "${LOG_FILE}"
elif [[ "${1:-}" == "--firefox-test" ]]; then
  LOG_FILE="/tmp/xiara_qemu_firefox.log"
  rm -f "${LOG_FILE}"
  timeout 90s qemu-system-x86_64 \
    "${KVM_ARGS[@]}" -m 4G -smp 4 \
    -kernel "${KERNEL}" \
    -initrd "${INITRD}" \
    "${APPS_ARGS[@]}" \
    "${NET_ARGS[@]}" \
    -append "console=ttyS0,115200 rootfstype=tmpfs ip=dhcp XIARA_AUTO_LAUNCH=firefox XIARA_STOP_ON_CLIENT_MAP=1 XIARA_POWEROFF=1" \
    -vga none \
    -device virtio-gpu-pci \
    -device virtio-keyboard-pci \
    -device virtio-tablet-pci \
    -display none \
    -serial "file:${LOG_FILE}" \
    -no-reboot
  cat "${LOG_FILE}"
else
  if [[ ! -f "${DATA_IMG}" ]]; then
    echo "[run-qemu] Creating sparse 8G persistent data disk: ${DATA_IMG}"
    truncate -s 8G "${DATA_IMG}"
    mkfs.ext4 -F -q -L XIARA_DATA "${DATA_IMG}"
  fi
  DATA_ARGS=(-drive "file=${DATA_IMG},if=virtio,format=raw")
  exec qemu-system-x86_64 \
    "${KVM_ARGS[@]}" -m 4G -smp 4 \
    -kernel "${KERNEL}" \
    -initrd "${INITRD}" \
    "${APPS_ARGS[@]}" \
    "${DATA_ARGS[@]}" \
    "${NET_ARGS[@]}" \
    -append "console=ttyS0 rootfstype=tmpfs ip=dhcp" \
    -vga none \
    -device virtio-gpu-pci,edid=on \
    -device virtio-keyboard-pci \
    -device virtio-tablet-pci \
    -display gtk,zoom-to-fit=on \
    -serial stdio
fi
