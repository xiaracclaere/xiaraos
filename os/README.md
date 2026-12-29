# XiaraOS System Build & Boot

This directory holds the kernel configuration, CSD-blocking preload library, and build/boot scripts for standalone **XiaraOS Beta v0.3**.

## Structure

- `kernel/xiara_x86_64.config` — Kernel fragment merged over Linux 6.12 LTS `x86_64_defconfig` (`DRM_VIRTIO_GPU`, `VIRTIO_INPUT`, `VIRTIO_BLK`, `VIRTIO_NET`, `USER_NS`, `OVERLAY_FS`, `UNIX98_PTYS`, `EFI_STUB`, `RD_ZSTD`).
- `nocsd/xiara_nocsd.c` — Pure-C `LD_PRELOAD` library (`libxiara_nocsd.so`) that enforces `gtk_window_set_decorated(window, FALSE)` on GTK3 windows/dialogs so only XiaraOS draws window controls.
- `scripts/build-kernel.sh` — Fetches and compiles Linux 6.12 LTS `os/out/bzImage`.
- `scripts/build-initramfs.sh` — Compiles release `xiara-init` and `xiara-compositor`, packs lean `os/out/initramfs.cpio.zst` (~62 MB).
- `scripts/build-apps-img.sh` — Stages Firefox 162, Thunar, Geany, Foot Terminal, `htop`, Galculator, Ristretto, `bash` + coreutils, `glycin-loaders`, `bwrap`, `C.utf8` locale, `libxiara_nocsd.so`, fonts, and TLS certs into `os/out/xiara-apps.ext4` (~541 MB).
- `scripts/build-uefi-img.sh` — Builds FAT32 UEFI boot image `os/out/xiaraos-uefi.img` (~77 MB).
- `scripts/run-qemu.sh` — Boots XiaraOS in QEMU with KVM, VirtIO GPU/keyboard/tablet/net, and `xiara-apps.ext4`. Supports `--smoke-test` and `--firefox-test`.
