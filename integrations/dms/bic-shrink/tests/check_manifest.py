import json
from pathlib import Path

root = Path(__file__).resolve().parent.parent
m = json.loads((root / "plugin.json").read_text())
assert m["id"] == "bicShrink", m
assert m["type"] == "composite", m
assert m["trigger"] == "!shrink", m
assert m["requires_dms"] == ">=2.1.0", m
assert "network" not in m["permissions"], m
assert set(m["permissions"]) == {"process", "settings_read", "settings_write"}, m
assert m["components"]["launcher"] == "./Launcher.qml", m
assert m["components"]["widget"] == "./BarWidget.qml", m
assert m["components"]["daemon"] == "./Daemon.qml", m

for field in ("settings", "startupCheck"):
    assert (root / m[field]).is_file(), (field, m[field])
for comp_name, comp_path in m["components"].items():
    assert (root / comp_path).is_file(), (comp_name, comp_path)

wrapper = root / "open-with.py"
assert wrapper.is_file(), wrapper
for name in ("bic-compress-500k.desktop", "bic-compress-1m.desktop", "bic-compress-2m.desktop"):
    text = (root / "desktop" / name).read_text()
    assert 'Exec="@PLUGIN_DIR@/open-with.py"' in text and "%F" in text, name
    assert "MimeType=" in text and "application/pdf" in text, name
    assert "Terminal=false" in text, name
svc = root / "dolphin" / "bic-compress.desktop"
text = svc.read_text()
assert "ServiceTypes=KonqPopupMenu/Plugin" in text, svc
assert "X-KDE-Submenu=Compress with Built-in" in text, svc
assert "Actions=to500k;to1m;to2m;" in text, svc
for action in ("to500k", "to1m", "to2m"):
    assert f"[Desktop Action {action}]" in text, action
assert 'Exec="@PLUGIN_DIR@/open-with.py"' in text and "%F" in text, svc

extension = root / "nautilus" / "bic_compress.py"
code = extension.read_text()
assert "@WRAPPER@" in code, extension
assert "MenuProvider" in code and "get_file_items" in code, extension

installer = (root / "install.sh").read_text()
assert "bic-compress-500k.desktop" in installer, installer
assert "kbuildsycoca6" in installer, installer
assert "nautilus-python/extensions" in installer, installer
print("manifest ok")
