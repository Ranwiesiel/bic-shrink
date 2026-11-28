import QtQuick
import qs.Common
import qs.Modules.Plugins

PluginSettings {
    id: root
    pluginId: "bicShrink"

    StringSetting {
        settingKey: "bicBinary"
        label: "bic binary"
        description: "Command name or absolute path to the bic executable"
        placeholder: "bic"
        defaultValue: "bic"
    }

    StringSetting {
        settingKey: "outDir"
        label: "Output directory"
        description: "Leave empty to write beside each input file"
        placeholder: "/home/me/Downloads"
        defaultValue: ""
    }

    StringSetting {
        settingKey: "lastCustomTarget"
        label: "Custom target"
        description: "Target used by the Custom preset, for example 1 MB, 500k or 1500000"
        placeholder: "1 MB"
        defaultValue: "1 MB"
    }

    SelectionSetting {
        settingKey: "defaultTarget"
        label: "Default target"
        description: "Default target size for widget drops and file picker"
        options: [
            { label: "500 KB", value: "500k" },
            { label: "1 MB", value: "1m" },
            { label: "2 MB", value: "2m" }
        ]
        defaultValue: "500k"
    }

    SelectionSetting {
        settingKey: "policy"
        label: "Compression policy"
        description: "Auto lets bic choose; document favours text, photo favours images"
        options: [
            { label: "Auto", value: "auto" },
            { label: "Document", value: "document" },
            { label: "Photo", value: "photo" }
        ]
        defaultValue: "auto"
    }

    ToggleSetting {
        settingKey: "allowLowerQuality"
        label: "Allow lower quality"
        description: "Permit a lower quality tier when the target cannot otherwise be reached"
        defaultValue: false
    }
}
