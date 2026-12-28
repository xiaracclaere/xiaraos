SHELL := /usr/bin/env bash
IN_TOOLBOX := $(shell test -f /run/.containerenv && echo 1 || echo 0)
ifeq ($(IN_TOOLBOX),1)
RUN :=
else
RUN := toolbox run -c xiara-dev --
endif

.PHONY: setup build test run paint kernel initramfs apps-img qemu qemu-test uefi-img all

setup:
	toolbox list | grep -q 'xiara-dev' || toolbox create --assumeyes xiara-dev
	toolbox run -c xiara-dev -- sudo dnf install -y --skip-unavailable \
		gcc clang make pkgconf-pkg-config rust cargo \
		wlroots-devel wayland-devel wayland-protocols-devel \
		pixman-devel libxkbcommon-devel libinput-devel libdrm-devel \
		mesa-libgbm-devel seatd libseat-devel \
		vulkan-headers vulkan-loader-devel vulkan-tools mesa-vulkan-drivers \
		bc bison flex perl openssl-devel elfutils-libelf-devel cpio zstd tar xz curl \
		qemu-system-x86 edk2-ovmf mtools dosfstools e2fsprogs glslc glslang \
		foot htop geany thunar galculator ristretto pacman flatpak

build:
	$(RUN) cargo build --workspace
	$(RUN) gcc -shared -fPIC -O2 -o os/out/libxiara_nocsd.so os/nocsd/xiara_nocsd.c -ldl

test:
	$(RUN) cargo test --workspace

run:
	$(RUN) cargo run -p xiara-compositor

paint:
	$(RUN) python3 tools/xiara-paint/xiara_paint.py

kernel:
	$(RUN) ./os/scripts/build-kernel.sh

initramfs:
	$(RUN) ./os/scripts/build-initramfs.sh

apps-img:
	$(RUN) ./os/scripts/build-apps-img.sh

qemu:
	$(RUN) ./os/scripts/run-qemu.sh

qemu-test:
	$(RUN) ./os/scripts/run-qemu.sh --smoke-test

uefi-img:
	$(RUN) ./os/scripts/build-uefi-img.sh

all: test kernel initramfs apps-img qemu-test uefi-img
