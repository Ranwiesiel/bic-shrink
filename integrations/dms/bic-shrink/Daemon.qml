import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Services
import qs.Modules.Plugins
import "engine.js" as Engine
import "parser.js" as Parser

PluginComponent {
    id: root

    pluginId: "bicShrink"
    pluginService: PluginService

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
            return PluginService.getGlobalVar(root.pluginId, "pendingWarning", null);
        },
        setPending: function (val) {
            PluginService.setGlobalVar(root.pluginId, "pendingWarning", val);
        },
        getBusy: function () {
            return PluginService.getGlobalVar(root.pluginId, "compressBusy", false) === true;
        },
        setBusy: function (val) {
            PluginService.setGlobalVar(root.pluginId, "compressBusy", val === true);
        },
        onResult: function (report, exitCode) {
            var line = Parser.formatReport(report, exitCode);
            var message = line.message;
            if (report && report.files && report.files.length > 0) {
                var file = report.files[0];
                if (file.output)
                    message += " → " + String(file.output);
                var warnings = Parser.reportWarnings(report);
                if (warnings.length > 0) {
                    var parts = [];
                    for (var i = 0; i < warnings.length; i++)
                        parts.push(Parser.warningText(warnings[i]));
                    message += " " + parts.join(" ");
                }
            }
            if (exitCode === 0) {
                root.notifyUser(line.title, message, false);
            } else {
                root.notifyUser(line.title, message, true);
            }
        },
        openConfirmation: function () {
            Quickshell.execDetached(["dms", "ipc", "call", "launcher", "openQuery", "!shrink continue"]);
        }
    })

    function notifyUser(title, message, isError) {
        if (isError) {
            ToastService.showError(title, message);
        } else {
            ToastService.showInfo(title, message);
        }
    }

    IpcHandler {
        target: "bicShrinkDaemon"

        function compressFiles(pathsJson: string, targetBytes: int): string {
            var paths = [];
            try {
                paths = JSON.parse(pathsJson);
            } catch (e) {
                return "error: invalid JSON paths";
            }
            if (!Array.isArray(paths) || paths.length === 0) {
                return "error: paths must be a non-empty array";
            }
            var started = root.engine.start(paths, targetBytes);
            return started ? "started" : "busy";
        }
    }
}
