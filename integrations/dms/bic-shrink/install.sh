#!/usr/bin/env bash
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
config_root=${XDG_CONFIG_HOME:-$HOME/.config}
data_root=${XDG_DATA_HOME:-$HOME/.local/share}
target=$config_root/dms/plugins/bicShrink
apps_target=$data_root/applications

if ! command -v python3 >/dev/null 2>&1; then
    printf 'error: python3 is required by the installer and the plugin\n' >&2
    exit 1
fi

files="plugin.json Launcher.qml Settings.qml StartupCheck.qml parser.js engine.js BarWidget.qml Daemon.qml"

for file in $files; do
    if [ ! -f "$script_dir/$file" ]; then
        printf 'error: missing %s\n' "$script_dir/$file" >&2
        exit 1
    fi
done

if [ ! -f "$script_dir/open-with.py" ]; then
    printf 'error: missing %s\n' "$script_dir/open-with.py" >&2
    exit 1
fi

desktop_files="bic-compress-500k.desktop bic-compress-1m.desktop bic-compress-2m.desktop"
for df in $desktop_files; do
    if [ ! -f "$script_dir/desktop/$df" ]; then
        printf 'error: missing %s\n' "$script_dir/desktop/$df" >&2
        exit 1
    fi
done

if [ ! -f "$script_dir/dolphin/bic-compress.desktop" ]; then
    printf 'error: missing %s\n' "$script_dir/dolphin/bic-compress.desktop" >&2
    exit 1
fi

if [ ! -f "$script_dir/nautilus/bic_compress.py" ]; then
    printf 'error: missing %s\n' "$script_dir/nautilus/bic_compress.py" >&2
    exit 1
fi

mkdir -p "$target"
for file in $files; do
    cp "$script_dir/$file" "$target/$file"
done

cp "$script_dir/open-with.py" "$target/open-with.py"
chmod +x "$target/open-with.py"

mkdir -p "$apps_target"
# Substitute with Python, which replaces literally. sed cannot do this safely:
# its replacement layer consumes the backslashes required by the double-quoted
# Desktop Exec values and Python string literals.
plugin_dir=$(python3 - "$target" <<'PY'
import sys
print(sys.argv[1].replace("\\", "\\\\").replace('"', '\\"'))
PY
)
substitute_placeholder() {
    python3 - "$1" "$2" "$3" "$4" <<'PY'
import sys
placeholder, value, src, dst = sys.argv[1:5]
with open(src, encoding="utf-8") as f:
    text = f.read()
with open(dst, "w", encoding="utf-8") as f:
    f.write(text.replace(placeholder, value))
PY
}
for df in $desktop_files; do
    substitute_placeholder '@PLUGIN_DIR@' "$plugin_dir" \
        "$script_dir/desktop/$df" "$apps_target/$df"
done

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps_target"
fi

service_menu_target=$data_root/kio/servicemenus
mkdir -p "$service_menu_target"
substitute_placeholder '@PLUGIN_DIR@' "$plugin_dir" \
    "$script_dir/dolphin/bic-compress.desktop" \
    "$service_menu_target/bic-compress.desktop"
if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca6 >/dev/null 2>&1 || true
fi

nautilus_target=$data_root/nautilus-python/extensions
mkdir -p "$nautilus_target"
substitute_placeholder '@WRAPPER@' "$plugin_dir/open-with.py" \
    "$script_dir/nautilus/bic_compress.py" \
    "$nautilus_target/bic_compress.py"
printf 'Restart Nautilus to load the extension: nautilus -q\n'

printf 'Installed bicShrink to %s\n' "$target"
printf 'Installed desktop entries to %s\n' "$apps_target"
printf 'Installed Dolphin service menu to %s\n' "$service_menu_target/bic-compress.desktop"
printf 'Rescan plugins: dms ipc call plugin-scan rescan\n'
printf 'Enable plugin: dms ipc call plugins enable bicShrink\n'
printf 'Reload after edits: dms ipc call plugins reload bicShrink\n'

if ! command -v bic >/dev/null 2>&1; then
    printf '\nwarning: bic is not on PATH; the plugin startup check will block activation.\n' >&2
    cli_source=$(CDPATH= cd -- "$script_dir/../../../crates/bic-cli" 2>/dev/null && pwd \
        || printf '%s' "$script_dir/../../../crates/bic-cli")
    printf 'Install it with: cargo install --path %s\n' "$cli_source" >&2
fi
