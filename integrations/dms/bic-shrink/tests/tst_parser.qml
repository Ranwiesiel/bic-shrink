import QtTest
import "../parser.js" as Parser

TestCase {
    name: "Parser"

    function test_presets_from_bare_path() {
        var r = Parser.parseQuery("/home/me/transcript.pdf", "/home/me", "1 MB");
        compare(r.kind, "presets");
        compare(r.path, "/home/me/transcript.pdf");
        compare(r.items.length, 4);
        compare(r.items[0].targetBytes, 512000);
        compare(r.items[1].targetBytes, 1048576);
        compare(r.items[2].targetBytes, 2097152);
        compare(r.items[3].targetBytes, 1048576);
    }

    function test_launcher_trigger_word_is_stripped() {
        var direct = Parser.parseQuery("shrink 500k /tmp/opencode/dms-smoke/photo.jpg", "/home/me", "1 MB");
        compare(direct.kind, "direct");
        compare(direct.targetBytes, 512000);
        compare(direct.path, "/tmp/opencode/dms-smoke/photo.jpg");
        var presets = Parser.parseQuery("!shrink /home/me/transcript.pdf", "/home/me", "1 MB");
        compare(presets.kind, "presets");
        compare(presets.path, "/home/me/transcript.pdf");
    }

    function test_direct_target_and_decimal_comma() {
        var r = Parser.parseQuery("1,5m /home/me/a b-📄.pdf", "/home/me", "1 MB");
        compare(r.kind, "direct");
        compare(r.targetBytes, 1572864);
        compare(r.path, "/home/me/a b-📄.pdf");
        verify(Parser.parseTargetToken("500 KB") === 512000);
        verify(Parser.parseTargetToken("banana") === null);
    }

    function test_tilde_and_relative_path() {
        compare(Parser.expandTilde("~/x.pdf", "/home/me"), "/home/me/x.pdf");
        compare(Parser.parseQuery("x.pdf", "/home/me", "1 MB").kind, "error");
        compare(Parser.parseQuery("500k", "/home/me", "1 MB").kind, "error");
        compare(Parser.parseQuery("", "/home/me", "1 MB").kind, "hint");
    }

    function test_action_round_trip_keeps_colons_and_unicode() {
        var a = Parser.makeAction("shrink", 512000, "/tmp/a:b-cjk-📄.pdf");
        compare(a, "shrink:512000:/tmp/a:b-cjk-📄.pdf");
        var p = Parser.parseAction(a);
        compare(p.prefix, "shrink");
        compare(p.targetBytes, 512000);
        compare(p.path, "/tmp/a:b-cjk-📄.pdf");
    }

    function test_preflight_warning_mapping() {
        var w = Parser.probeWarnings({signed: true, encrypted: false, animated: true});
        compare(w.length, 2);
        compare(w[0], "signature_invalidated");
        compare(w[1], "animated_refused");
        verify(Parser.warningText("signature_invalidated").indexOf("signed") >= 0);
    }

    function test_report_warnings_aggregate_all_files() {
        var report = {files: [
            {warnings: ["signature_invalidated"]},
            {warnings: ["encrypted", "signature_invalidated"]},
            {warnings: []}
        ]};
        var w = Parser.reportWarnings(report);
        compare(w.length, 2);
        compare(w[0], "signature_invalidated");
        compare(w[1], "encrypted");
    }

    function test_unreachable_report_is_not_success() {
        var r = Parser.formatReport({files: [{min_achievable_bytes: 610000}]}, 4);
        compare(r.title, "Target unreachable");
        verify(r.message.indexOf("610000") >= 0);
        var ok = Parser.formatReport({files: [{out_bytes: 480000}]}, 0);
        compare(ok.title, "Compressed");
    }
}
