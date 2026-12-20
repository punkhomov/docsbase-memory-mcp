use serde_json::Value;

pub fn success_text(response: &Value) -> &str {
    let result = &response["result"];
    assert_eq!(result["isError"], false, "{response}");
    let blocks = result["content"].as_array().expect("tool content");
    assert_eq!(blocks.len(), 1, "{response}");
    assert_eq!(blocks[0]["type"], "text", "{response}");
    blocks[0]["text"].as_str().expect("tool result text")
}

/// Before MCP 2026-07-28 only objects can be returned in structuredContent.
pub fn legacy_array(response: &Value) -> Vec<Value> {
    let text = success_text(response);
    assert!(
        response["result"].get("structuredContent").is_none(),
        "{response}"
    );
    serde_json::from_str(text).expect("JSON array in the text block")
}
