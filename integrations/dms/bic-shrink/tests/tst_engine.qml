import QtTest
import "../engine.js" as Engine
import "../parser.js" as Parser

TestCase {
    name: "Engine"

    property var calls: []
    property var pending: null
    property var result: null
    property var shared: ({})

    function makeHost(probeJson, compressJson, compressExit, asyncCompress, settings) {
        var self = this;
        return {
            pluginId: "bicShrink",
            parser: Parser,
            run: function (argv, timeoutMs, cb) {
                self.calls.push(argv.slice());
                if (argv[1] === "probe") {
                    cb(JSON.stringify(probeJson), 0);
                } else if (!asyncCompress) {
                    cb(JSON.stringify(compressJson), compressExit === undefined ? 0 : compressExit);
                }
            },
            notify: function (title, message, isError) {
                self.calls.push(["notify", title, message, isError]);
            },
            getSetting: function (key, fallback) {
                return settings && settings[key] !== undefined ? settings[key] : fallback;
            },
            getPending: function () { return self.pending; },
            setPending: function (value) { self.pending = value; },
            getBusy: function () { return self.shared.busy === true; },
            setBusy: function (value) { self.shared.busy = value === true; },
            onResult: function (report, exitCode) {
                self.result = {report: report, code: exitCode};
            },
            openConfirmation: function () { self.calls.push(["openConfirmation"]); }
        };
    }

    function compressCalls() {
        var n = 0;
        for (var i = 0; i < calls.length; i++)
            if (calls[i][1] === "compress") n++;
        return n;
    }

    function init() {
        calls = [];
        pending = null;
        result = null;
        shared = {busy: false};
    }

    function test_signed_warning_blocks_compress_until_confirm() {
        var e = Engine.createEngine(makeHost({signed: true, encrypted: false, animated: false},
                                             {files: [{status: "ok", reached: true, out_bytes: 480000}]}));
        compare(e.start(["/tmp/a.pdf"], 512000), true);
        compare(compressCalls(), 0);
        verify(pending !== null);
        compare(pending.warnings[0], "signature_invalidated");
        compare(calls[calls.length - 1][0], "openConfirmation");
        compare(e.confirm(), true);
        compare(compressCalls(), 1);
        compare(calls[compressCallIndex()].slice(-1)[0], "/tmp/a.pdf");
        compare(result.code, 0);
        compare(pending, null);
    }

    function compressCallIndex() {
        for (var i = 0; i < calls.length; i++)
            if (calls[i][1] === "compress") return i;
        return -1;
    }

    function test_encrypted_is_a_hard_stop() {
        var e = Engine.createEngine(makeHost({signed: false, encrypted: true, animated: false}, {}));
        compare(e.start(["/tmp/e.pdf"], 512000), true);
        compare(compressCalls(), 0);
        compare(pending, null);
        compare(calls[1][0], "notify");
    }

    function test_batch_partial_success_is_reported() {
        var report = {files: [
            {status: "ok", reached: true, out_bytes: 100},
            {status: "unreachable", reached: false, min_achievable_bytes: 610000}
        ]};
        var e = Engine.createEngine(makeHost({signed: false, encrypted: false, animated: false}, report, 1));
        compare(e.start(["/tmp/a.jpg", "/tmp/b.pdf"], 512000), true);
        compare(compressCalls(), 1);
        compare(result.code, 1);
        compare(result.report.files.length, 2);
    }

    function test_second_job_is_rejected_while_busy() {
        var e = Engine.createEngine(makeHost({signed: false, encrypted: false, animated: false}, {files: []}, 0, true));
        compare(e.start(["/tmp/a.jpg"], 512000), true);
        compare(e.start(["/tmp/b.jpg"], 512000), false);
    }

    function test_busy_is_shared_across_engines() {
        var clean = {signed: false, encrypted: false, animated: false};
        var e1 = Engine.createEngine(makeHost(clean, {files: []}, 0, true));
        var e2 = Engine.createEngine(makeHost(clean, {files: []}, 0, true));
        compare(e1.start(["/tmp/a.jpg"], 512000), true);
        compare(e2.start(["/tmp/b.jpg"], 512000), false);
        compare(compressCalls(), 1);
    }

    function test_double_confirm_is_rejected() {
        var e1 = Engine.createEngine(makeHost({signed: true, encrypted: false, animated: false},
                                              {files: []}));
        var e2 = Engine.createEngine(makeHost({signed: true, encrypted: false, animated: false},
                                              {files: []}));
        compare(e1.start(["/tmp/a.pdf"], 512000), true);
        compare(e2.confirm(), true);
        compare(e1.confirm(), false);
        compare(compressCalls(), 1);
    }

    function test_full_argv_construction() {
        var settings = {
            bicBinary: "/opt/bic",
            policy: "document",
            allowLowerQuality: true,
            outDir: "/tmp/out"
        };
        var e = Engine.createEngine(makeHost({signed: false, encrypted: false, animated: false},
                                             {files: []}, 0, false, settings));
        compare(e.start(["/tmp/a b-📄.pdf", "/tmp/c:d.jpg"], 512000), true);
        var expected = ["/opt/bic", "compress", "--target", "512000", "--json",
                        "--policy", "document", "--allow-lower-quality",
                        "--out-dir", "/tmp/out", "--",
                        "/tmp/a b-📄.pdf", "/tmp/c:d.jpg"];
        compare(JSON.stringify(calls[compressCallIndex()]), JSON.stringify(expected));
    }

    function test_local_busy_guards_when_host_getbusy_is_missing() {
        var host = makeHost({signed: false, encrypted: false, animated: false}, {files: []}, 0, true);
        host.getBusy = undefined;
        var e = Engine.createEngine(host);
        compare(e.start(["/tmp/a.jpg"], 512000), true);
        compare(e.start(["/tmp/b.jpg"], 512000), false);
        compare(compressCalls(), 1);
    }

    function test_local_busy_guards_when_host_getbusy_reports_false() {
        var host = makeHost({signed: false, encrypted: false, animated: false}, {files: []}, 0, true);
        host.getBusy = function () { return false; };
        var e = Engine.createEngine(host);
        compare(e.start(["/tmp/a.jpg"], 512000), true);
        compare(e.start(["/tmp/b.jpg"], 512000), false);
        compare(compressCalls(), 1);
    }
}
