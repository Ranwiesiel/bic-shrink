import QtQuick
import Quickshell
import qs.Common
import qs.Services
import "parser.js" as Parser

QtObject {
    id: root

    property var pluginService: null
    property string pluginId: "bicShrink"
    property bool busy: false
    property var lastResult: null
    property var homeDir: ""
    property bool homeLoaded: false

    property string bicBinary: "bic"
    property string outDir: ""
    property string lastCustomTarget: "1 MB"
    property string policy: "auto"
    property bool allowLowerQuality: false

    property var pendingWarning: null
    property var confirmedWarnings: []

    signal itemsChanged

    Component.onCompleted: {
        loadSettings();
        loadHome();
    }

    property Connections settingsConnections: Connections {
        target: root.pluginService
        ignoreUnknownSignals: true

        function onPluginDataChanged(changedPluginId) {
            if (changedPluginId && changedPluginId !== root.pluginId)
                return;
            root.loadSettings();
            root.requestUpdate();
        }
    }

    function loadSettings() {
        if (!root.pluginService)
            return;

        var binary = root.pluginService.loadPluginData(root.pluginId, "bicBinary", "bic");
        root.bicBinary = binary === null || binary === undefined || String(binary) === ""
                ? "bic" : String(binary);

        var directory = root.pluginService.loadPluginData(root.pluginId, "outDir", "");
        root.outDir = directory === null || directory === undefined ? "" : String(directory);

        var custom = root.pluginService.loadPluginData(root.pluginId, "lastCustomTarget", "1 MB");
        root.lastCustomTarget = custom === null || custom === undefined || String(custom) === ""
                ? "1 MB" : String(custom);

        var selectedPolicy = root.pluginService.loadPluginData(root.pluginId, "policy", "auto");
        selectedPolicy = String(selectedPolicy);
        root.policy = selectedPolicy === "document" || selectedPolicy === "photo" ? selectedPolicy : "auto";

        root.allowLowerQuality = root.pluginService.loadPluginData(root.pluginId, "allowLowerQuality", false) === true;
    }

    function loadHome() {
        Proc.runCommand("bicShrink.home", ["printenv", "HOME"], function (stdout, exitCode) {
            root.homeDir = exitCode === 0 ? String(stdout === null || stdout === undefined ? "" : stdout).trim() : "";
            root.homeLoaded = true;
            root.itemsChanged();
            root.requestUpdate();
        }, 0, 5000);
    }

    function requestUpdate() {
        if (root.pluginService && typeof root.pluginService.requestLauncherUpdate === "function")
            root.pluginService.requestLauncherUpdate(root.pluginId);
    }

    function binary() {
        return root.bicBinary === "" ? "bic" : root.bicBinary;
    }

    function makeItem(name, icon, comment, action) {
        return {
            name: name,
            icon: icon,
            comment: comment,
            action: action,
            categories: ["Built-in Compress"]
        };
    }

    function displayName(path) {
        var text = String(path === null || path === undefined ? "" : path);
        var slash = text.lastIndexOf("/");
        return slash < 0 ? text : text.slice(slash + 1);
    }

    function parentDirectory(path) {
        var text = String(path === null || path === undefined ? "" : path);
        var slash = text.lastIndexOf("/");
        if (slash < 0)
            return ".";
        if (slash === 0)
            return "/";
        return text.slice(0, slash);
    }

    function queryNeedsHome(query) {
        var text = String(query === null || query === undefined ? "" : query).trim();
        if (text === "")
            return false;
        var space = text.search(/\s/);
        var first = space < 0 ? text : text.slice(0, space);
        var rest = space < 0 ? "" : text.slice(space + 1).trim();
        var path = Parser.parseTargetToken(first) !== null ? rest : text;
        return path.charAt(0) === "~";
    }

    function getItems(query) {
        if (!root.homeLoaded)
            return [makeItem("Reading home directory…", "material:hourglass_empty", "Waiting for HOME before expanding ~ paths.", "hint:")];

        var text = String(query === null || query === undefined ? "" : query);
        if (root.homeDir === "" && queryNeedsHome(text)) {
            return [makeItem("Home directory unavailable", "material:error", "HOME is not set. Use an absolute path.", "error:Cannot expand ~ because HOME is not set. Use an absolute path.")];
        }

        var items = [];

        // DMS closes the launcher after executeItem, so the post-probe warning
        // is delivered as a dedicated query the user reopens explicitly.
        if (text.toLowerCase() === "continue") {
            if (root.pendingWarning)
                items.push(root.pendingWarning.item);
            else
                items.push(makeItem("Nothing to continue", "material:info", "Run a compression first.", "hint:"));
            return items;
        }

        var result = Parser.parseQuery(text, root.homeDir, root.lastCustomTarget);

        if (result.kind === "hint") {
            items.push(makeItem("Built-in Compress", "material:compress", result.message, "hint:"));
        } else if (result.kind === "error") {
            items.push(makeItem("Built-in Compress", "material:error", result.message, "error:" + result.message));
        } else if (result.kind === "direct") {
            // DMS scores plugin results against the query text, so keep the
            // typed target token in the item name or the launcher filters it out.
            items.push(makeItem("Compress " + text, "material:compress", result.path, result.action));
        } else if (result.kind === "presets") {
            for (var i = 0; i < result.items.length; i++) {
                items.push(makeItem(result.items[i].label, "material:compress", result.path, result.items[i].action));
            }
        }

        if (root.pendingWarning && (result.kind === "hint" || root.pendingWarning.path === result.path))
            items.unshift(root.pendingWarning.item);

        if (root.lastResult && root.lastResult.output)
            items.push(makeItem("Open folder", "material:folder_open", root.lastResult.output, "folder:" + root.lastResult.output));

        return items;
    }

    function executeItem(item) {
        if (!item || item.action === null || item.action === undefined)
            return;

        var action = String(item.action);
        var separator = action.indexOf(":");
        var prefix = separator < 0 ? action : action.slice(0, separator);

        if (prefix === "folder") {
            var output = separator < 0 ? "" : action.slice(separator + 1);
            if (output !== "")
                Quickshell.execDetached(["xdg-open", parentDirectory(output)]);
            return;
        }

        if (prefix === "error") {
            ToastService.showInfo(item.name || "Built-in Compress", separator < 0 ? "Unknown error." : action.slice(separator + 1));
            return;
        }

        if (prefix === "hint") {
            ToastService.showInfo(item.name || "Built-in Compress", item.comment || "");
            return;
        }

        if (prefix !== "shrink" && prefix !== "continue") {
            console.warn("bicShrink: unknown action", action);
            return;
        }

        var parsed = Parser.parseAction(action);
        if (!parsed) {
            ToastService.showError("Built-in Compress", "Malformed launcher action.");
            return;
        }

        if (prefix === "continue") {
            if (root.busy) {
                ToastService.showInfo("Busy", "A compression is already running.");
                return;
            }
            root.takeConfirmedWarnings(parsed.path);
            root.busy = true;
            root.runCompress(parsed.targetBytes, parsed.path);
            return;
        }

        root.startPreflight(parsed.targetBytes, parsed.path);
    }

    function takeConfirmedWarnings(path) {
        if (root.pendingWarning && root.pendingWarning.path === path)
            root.confirmedWarnings = root.pendingWarning.warnings.slice();
        else
            root.confirmedWarnings = [];
        root.pendingWarning = null;
    }

    function startPreflight(targetBytes, path) {
        if (root.busy) {
            ToastService.showInfo("Busy", "A compression is already running.");
            return;
        }

        root.busy = true;
        root.pendingWarning = null;
        root.confirmedWarnings = [];

        Proc.runCommand(null, [binary(), "probe", "--json", "--", path], function (stdout, exitCode) {
            if (exitCode !== 0) {
                root.busy = false;
                if (exitCode === 124)
                    ToastService.showError("Probe interrupted", "bic probe timed out after 15 seconds.");
                else
                    ToastService.showError("Probe failed", "bic could not probe this path (exit code " + String(exitCode) + ").");
                return;
            }

            var probe = null;
            try {
                probe = JSON.parse(String(stdout === null || stdout === undefined ? "" : stdout));
            } catch (e) {
                probe = null;
            }

            if (!probe) {
                root.busy = false;
                ToastService.showError("Probe failed", "bic probe did not return a readable report.");
                return;
            }

            if (probe.encrypted === true) {
                root.busy = false;
                ToastService.showError("Compression refused", Parser.warningText("encrypted"));
                return;
            }

            var warnings = Parser.probeWarnings(probe);
            if (warnings.length > 0) {
                var parts = [];
                for (var i = 0; i < warnings.length; i++)
                    parts.push(Parser.warningText(warnings[i]));
                parts.push("Choose Continue to compress anyway.");

                var comment = parts.join(" ");
                root.pendingWarning = {
                    path: path,
                    targetBytes: targetBytes,
                    warnings: warnings,
                    item: makeItem("Continue with warnings", "material:warning", comment, Parser.makeAction("continue", targetBytes, path))
                };
                root.busy = false;
                root.itemsChanged();
                root.requestUpdate();
                ToastService.showInfo("Warnings found", comment + " Choose Continue in the reopened launcher to proceed.");
                Quickshell.execDetached(["dms", "ipc", "call", "launcher", "openQuery", "!shrink continue"]);
                return;
            }

            root.runCompress(targetBytes, path);
        }, 0, 15000, root);
    }

    function runCompress(targetBytes, path) {
        var argv = [binary(), "compress", "--target", String(targetBytes), "--json"];

        if (root.policy !== "auto")
            argv.push("--policy", root.policy);
        if (root.allowLowerQuality)
            argv.push("--allow-lower-quality");
        if (root.outDir !== "")
            argv.push("--out-dir", root.outDir);
        argv.push("--");
        argv.push(path);

        ToastService.showInfo("Compressing", displayName(path));

        Proc.runCommand(null, argv, function (stdout, exitCode) {
            root.busy = false;

            if (exitCode === 124) {
                root.confirmedWarnings = [];
                var timeoutLine = Parser.formatReport({}, 124);
                ToastService.showError(timeoutLine.title, timeoutLine.message);
                return;
            }

            var report = null;
            try {
                report = JSON.parse(String(stdout === null || stdout === undefined ? "" : stdout));
            } catch (e) {
                report = null;
            }

            if (!report || !report.files || report.files.length === 0) {
                root.confirmedWarnings = [];
                if (exitCode === 2 || exitCode === 3 || exitCode === 4) {
                    var codeLine = Parser.formatReport({}, exitCode);
                    ToastService.showError(codeLine.title, codeLine.message);
                } else {
                    ToastService.showError("Compression interrupted", "The compression process did not finish (exit code " + String(exitCode) + ").");
                }
                return;
            }

            var file = report.files[0];
            var line = Parser.formatReport(report, exitCode);
            var warnings = root.unconfirmedWarnings(Parser.reportWarnings(report));
            var message = line.message;

            if (file.output !== null && file.output !== undefined && String(file.output) !== "")
                message += " → " + String(file.output);
            if (warnings.length > 0)
                message += " " + root.warningSummary(warnings);

            root.lastResult = {
                output: file.output === null || file.output === undefined ? "" : String(file.output),
                input: file.input === null || file.input === undefined ? "" : String(file.input),
                reached: file.reached === true,
                outBytes: typeof file.out_bytes === "number" ? file.out_bytes : 0
            };
            root.confirmedWarnings = [];
            root.itemsChanged();
            root.requestUpdate();

            if (exitCode === 2 || exitCode === 3 || exitCode === 4)
                ToastService.showError(line.title, message);
            else
                ToastService.showInfo(line.title, message);
        }, 0, 120000, root);
    }

    function unconfirmedWarnings(warnings) {
        var remaining = [];
        for (var i = 0; i < warnings.length; i++) {
            if (root.confirmedWarnings.indexOf(warnings[i]) === -1)
                remaining.push(warnings[i]);
        }
        return remaining;
    }

    function warningSummary(warnings) {
        var parts = [];
        for (var i = 0; i < warnings.length; i++)
            parts.push(Parser.warningText(warnings[i]));
        return parts.join(" ");
    }
}
