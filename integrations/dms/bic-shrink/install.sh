#!/usr/bin/env bash
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
config_root=${XDG_CONFIG_HOME:-$HOME/.config}
data_root=${XDG_DATA_HOME:-$HOME/.local/share}
target=$config_root/dms/plugins/bicShrink
apps_target=$data_root/applications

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
# Escape sed replacement metacharacters and the double quote that delimits the
# Exec value, so home directories containing spaces, # or " still work.
escaped_target=$(printf '%s\n' "$target" | sed 's/[&/#"\\]/\\&/g')
for df in $desktop_files; do
    sed "s#@PLUGIN_DIR@#$escaped_target#g" "$script_dir/desktop/$df" > "$apps_target/$df"
done

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps_target"
fi

service_menu_target=$data_root/kio/servicemenus
mkdir -p "$service_menu_target"
sed "s#@PLUGIN_DIR@#$escaped_target#g" \
    "$script_dir/dolphin/bic-compress.desktop" > \
    "$service_menu_target/bic-compress.desktop"
if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca6 >/dev/null 2>&1 || true
fi

nautilus_target=$data_root/nautilus-python/extensions
mkdir -p "$nautilus_target"
sed "s#@WRAPPER@#$escaped_target/open-with.py#g" \
    "$script_dir/nautilus/bic_compress.py" > \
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
