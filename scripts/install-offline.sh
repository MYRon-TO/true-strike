#!/usr/bin/env bash
set -Eeuo pipefail

APP_NAME="true-strike"
VERSION="0.3.1"
INSTALL_DIR="$HOME"
ARCHIVE="$INSTALL_DIR/${APP_NAME}-${VERSION}-x86_64-linux.nar"
CHECKSUM="$ARCHIVE.sha256"
STORE_PATH_FILE="$INSTALL_DIR/${APP_NAME}.store-path"
APPLICATIONS_DIR="$HOME/.local/share/applications"
DESKTOP_FILE="$APPLICATIONS_DIR/${APP_NAME}.desktop"

trap 'printf "\n安装失败（第 %s 行）。请保留终端内容并联系维护人员。\n" "$LINENO" >&2' ERR

printf '=== True Strike %s 离线安装 ===\n' "$VERSION"

if [[ $EUID -eq 0 ]]; then
    echo "请以普通桌面用户运行本脚本，不要使用 sudo 运行整个脚本。" >&2
    exit 1
fi

for command_name in sudo nix-store nix-env sha256sum; do
    if ! command -v "$command_name" >/dev/null 2>&1; then
        echo "缺少必要命令：$command_name" >&2
        exit 1
    fi
done

for required_file in "$ARCHIVE" "$CHECKSUM" "$STORE_PATH_FILE"; do
    if [[ ! -f $required_file ]]; then
        echo "缺少文件：$required_file" >&2
        exit 1
    fi
done

echo "[1/5] 检查安装包完整性……"
(
    cd "$INSTALL_DIR"
    sha256sum --check "$(basename "$CHECKSUM")"
)

STORE_PATH="$(head -n 1 "$STORE_PATH_FILE" | tr -d '\r')"
if [[ ! $STORE_PATH =~ ^/nix/store/[a-z0-9]+-true-strike-${VERSION}$ ]]; then
    echo "Store 路径文件内容无效：$STORE_PATH" >&2
    exit 1
fi

echo "[2/5] 导入应用及运行依赖……"
echo "接下来可能要求输入当前用户的管理员密码。输入时屏幕不会显示字符。"
sudo nix-store --import < "$ARCHIVE"

if [[ ! -x $STORE_PATH/bin/true-strike ]]; then
    echo "导入后未找到可执行程序：$STORE_PATH/bin/true-strike" >&2
    exit 1
fi

echo "[3/5] 安装到当前用户并建立垃圾回收保护……"
nix-env --install "$STORE_PATH"

EXECUTABLE="$HOME/.nix-profile/bin/true-strike"
if [[ ! -x $EXECUTABLE ]]; then
    echo "用户环境中未找到可执行程序：$EXECUTABLE" >&2
    exit 1
fi

echo "[4/5] 创建应用菜单入口……"
mkdir -p "$APPLICATIONS_DIR"
cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=True Strike
Comment=视觉检查应用
Exec=$EXECUTABLE
Icon=applications-engineering
Terminal=false
Categories=Graphics;Utility;
StartupNotify=true
EOF
chmod +x "$DESKTOP_FILE"

if command -v xdg-user-dir >/dev/null 2>&1; then
    DESKTOP_DIR="$(xdg-user-dir DESKTOP)"
else
    DESKTOP_DIR="$HOME/Desktop"
fi
if [[ -z $DESKTOP_DIR || $DESKTOP_DIR == "$HOME" ]]; then
    DESKTOP_DIR="$HOME/Desktop"
fi

echo "[5/5] 创建桌面快捷方式……"
mkdir -p "$DESKTOP_DIR"
DESKTOP_SHORTCUT="$DESKTOP_DIR/${APP_NAME}.desktop"
cp "$DESKTOP_FILE" "$DESKTOP_SHORTCUT"
chmod +x "$DESKTOP_SHORTCUT"

# GNOME 可能要求桌面启动器带有可信标记；不支持该属性时不影响安装。
if command -v gio >/dev/null 2>&1; then
    gio set "$DESKTOP_SHORTCUT" metadata::trusted true >/dev/null 2>&1 || true
fi

printf '\n安装成功。\n'
printf '桌面快捷方式：%s\n' "$DESKTOP_SHORTCUT"
printf '也可以在应用菜单中搜索“True Strike”。\n'
printf '如需在终端启动，请执行：%s\n' "$EXECUTABLE"
