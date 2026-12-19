#!/usr/bin/env bash
# Builds the native CPUI binary and packages it as .deb and .rpm.
#
# SKIP_BUILD=1 reuses src-tauri/target/release/softether-tray (or BIN=...).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml | head -n1)"
ARCH="${ARCH:-$(dpkg --print-architecture)}"
case "$ARCH" in
    amd64) RPMARCH="${RPMARCH:-x86_64}" ;;
    arm64) RPMARCH="${RPMARCH:-aarch64}" ;;
    *) RPMARCH="${RPMARCH:-$ARCH}" ;;
esac
PKG="soft-ether-tray"
BIN="${BIN:-$ROOT/src-tauri/target/release/softether-tray}"
DIST="$ROOT/src-tauri/target/release/bundle"
DEBDIR="$DIST/deb"
RPMDIR="$DIST/rpm"
WORK="$DIST/.packaging"

if [[ "${SKIP_BUILD:-0}" != "1" ]]; then
    (cd src-tauri && cargo build --release --locked)
fi
if [[ ! -x "$BIN" ]]; then
    echo "missing executable: $BIN" >&2
    exit 1
fi

rm -rf "$DEBDIR" "$RPMDIR" "$WORK"
mkdir -p "$DEBDIR" "$RPMDIR" "$WORK"

PAYLOAD="$WORK/payload"
mkdir -p \
    "$PAYLOAD/usr/bin" \
    "$PAYLOAD/usr/lib/softether-tray/client" \
    "$PAYLOAD/usr/libexec/softether-tray" \
    "$PAYLOAD/usr/share/applications" \
    "$PAYLOAD/usr/share/pixmaps" \
    "$PAYLOAD/usr/share/doc/softether-tray" \
    "$PAYLOAD/usr/share/icons/hicolor/32x32/apps" \
    "$PAYLOAD/usr/share/icons/hicolor/128x128/apps" \
    "$PAYLOAD/usr/share/icons/hicolor/256x256/apps" \
    "$PAYLOAD/usr/share/icons/hicolor/512x512/apps" \
    "$PAYLOAD/usr/share/icons/hicolor/scalable/apps" \
    "$PAYLOAD/usr/share/polkit-1/actions" \
    "$PAYLOAD/etc/polkit-1/rules.d"

install -m 0755 "$BIN" "$PAYLOAD/usr/bin/$PKG"
install -m 0755 vendor/softether-client/vpnclient "$PAYLOAD/usr/lib/softether-tray/client/vpnclient"
install -m 0755 vendor/softether-client/vpncmd "$PAYLOAD/usr/lib/softether-tray/client/vpncmd"
install -m 0644 vendor/softether-client/hamcore.se2 "$PAYLOAD/usr/lib/softether-tray/client/hamcore.se2"
install -m 0644 vendor/softether-client/lang.config "$PAYLOAD/usr/lib/softether-tray/client/lang.config"
install -m 0755 Tools/softether-tray-net "$PAYLOAD/usr/libexec/softether-tray/softether-tray-net"
install -m 0644 Tools/cn.softether.tray.net.policy "$PAYLOAD/usr/share/polkit-1/actions/cn.softether.tray.net.policy"
install -m 0644 Tools/50-softether-tray.rules "$PAYLOAD/etc/polkit-1/rules.d/50-softether-tray.rules"
install -m 0644 vendor/softether-client/ReadMeFirst_License.txt "$PAYLOAD/usr/share/doc/softether-tray/SoftEther-LICENSE.txt"
install -m 0644 vendor/cpui-desktop/LICENSE "$PAYLOAD/usr/share/doc/softether-tray/CPUI-LICENSE.txt"
install -m 0644 vendor/cpui-desktop/NOTICE "$PAYLOAD/usr/share/doc/softether-tray/CPUI-NOTICE.txt"
install -m 0644 src-tauri/icons/32x32.png "$PAYLOAD/usr/share/icons/hicolor/32x32/apps/$PKG.png"
install -m 0644 src-tauri/icons/128x128.png "$PAYLOAD/usr/share/icons/hicolor/128x128/apps/$PKG.png"
install -m 0644 src-tauri/icons/128x128@2x.png "$PAYLOAD/usr/share/icons/hicolor/256x256/apps/$PKG.png"
install -m 0644 src-tauri/icons/icon.png "$PAYLOAD/usr/share/icons/hicolor/512x512/apps/$PKG.png"
# Desktop environments resolve Icon=soft-ether-tray from the desktop file.
# Keep an alias for the executable/app-id name for older desktop caches.
install -m 0644 src-tauri/icons/icon.png "$PAYLOAD/usr/share/icons/hicolor/512x512/apps/softether-tray.png"
install -m 0644 src-tauri/icons/icon.png "$PAYLOAD/usr/share/pixmaps/soft-ether-tray.png"

COMMENT="SoftEther VPN 客户端托盘 GUI"
sed \
    -e "s|{{comment}}|$COMMENT|g" \
    -e "s|{{exec}}|$PKG|g" \
    -e "s|{{icon}}|$PKG|g" \
    Tools/softether-tray.desktop.hbs > "$PAYLOAD/usr/share/applications/soft-ether-tray.desktop"
chmod 0644 "$PAYLOAD/usr/share/applications/soft-ether-tray.desktop"
find "$PAYLOAD" -type d -exec chmod 0755 {} +

# ---------- .deb ----------
DEBSTAGE="$WORK/deb/$PKG"
mkdir -p "$DEBSTAGE"
cp -a "$PAYLOAD/." "$DEBSTAGE/"
mkdir -p "$DEBSTAGE/DEBIAN"
cp Tools/postinst.sh "$DEBSTAGE/DEBIAN/postinst"
chmod 0755 "$DEBSTAGE/DEBIAN/postinst"

INSTALLED_KB="$(du -sk "$DEBSTAGE/usr" "$DEBSTAGE/etc" | awk '{sum += $1} END {print sum}')"
cat > "$DEBSTAGE/DEBIAN/control" <<EOF
Package: $PKG
Version: $VERSION
Architecture: $ARCH
Installed-Size: $INSTALLED_KB
Maintainer: ja-plus <601286825@qq.com>
Section: net
Priority: optional
Homepage: https://github.com/ja-plus/softether-tray
Depends: policykit-1 | pkexec, libc6 (>= 2.28), libgcc-s1, libx11-6, libxcb1, libxcb-render0, libxcb-shape0, libxcb-xfixes0, libxcb-xkb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libfontconfig1, libfreetype6
Description: SoftEther VPN 客户端托盘 GUI
 SoftEther VPN 的 Linux 托盘客户端：账号管理、连接状态、虚拟网卡与路由配置。
 内置官方 vpnclient 与 vpncmd，无需另行安装 SoftEther 客户端；通过 polkit 授权后
 连接/断开不再弹密码框。使用 CPUI 原生 CPU 渲染界面，不依赖 WebKit 或 GPU。
EOF

( cd "$DEBSTAGE" && find usr etc -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums )
dpkg-deb --build --root-owner-group "$DEBSTAGE" "$DEBDIR/${PKG}_${VERSION}_${ARCH}.deb"

# ---------- .rpm ----------
if command -v rpmbuild >/dev/null 2>&1; then
    TOP="$WORK/rpmbuild"
    mkdir -p "$TOP/BUILD" "$TOP/RPMS" "$TOP/SOURCES" "$TOP/SPECS" "$TOP/SRPMS"
    SPEC="$TOP/SPECS/softether-tray.spec"
    cat > "$SPEC" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none

Name: $PKG
Version: $VERSION
Release: 1
Summary: SoftEther VPN 客户端托盘 GUI
License: MIT
URL: https://github.com/ja-plus/softether-tray
AutoReqProv: no
Requires: polkit

%description
SoftEther VPN 的 Linux 托盘客户端：账号管理、连接状态、虚拟网卡与路由配置。
内置官方 vpnclient 与 vpncmd，无需另行安装 SoftEther 客户端；通过 polkit 授权后
连接/断开不再弹密码框。使用 CPUI 原生 CPU 渲染界面，不依赖 WebKit 或 GPU。

%install
mkdir -p %{buildroot}
cp -a "$PAYLOAD/." %{buildroot}/

%files
%dir /usr/lib/softether-tray
%dir /usr/lib/softether-tray/client
%dir /usr/libexec/softether-tray
%dir /usr/share/doc/softether-tray
%dir /usr/share/icons/hicolor
%dir /usr/share/icons/hicolor/32x32
%dir /usr/share/icons/hicolor/32x32/apps
%dir /usr/share/icons/hicolor/128x128
%dir /usr/share/icons/hicolor/128x128/apps
%dir /usr/share/icons/hicolor/256x256
%dir /usr/share/icons/hicolor/256x256/apps
%dir /usr/share/icons/hicolor/512x512
%dir /usr/share/icons/hicolor/512x512/apps
%dir /usr/share/icons/hicolor/scalable
%dir /usr/share/icons/hicolor/scalable/apps
%dir /usr/share/polkit-1
%dir /usr/share/polkit-1/actions
%dir /etc/polkit-1
%dir /etc/polkit-1/rules.d
/usr/bin/$PKG
/usr/lib/softether-tray/client/vpnclient
/usr/lib/softether-tray/client/vpncmd
/usr/lib/softether-tray/client/hamcore.se2
/usr/lib/softether-tray/client/lang.config
/usr/libexec/softether-tray/softether-tray-net
/usr/share/applications/soft-ether-tray.desktop
/usr/share/pixmaps/soft-ether-tray.png
/usr/share/doc/softether-tray/SoftEther-LICENSE.txt
/usr/share/doc/softether-tray/CPUI-LICENSE.txt
/usr/share/doc/softether-tray/CPUI-NOTICE.txt
/usr/share/icons/hicolor/32x32/apps/$PKG.png
/usr/share/icons/hicolor/128x128/apps/$PKG.png
/usr/share/icons/hicolor/256x256/apps/$PKG.png
/usr/share/icons/hicolor/512x512/apps/$PKG.png
/usr/share/icons/hicolor/512x512/apps/softether-tray.png
/usr/share/polkit-1/actions/cn.softether.tray.net.policy
%config(noreplace) /etc/polkit-1/rules.d/50-softether-tray.rules

%post
chmod 0755 /usr/lib/softether-tray/client 2>/dev/null || true
for f in vpnclient vpncmd; do [ -f /usr/lib/softether-tray/client/\$f ] && chmod 0755 /usr/lib/softether-tray/client/\$f 2>/dev/null || true; done
for f in hamcore.se2 lang.config; do [ -f /usr/lib/softether-tray/client/\$f ] && chmod 0644 /usr/lib/softether-tray/client/\$f 2>/dev/null || true; done
chmod 0644 /usr/share/polkit-1/actions/cn.softether.tray.net.policy 2>/dev/null || true
chmod 0755 /usr/libexec/softether-tray/softether-tray-net 2>/dev/null || true
if command -v systemctl >/dev/null 2>&1; then systemctl try-restart polkit >/dev/null 2>&1 || true; fi
EOF
    rpmbuild -bb \
        --define "_topdir $TOP" \
        --target "$RPMARCH" \
        --buildroot "$TOP/BUILDROOT" \
        "$SPEC" >/dev/null
    RPM_FILE="$(find "$TOP/RPMS" -name '*.rpm' -print -quit)"
    if [[ -z "$RPM_FILE" ]]; then
        echo "rpmbuild produced no package" >&2
        exit 1
    fi
    cp "$RPM_FILE" "$RPMDIR/${PKG}-${VERSION}-1.${RPMARCH}.rpm"
else
    echo "rpmbuild not found; skipping .rpm package" >&2
fi

rm -rf "$WORK"

echo "artifacts:"
ls -lh "$DEBDIR" "$RPMDIR"
