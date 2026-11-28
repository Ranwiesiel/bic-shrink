pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services
import qs.Widgets
import qs.DCommon.Widgets
import qs.Modules.Plugins
import qs.Modals.FileBrowser
import "engine.js" as Engine
import "parser.js" as Parser

PluginComponent {
    id: root

    pluginId: "bicShrink"
    pluginService: PluginService

    property int selectedTarget: 512000
    property string lastSummary: ""

    readonly property string configuredDefaultTarget: {
        var t = pluginData.defaultTarget ?? "500k";
        return String(t);
    }

    readonly property int defaultTargetBytes: {
        var parsed = Parser.parseTargetToken(root.configuredDefaultTarget);
        return parsed !== null ? parsed : 512000;
    }

    Component.onCompleted: {
        root.selectedTarget = root.defaultTargetBytes;
    }

    onConfiguredDefaultTargetChanged: {
        root.selectedTarget = root.defaultTargetBytes;
    }

    PluginGlobalVar {
        id: pendingWarningVar
        varName: "pendingWarning"
        defaultValue: null
    }

    PluginGlobalVar {
        id: compressBusyVar
        varName: "compressBusy"
        defaultValue: false
    }

    readonly property var engine: Engine.createEngine({
        pluginId: root.pluginId,
        parser: Parser,
        run: function (argv, timeoutMs, callback) {
            Proc.runCommand(null, argv, callback, 0, timeoutMs, root);
        },
        notify: function (title, message, isError) {
            if (isError) {
                ToastService.showError(title, message);
            } else {
                ToastService.showInfo(title, message);
            }
        },
        getSetting: function (key, defaultValue) {
            if (!root.pluginService)
                return defaultValue;
            var val = root.pluginService.loadPluginData(root.pluginId, key, defaultValue);
            return val !== null && val !== undefined ? val : defaultValue;
        },
        getPending: function () {
            return pendingWarningVar.value ?? null;
        },
        setPending: function (val) {
            pendingWarningVar.set(val);
        },
        getBusy: function () {
            return compressBusyVar.value === true;
        },
        setBusy: function (val) {
            compressBusyVar.set(val === true);
        },
        onResult: function (report, exitCode) {
            var line = Parser.formatReport(report, exitCode);
            var summary = line.title + ": " + line.message;
            if (report && report.files && report.files.length > 0) {
                var file = report.files[0];
                if (file.output)
                    summary += " → " + String(file.output);
                var warnings = Parser.reportWarnings(report);
                if (warnings.length > 0) {
                    var parts = [];
                    for (var i = 0; i < warnings.length; i++)
                        parts.push(Parser.warningText(warnings[i]));
                    summary += " " + parts.join(" ");
                }
            }
            root.lastSummary = summary;
            if (exitCode === 0) {
                ToastService.showInfo(line.title, summary);
            } else {
                ToastService.showError(line.title, summary);
            }
        },
        openConfirmation: function () {
            // The popout closes after a drop, so surface the confirmation in the
            // launcher query where it is always clickable.
            Quickshell.execDetached(["dms", "ipc", "call", "launcher", "openQuery", "!shrink continue"]);
        }
    })

    function handleDrop(drop) {
        if (!drop.hasUrls || !drop.urls || drop.urls.length === 0)
            return;
        var paths = [];
        for (var i = 0; i < drop.urls.length; i++) {
            var uri = String(drop.urls[i]);
            var clean = decodeURIComponent(uri.replace(/^file:\/\//, ""));
            paths.push(clean);
        }
        if (!root.engine.start(paths, root.defaultTargetBytes)) {
            ToastService.showInfo("Busy", "A compression is already running or awaiting confirmation.");
            return;
        }
        drop.acceptProposedAction();
    }

    // This DMS build has no root-level `pillDropAction`; supply a custom pill
    // with its own DropArea instead of relying on the default pill.
    horizontalBarPill: Component {
        Item {
            implicitWidth: 96
            implicitHeight: 32

            DropArea {
                anchors.fill: parent
                onDropped: drop => root.handleDrop(drop)

                Row {
                    anchors.centerIn: parent
                    spacing: Theme.spacingXS
                    DIcon {
                        name: "compress"
                        size: 18
                        color: Theme.primary
                        anchors.verticalCenter: parent.verticalCenter
                    }
                    StyledText {
                        text: "Shrink"
                        font.pixelSize: Theme.fontSizeMedium
                        color: Theme.surfaceText
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }
            }
        }
    }

    verticalBarPill: horizontalBarPill

    popoutWidth: 380
    popoutHeight: 320

    popoutContent: Component {
        PopoutComponent {
            id: popoutCol
            headerText: "Built-in Compress"
            detailsText: "Drop files or pick to compress with bic"

            ColumnLayout {
                width: parent.width
                spacing: Theme.spacingM

                DButton {
                    Layout.fillWidth: true
                    text: "Pick file…"
                    iconName: "file_open"
                    onClicked: filePickerModal.open()
                }

                FileBrowserSurfaceModal {
                    id: filePickerModal
                    browserTitle: "Select File to Compress"
                    mode: "open"
                    filters: ["*.pdf", "*.jpg", "*.jpeg", "*.png", "*.webp"]
                    bucket: "bicShrink"
                    onAccepted: function (paths) {
                        if (paths && paths.length > 0) {
                            root.engine.start(paths, root.selectedTarget);
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Theme.spacingS

                    DButton {
                        Layout.fillWidth: true
                        text: "500 KB"
                        variant: root.selectedTarget === 512000 ? "filled" : "outlined"
                        onClicked: root.selectedTarget = 512000
                    }

                    DButton {
                        Layout.fillWidth: true
                        text: "1 MB"
                        variant: root.selectedTarget === 1048576 ? "filled" : "outlined"
                        onClicked: root.selectedTarget = 1048576
                    }

                    DButton {
                        Layout.fillWidth: true
                        text: "2 MB"
                        variant: root.selectedTarget === 2097152 ? "filled" : "outlined"
                        onClicked: root.selectedTarget = 2097152
                    }

                    DButton {
                        Layout.fillWidth: true
                        text: "Default"
                        variant: root.selectedTarget === root.defaultTargetBytes ? "filled" : "outlined"
                        onClicked: root.selectedTarget = root.defaultTargetBytes
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    visible: pendingWarningVar.value !== null && pendingWarningVar.value !== undefined

                    DButton {
                        Layout.fillWidth: true
                        text: "Continue with warnings"
                        iconName: "warning"
                        danger: true
                        onClicked: root.engine.confirm()
                    }
                }

                StyledText {
                    Layout.fillWidth: true
                    visible: root.lastSummary !== ""
                    text: root.lastSummary
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.surfaceVariantText
                }
            }
        }
    }
}
