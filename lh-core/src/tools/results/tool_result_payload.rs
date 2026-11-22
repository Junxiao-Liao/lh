#[cfg(test)]
use crate::tools::ExecutionLocation;

use super::tool_result::ToolResult;

pub fn tool_result_payload(result: &ToolResult) -> Result<String, serde_json::Error> {
    serde_json::to_string(result)
}

pub fn payload_tool_result(payload: &str) -> Result<ToolResult, serde_json::Error> {
    serde_json::from_str(payload)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::results::{
        EffectOutcome, ExecutionOutcome, Omission, OutputFileId, OutputFileReference, ReachedLimit,
        Termination,
    };

    fn minimal_result() -> ToolResult {
        ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: "call-1".into(),
            tool_name: "read".into(),
            operation: "src/lib.rs".into(),
            execution_outcome: ExecutionOutcome::Completed,
            effect_outcome: EffectOutcome::None,
            termination: None,
            exit_code: None,
            bounded_output: None,
            omission: None,
            output_file: None,
            output_unavailable: false,
            served: None,
            files: None,
            edit_mode: None,
            image: None,
            task: None,
            child: None,
        }
    }

    #[test]
    fn minimal_result_round_trips_without_optional_keys() {
        let payload = tool_result_payload(&minimal_result()).unwrap();
        assert_eq!(
            payload,
            r#"{"call_id":"call-1","tool_name":"read","operation":"src/lib.rs","execution_outcome":"completed","effect_outcome":"none"}"#
        );
        assert_eq!(payload_tool_result(&payload).unwrap(), minimal_result());
    }

    #[test]
    fn every_optional_field_survives_a_round_trip() {
        let result = ToolResult {
            execution_location: ExecutionLocation::Host,
            call_id: "call-2".into(),
            tool_name: "bash".into(),
            operation: "cargo test".into(),
            execution_outcome: ExecutionOutcome::Failed,
            effect_outcome: EffectOutcome::Possible,
            termination: Some(Termination::TimedOut { seconds: 30 }),
            exit_code: None,
            bounded_output: Some("thread panicked".into()),
            omission: Some(Omission {
                reached_limit: ReachedLimit::Bytes,
                omitted_lines: 40,
                omitted_bytes: 3400,
                first_line_partial: true,
            }),
            output_file: Some(OutputFileReference {
                output_file_id: OutputFileId::new("run-1").unwrap(),
                path: ".agents/sessions/s1/run-1.log".into(),
            }),
            output_unavailable: true,
            served: None,
            files: None,
            edit_mode: None,
            image: None,
            task: None,
            child: None,
        };
        assert_eq!(
            payload_tool_result(&tool_result_payload(&result).unwrap()).unwrap(),
            result
        );
    }

    #[test]
    fn file_tool_fields_round_trip_and_stay_optional() {
        use crate::tools::results::{FileWrite, ImageRecord, ServedFile};

        let mut result = minimal_result();
        result.served = Some(ServedFile {
            path: "src/lib.rs".into(),
            revision: "abc123".into(),
            first_line: 1,
            last_line: 40,
            total_lines: 200,
        });
        result.files = Some(vec![FileWrite {
            path: "src/lib.rs".into(),
            revision: "def456".into(),
            committed: true,
        }]);
        result.edit_mode = Some("exact".into());
        result.image = Some(ImageRecord {
            mime: "image/png".into(),
            width: 1,
            height: 1,
        });
        let payload = tool_result_payload(&result).unwrap();
        assert_eq!(payload_tool_result(&payload).unwrap(), result);
        let bare = payload_tool_result(
            r#"{"call_id":"c","tool_name":"read","operation":"p","execution_outcome":"completed","effect_outcome":"none"}"#,
        )
        .unwrap();
        assert_eq!(bare.served, None);
        assert_eq!(bare.files, None);
        assert_eq!(bare.edit_mode, None);
        assert_eq!(bare.image, None);
    }

    #[test]
    fn unknown_outcome_value_is_refused() {
        let payload = r#"{"call_id":"c","tool_name":"bash","operation":"cargo test","execution_outcome":"exploded","effect_outcome":"none"}"#;
        assert!(payload_tool_result(payload).is_err());
    }

    #[test]
    fn a_signal_termination_round_trips() {
        let mut result = minimal_result();
        result.termination = Some(Termination::Signaled { signal: 9 });
        let payload = tool_result_payload(&result).unwrap();
        assert!(payload.contains(r#""termination":{"signaled":{"signal":9}}"#));
        assert_eq!(payload_tool_result(&payload).unwrap(), result);
    }

    #[test]
    fn unknown_termination_value_is_refused() {
        let payload = r#"{"call_id":"c","tool_name":"bash","operation":"cargo test","execution_outcome":"completed","effect_outcome":"none","termination":"paused"}"#;
        assert!(payload_tool_result(payload).is_err());
    }

    #[test]
    fn unknown_key_is_refused() {
        let payload = r#"{"call_id":"c","tool_name":"bash","operation":"cargo test","execution_outcome":"completed","effect_outcome":"none","surprise":1}"#;
        assert!(payload_tool_result(payload).is_err());
    }

    #[test]
    fn missing_required_key_is_refused() {
        let payload =
            r#"{"tool_name":"bash","operation":"cargo test","execution_outcome":"completed"}"#;
        assert!(payload_tool_result(payload).is_err());
    }

    #[test]
    fn invalid_output_file_id_is_refused() {
        let payload = r#"{"call_id":"c","tool_name":"bash","operation":"cargo test","execution_outcome":"completed","effect_outcome":"none","output_file":{"output_file_id":"bad id","path":"a.log"}}"#;
        assert!(payload_tool_result(payload).is_err());
    }

    #[test]
    fn output_file_requires_both_id_and_path() {
        let payload = r#"{"call_id":"c","tool_name":"bash","operation":"cargo test","execution_outcome":"completed","effect_outcome":"none","output_file":{"output_file_id":"run-1"}}"#;
        assert!(payload_tool_result(payload).is_err());
    }
}
