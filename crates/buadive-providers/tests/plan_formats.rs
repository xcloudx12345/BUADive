//! Regression fixtures from a DeepSeek BYOK run. These tests never access the desktop or files.
use buadive_providers::{AgentDecision, StreamingActionParser, extract_decision};
use serde_json::json;

const SWITCH_DOWNLOADS: &str = r#"<｜DSML｜ calls>
<｜DSML｜ invoke name="switch_tab">
<｜DSML｜ parameter name="args" string="false">{"target": "Downloads"}</｜DSML｜ parameter>
</｜DSML｜ invoke>
</｜DSML｜ calls>"#;

#[test]
fn trace_dsml_switch_downloads_is_a_valid_plan() {
    let AgentDecision::Steps { steps, .. } = extract_decision(SWITCH_DOWNLOADS).unwrap() else { panic!("expected steps") };
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].tool, "switch_tab");
    assert_eq!(steps[0].args, json!({"target": "Downloads"}));
}

#[test]
fn dsml_fences_and_the_documented_end_token_are_supported() {
    for raw in [
        format!("```xml\n{SWITCH_DOWNLOADS}\n```"),
        format!("{SWITCH_DOWNLOADS}<｜end▁of▁sentence｜>"),
    ] {
        assert!(matches!(extract_decision(&raw).unwrap(), AgentDecision::Steps { steps, .. }
            if steps.len() == 1 && steps[0].args == json!({"target": "Downloads"})));
    }
}

#[test]
fn trace_dsml_list_files_and_empty_inspect_preserve_order() {
    let raw = r#"<｜DSML｜ calls>
<｜DSML｜ invoke name="list_files">
<｜DSML｜ parameter name="args" string="false">{"path": "Downloads"}</｜DSML｜ parameter>
</｜DSML｜ invoke>
<｜DSML｜ invoke name="inspect">

</｜DSML｜ invoke>
</｜DSML｜ calls>"#;
    let AgentDecision::Steps { steps, .. } = extract_decision(raw).unwrap() else { panic!("expected steps") };
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].tool, "list_files");
    assert_eq!(steps[0].args, json!({"path": "Downloads"}));
    assert_eq!(steps[1].tool, "inspect");
    assert_eq!(steps[1].args, json!({}));
}

#[test]
fn dsml_named_parameters_keep_json_types_and_unicode() {
    let raw = r#"<｜DSML｜calls><｜DSML｜invoke name="type_text">
<｜DSML｜parameter name="text" string="true">  Giữ ảnh con mèo &amp; A &lt; B  </｜DSML｜parameter>
<｜DSML｜parameter name="submit" string="false">false</｜DSML｜parameter>
</｜DSML｜invoke></｜DSML｜calls>"#;
    let AgentDecision::Steps { steps, .. } = extract_decision(raw).unwrap() else { panic!("expected steps") };
    assert_eq!(steps[0].args, json!({"text": "  Giữ ảnh con mèo &amp; A &lt; B  ", "submit": false}));
}

#[test]
fn dsml_done_preserves_the_question_for_the_user() {
    let raw = r#"<｜DSML｜calls><｜DSML｜invoke name="done">
<｜DSML｜parameter name="summary" string="true">[ASK] Bạn muốn giữ ảnh con mèo nào?</｜DSML｜parameter>
</｜DSML｜invoke></｜DSML｜calls>"#;
    assert!(matches!(extract_decision(raw).unwrap(), AgentDecision::Done { summary, .. }
        if summary == "[ASK] Bạn muốn giữ ảnh con mèo nào?"));
}

#[test]
fn incomplete_or_ambiguous_dsml_never_salvages_an_embedded_action() {
    for raw in [
        r#"<｜DSML｜calls><｜DSML｜invoke name="inspect">"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="inspect"></｜DSML｜invoke>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="inspect"></｜DSML｜invoke><｜DSML｜invoke name="click"><｜DSML｜parameter name="args" string="false">{"tool":"hotkey","args":{"keys":"Delete"}}</｜DSML｜parameter>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="inspect" name="hotkey"></｜DSML｜invoke></｜DSML｜calls>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="switch_tab"><｜DSML｜parameter name="target" string="true">A</｜DSML｜parameter><｜DSML｜parameter name="target" string="true">B</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜calls>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="switch_tab"><｜DSML｜parameter name="args" string="false">{"target":"A"}</｜DSML｜parameter><｜DSML｜parameter name="target" string="true">B</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜calls>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="switch_tab"><｜DSML｜parameter name="args" string="false">[]</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜calls>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="run_shell"><｜DSML｜parameter name="args" string="false">{"tool":"hotkey","args":{"keys":"Delete"}}</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜calls>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="switch_tab"></｜DSML｜invoke></｜DSML｜calls>"#,
        r#"<｜DSML｜calls><｜DSML｜invoke name="inspect"></｜DSML｜invoke></｜DSML｜calls> {"tool":"hotkey","args":{"keys":"Delete"}}"#,
    ] {
        assert!(extract_decision(raw).is_err(), "accepted malformed plan {raw}");
    }
}

#[test]
fn dsml_text_in_a_json_tool_argument_stays_text() {
    let raw = json!({"tool":"type_text","args":{"text": SWITCH_DOWNLOADS}}).to_string();
    let AgentDecision::Steps { steps, .. } = extract_decision(&raw).unwrap() else { panic!("expected steps") };
    assert_eq!(steps[0].tool, "type_text");
    assert_eq!(steps[0].args["text"], SWITCH_DOWNLOADS);
    let jsonl = format!("{{\"thought\":\"Typing a literal example\"}}\n{raw}\n");
    let AgentDecision::Steps { steps, .. } = extract_decision(&jsonl).unwrap() else { panic!("expected steps") };
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].args["text"], SWITCH_DOWNLOADS);
}

#[test]
fn dsml_actions_wait_for_the_complete_validated_response() {
    let mut parser = StreamingActionParser::new();
    for c in SWITCH_DOWNLOADS.chars() {
        assert!(parser.push_chunk(&c.to_string()).is_empty());
    }
    assert!(parser.finish().is_empty());
    assert!(matches!(extract_decision(SWITCH_DOWNLOADS).unwrap(), AgentDecision::Steps { .. }));
}

#[test]
fn dsml_plan_size_is_bounded() {
    let raw = format!(
        "<｜DSML｜calls><｜DSML｜invoke name=\"type_text\"><｜DSML｜parameter name=\"text\" string=\"true\">{}</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜calls>",
        "x".repeat(256 * 1024),
    );
    assert!(extract_decision(&raw).is_err());
}
