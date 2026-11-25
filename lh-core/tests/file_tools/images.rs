use std::sync::Arc;

use lh_core::Tool;

use super::common::{Fixture, ScriptedAnswerer, ScriptedReviewer, call};
use base64::{Engine, engine::general_purpose::STANDARD};
use lh_core::testing::{
    entry_tree::EntryKind,
    request_construction::build,
    tools::{ExecutionOutcome, OutputFiles, tool_call_payload, tool_result_payload},
};

const ONE_PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

#[tokio::test]
async fn an_image_read_spools_the_served_image_and_the_request_carries_its_bytes() {
    let fixture = Fixture::new("read-image").await;
    let png = STANDARD.decode(ONE_PIXEL_PNG).unwrap();
    std::fs::write(fixture.root.join("pixel.png"), &png).unwrap();
    let gate = fixture.gate(
        ScriptedReviewer::silent(),
        Arc::new(ScriptedAnswerer::new(vec![])),
    );
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": "pixel.png"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    let image = result.image.as_ref().unwrap();
    assert_eq!(image.mime, "image/png");
    assert_eq!((image.width, image.height), (1, 1));
    let reference = result.output_file.as_ref().unwrap();
    let spooled = std::fs::read(fixture.root.join(&reference.path)).unwrap();
    assert!(!spooled.is_empty());
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("image/png")
    );

    let call_entry = fixture
        .entries
        .append(
            EntryKind::ToolCall,
            &tool_call_payload(&request).unwrap(),
            lh_core::TimestampMs(3),
        )
        .await
        .unwrap();
    let result_entry = fixture
        .entries
        .append(
            EntryKind::ToolResult,
            &tool_result_payload(&result).unwrap(),
            lh_core::TimestampMs(4),
        )
        .await
        .unwrap();
    let output_files = OutputFiles::new(&fixture.database);
    let memory = lh_core::testing::project_memory::MemoryIndex::default();
    let sections = lh_core::testing::request_construction::PrefixSections {
        skills: None,
        memory: &memory,
        plan: &[],
        catalog: None,
        agent_prompt: None,
    };
    let model_request = build(
        &fixture.entries,
        &output_files,
        &fixture.root,
        result_entry.ordinal,
        call_entry.ordinal,
        &sections,
        &lh_core::testing::compaction::MaskPlan::default(),
    )
    .await
    .unwrap();
    let lh_core::ModelMessage::ToolResult { images, .. } = &model_request.messages[1] else {
        panic!("expected a tool result message");
    };
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].mime, "image/png");
    assert_eq!(images[0].bytes, spooled);
}

#[tokio::test]
async fn a_corrupt_image_fails_with_a_reason_and_no_spool() {
    let fixture = Fixture::new("read-image-bad").await;
    std::fs::write(
        fixture.root.join("fake.png"),
        b"\x89PNG\r\n\x1a\nnot really",
    )
    .unwrap();
    let gate = fixture.gate(
        ScriptedReviewer::silent(),
        Arc::new(ScriptedAnswerer::new(vec![])),
    );
    let read = fixture.read_tool();
    let request = call("read", serde_json::json!({"path": "fake.png"}));
    let context = fixture.context(&gate, &request).await;
    let result = read.execute(&request, &context).await;
    assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("could not be decoded")
    );
    assert!(result.output_file.is_none());
}
