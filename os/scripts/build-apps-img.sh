#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${ROOT_DIR}/os/out"
APPS="${OUT_DIR}/apps-rootfs"
IMG="${OUT_DIR}/xiara-apps.ext4"

echo "[build-apps-img] Staging Firefox + popular Wayland/GTK3 apps + CLI runtime..."
if [[ -d "${APPS}" ]]; then
  chmod -R u+w "${APPS}" 2>/dev/null || true
  rm -rf "${APPS}"
fi
mkdir -p "${APPS}"/{usr/bin,usr/lib64,usr/share,etc}

# 1. Copy Firefox directory (exclude bulky extra language packs; built-in English omni.ja remains)
mkdir -p "${APPS}/usr/lib64/firefox"
cp -a /usr/lib64/firefox/. "${APPS}/usr/lib64/firefox/"
rm -f "${APPS}/usr/lib64/firefox/browser/extensions/langpack-"*.xpi 2>/dev/null || true

# Direct symlink so we don't need /bin/bash wrapper inside minimal initramfs
ln -sf /usr/lib64/firefox/firefox "${APPS}/usr/bin/firefox"

# Build libxiara_nocsd.so (blocks GTK3/GTK4 CSD titlebars and window controls)
if [[ -f "${ROOT_DIR}/os/nocsd/xiara_nocsd.c" ]]; then
  mkdir -p "${OUT_DIR}" "${APPS}/usr/lib64"
  gcc -shared -fPIC -O2 -o "${OUT_DIR}/libxiara_nocsd.so" "${ROOT_DIR}/os/nocsd/xiara_nocsd.c" -ldl
  cp -f "${OUT_DIR}/libxiara_nocsd.so" "${APPS}/usr/lib64/libxiara_nocsd.so"
fi

# Copy bubblewrap (bwrap) required by Fedora 45 glycin-loaders for GTK3 PNG/SVG icons
if [[ -x /usr/bin/bwrap ]]; then
  cp -a /usr/bin/bwrap "${APPS}/usr/bin/bwrap"
fi

# 2. Copy popular desktop apps, package managers (pacman, flatpak), and essential CLI utilities for Foot Terminal
for bin in \
  foot htop geany thunar galculator ristretto \
  pacman pacman-key flatpak ostree xdg-dbus-proxy \
  gpg gpgconf gpg-agent gpgv gpg-connect-agent dirmngr bsdtar \
  bash ls cat pwd cp mv rm mkdir rmdir echo head tail grep find uname \
  sed awk tr cut basename dirname readlink install chown \
  ps free df ip curl clear tput env id whoami touch chmod ln wc sort less which; do
  src="$(command -v "${bin}" 2>/dev/null || true)"
  if [[ -n "${src}" && -f "${src}" ]]; then
    cp -L "${src}" "${APPS}/usr/bin/${bin}"
    chmod 755 "${APPS}/usr/bin/${bin}"
  fi
done
if [[ -f "${APPS}/usr/bin/bash" ]]; then
  ln -sf bash "${APPS}/usr/bin/sh"
fi

# 3. Helper to copy a shared library and its ldd dependencies
copy_deps() {
  local target="$1"
  [[ -e "${target}" ]] || return 0
  (ldd "${target}" 2>/dev/null || true) | awk '{for(i=1;i<=NF;i++) if($i ~ /^\//) print $i}' | sort -u | while read -r lib; do
    if [[ -f "${lib}" ]]; then
      local dir
      dir="$(dirname "${lib}")"
      mkdir -p "${APPS}${dir}"
      cp -nL "${lib}" "${APPS}${lib}" 2>/dev/null || true
    fi
  done
}

copy_one_lib() {
  local lib="$1"
  if [[ -e "${lib}" ]]; then
    local dir
    dir="$(dirname "${lib}")"
    mkdir -p "${APPS}${dir}"
    cp -nL "${lib}" "${APPS}${lib}" 2>/dev/null || true
    copy_deps "${lib}"
  fi
}

# 4. Firefox & app binaries and bundled .so deps
copy_deps /usr/lib64/firefox/firefox
for so in /usr/lib64/firefox/*.so; do
  [[ -f "${so}" ]] && copy_deps "${so}"
done
for bin in "${APPS}"/usr/bin/*; do
  [[ -f "${bin}" && ! -L "${bin}" ]] && copy_deps "${bin}"
done

# 5. GTK3 / Wayland / NSS / TLS / DNS / C++ runtime libs loaded dynamically via dlopen
for lib in \
  /usr/lib64/libgtk-3.so.0 \
  /usr/lib64/libgdk-3.so.0 \
  /usr/lib64/libwayland-client.so.0 \
  /usr/lib64/libwayland-cursor.so.0 \
  /usr/lib64/libwayland-egl.so.1 \
  /usr/lib64/libnss3.so \
  /usr/lib64/libssl3.so \
  /usr/lib64/libsmime3.so \
  /usr/lib64/libsoftokn3.so \
  /usr/lib64/libfreeblpriv3.so \
  /usr/lib64/libnssckbi.so \
  /usr/lib64/libnss_files.so.2 \
  /usr/lib64/libnss_dns.so.2 \
  /usr/lib64/libresolv.so.2 \
  /usr/lib64/libgcc_s.so.1 \
  /usr/lib64/libstdc++.so.6 \
  /usr/lib64/libGL.so.1 \
  /usr/lib64/libEGL.so.1 \
  /usr/lib64/libgbm.so.1 \
  /usr/lib64/libdbus-1.so.3 \
  /usr/lib64/libxkbcommon.so.0; do
  copy_one_lib "${lib}"
done

# 6. Runtime plugin/module directories
for dir in \
  /usr/lib64/gdk-pixbuf-2.0/2.10.0 \
  /usr/lib64/gio/modules \
  /usr/lib64/gvfs \
  /usr/lib64/gconv \
  /usr/lib64/thunarx-3 \
  /usr/libexec/glycin-loaders \
  /usr/share/glycin-loaders; do
  if [[ -d "${dir}" ]]; then
    mkdir -p "${APPS}$(dirname "${dir}")"
    cp -a "${dir}" "${APPS}${dir}"
  fi
done

for so in \
  "${APPS}"/usr/lib64/gdk-pixbuf-2.0/2.10.0/loaders/*.so \
  "${APPS}"/usr/lib64/gio/modules/*.so \
  "${APPS}"/usr/lib64/gvfs/*.so \
  "${APPS}"/usr/lib64/thunarx-3/*.so; do
  [[ -f "${so}" ]] && copy_deps "${so}"
done
for bin in "${APPS}"/usr/libexec/glycin-loaders/2+/*; do
  [[ -f "${bin}" ]] && copy_deps "${bin}"
done
# Remove gvfsdbus module (no gvfs daemon in minimal OS)
rm -f "${APPS}/usr/lib64/gio/modules/libgvfsdbus.so"

# Second transitive pass across all copied libraries in APPS/usr/lib64
echo "[build-apps-img] Running transitive shared library pass..."
for so in "${APPS}"/usr/lib64/*.so* "${APPS}"/lib64/*.so*; do
  [[ -f "${so}" ]] && copy_deps "${so}"
done

# 7. GLib schemas, Fontconfig, fonts, icons, app data, terminfo, MIME, TLS root certs, pacman keyrings
for dir in \
  /usr/share/glib-2.0/schemas \
  /etc/fonts \
  /usr/share/mime \
  /usr/share/icons/hicolor \
  /usr/share/geany \
  /usr/share/galculator \
  /usr/share/Thunar \
  /usr/share/ristretto \
  /usr/share/foot \
  /usr/share/terminfo/f \
  /usr/share/terminfo/x \
  /usr/lib/locale/C.utf8 \
  /usr/share/pacman/keyrings \
  /etc/pki/ca-trust/extracted/pem \
  /etc/pki/tls/certs \
  /etc/flatpak \
  /usr/share/flatpak; do
  if [[ -d "${dir}" ]]; then
    mkdir -p "${APPS}$(dirname "${dir}")"
    cp -a "${dir}" "${APPS}${dir}"
  fi
done
mkdir -p "${APPS}/etc/pacman.d/gnupg" "${APPS}/var/lib/pacman" "${APPS}/var/cache/pacman/pkg" "${APPS}/var/lib/flatpak" "${APPS}/var/log" "${APPS}/var/tmp" "${APPS}/usr/lib"
if [[ -f /etc/pacman.d/mirrorlist ]]; then
  cp -a /etc/pacman.d/mirrorlist "${APPS}/etc/pacman.d/mirrorlist"
fi
# Copy only world-readable public Arch Linux keyring files (never private keys)
for kf in pubring.gpg trustdb.gpg gpg.conf gpg-agent.conf .gpg-v21-migrated; do
  if [[ -f "/etc/pacman.d/gnupg/${kf}" && -r "/etc/pacman.d/gnupg/${kf}" ]]; then
    cp -a "/etc/pacman.d/gnupg/${kf}" "${APPS}/etc/pacman.d/gnupg/${kf}"
  fi
done
if [[ -f /etc/pacman.conf ]]; then
  cp -a /etc/pacman.conf "${APPS}/etc/pacman.conf"
  sed -i '/^\[options\]/a \
NoExtract = bin bin/* sbin sbin/* lib64 lib64/* usr/lib64 usr/lib64/* usr/sbin usr/sbin/*\n\
NoExtract = usr/lib/libc.so.6 usr/lib/ld-linux-x86-64.so.2\n\
NoExtract = etc/hosts etc/resolv.conf etc/nsswitch.conf etc/mtab etc/passwd etc/group etc/shadow etc/gshadow etc/machine-id etc/shells etc/profile etc/pacman.conf etc/pacman.d/*\n\
NoExtract = usr/bin/bash usr/bin/sh usr/bin/pacman usr/bin/pacman-key usr/bin/flatpak usr/bin/bwrap usr/bin/foot usr/bin/firefox usr/bin/thunar usr/bin/geany usr/bin/htop usr/bin/galculator usr/bin/ristretto' "${APPS}/etc/pacman.conf"
fi
# Wrap /usr/bin/pacman so -S/-U installs pass --overwrite '*' for pre-bundled shared files
if [[ -f "${APPS}/usr/bin/pacman" && ! -L "${APPS}/usr/bin/pacman" ]]; then
  mv "${APPS}/usr/bin/pacman" "${APPS}/usr/lib64/pacman.bin"
  cat > "${APPS}/usr/bin/pacman" <<'EOF'
#!/bin/sh
has_overwrite=0
has_sync=0
for arg in "$@"; do
  case "$arg" in
    --overwrite|--overwrite=*) has_overwrite=1 ;;
    -S*|-U*) has_sync=1 ;;
  esac
done
if [ "$has_sync" -eq 1 ] && [ "$has_overwrite" -eq 0 ]; then
  exec /usr/lib64/pacman.bin --overwrite '*' --assume-installed filesystem "$@"
else
  exec /usr/lib64/pacman.bin "$@"
fi
EOF
  chmod 755 "${APPS}/usr/bin/pacman"
fi

if [[ -d /usr/share/icons/Adwaita ]]; then
  mkdir -p "${APPS}/usr/share/icons/Adwaita"
  for sub in index.theme symbolic scalable 16x16 24x24; do
    if [[ -e "/usr/share/icons/Adwaita/${sub}" ]]; then
      cp -a "/usr/share/icons/Adwaita/${sub}" "${APPS}/usr/share/icons/Adwaita/"
    fi
  done
fi

for fdir in liberation-sans-fonts liberation-mono-fonts liberation-serif-fonts adwaita-sans-fonts; do
  if [[ -d "/usr/share/fonts/${fdir}" ]]; then
    mkdir -p "${APPS}/usr/share/fonts"
    cp -a "/usr/share/fonts/${fdir}" "${APPS}/usr/share/fonts/"
  fi
done

if [[ -d /etc/ssl ]]; then
  mkdir -p "${APPS}/etc/ssl"
  cp -aL /etc/ssl/. "${APPS}/etc/ssl/" 2>/dev/null || true
fi

# 8. Minimal networking / DNS / shell / machine-id / mtab configs (QEMU SLIRP DNS = 10.0.2.3)
printf 'hosts: files dns\n' > "${APPS}/etc/nsswitch.conf"
printf '127.0.0.1 localhost\n::1 localhost\n' > "${APPS}/etc/hosts"
printf 'nameserver 10.0.2.3\n' > "${APPS}/etc/resolv.conf"
printf '/bin/sh\n/usr/bin/bash\n' > "${APPS}/etc/shells"
printf 'a1b2c3d4e5f647890abcdef123456789\n' > "${APPS}/etc/machine-id"
ln -sf /proc/self/mounts "${APPS}/etc/mtab"
printf "export PS1='xiara@XiaraOS:\\w\\$ '\nexport PATH='/usr/local/bin:/usr/bin:/bin'\nexport XDG_CONFIG_HOME='/tmp/home/.config'\nexport GTK_CSD=0\nexport QT_WAYLAND_DISABLE_WINDOWDECORATION=1\nexport SDL_VIDEO_WAYLAND_ALLOW_LIBDECOR=0\nexport ELECTRON_OZONE_PLATFORM_HINT=wayland\n[ -f /usr/lib64/libxiara_nocsd.so ] && export LD_PRELOAD=/usr/lib64/libxiara_nocsd.so\n" > "${APPS}/etc/profile"

# 9. Build ext4 disk image
chmod -R u+w "${APPS}" 2>/dev/null || true
STAGED_MB=$(du -sm "${APPS}" | cut -f1)
IMG_MB=$(( STAGED_MB + 128 ))
echo "[build-apps-img] Staged ${STAGED_MB} MB -> creating ${IMG_MB} MB ext4 image ${IMG}..."
rm -f "${IMG}"
truncate -s "${IMG_MB}M" "${IMG}"
mkfs.ext4 -d "${APPS}" -L XIARA_APPS -F -q "${IMG}"
echo "[build-apps-img] Done: ${IMG} ($(du -h "${IMG}" | cut -f1))"
