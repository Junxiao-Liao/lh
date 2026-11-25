use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use lh_core::{
    bootstrap::{
        build_catalog_fetcher, build_provider_factory_with_flows, build_provider_with_flows,
        open_auth_database, open_credential_store, open_user_database,
    },
    testing::{
        extensions::LoadedExtensions,
        provider::{
            AuthEntry, Credential, FinishReason, LoginFlow, LoginRegistry, LoginTokens,
            ModelCapabilities, ModelEntry, ModelMessage, ModelReference, ModelRequest,
            ModelStreamEvent, Provider, ProviderDeclaration, ProviderError, ProviderErrorKind,
            ProviderSet, ReasoningBlock, ResponseFormat, Secret, ThinkingStyle, ToolCall,
            ToolDefinition,
            formats::{ChatCompletions, Gemini, Messages, Responses, WireFormat},
            http::{HttpClient, RetryPolicy, execute_stream, execute_with_cancel},
        },
        store::TimestampMs,
    },
};
use serde_json::{Value, json};

use super::{
    stub::{StubResponse, StubServer},
    temp_home,
};

fn empty_extensions() -> LoadedExtensions {
    LoadedExtensions {
        extensions: Vec::new(),
        errors: Vec::new(),
    }
}

#[tokio::test]
async fn keyless_provider_with_inline_models_completes_without_catalog_or_key() {
    let home = temp_home();
    let user = open_user_database(&home);
    let credentials = open_credential_store(open_auth_database(&home));
    let catalog = build_catalog_fetcher(&user, &empty_extensions());

    let seen_auth = Arc::new(Mutex::new(None::<String>));
    let seen_path = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_body = Arc::new(Mutex::new(String::new()));
    let auth_slot = Arc::clone(&seen_auth);
    let path_slot = Arc::clone(&seen_path);
    let body_slot = Arc::clone(&seen_body);

    let server = StubServer::start(move |req| {
        path_slot.lock().unwrap().push(req.path.clone());
        *auth_slot.lock().unwrap() = req.header("authorization").map(str::to_owned);
        *body_slot.lock().unwrap() = req.body.clone();
        StubResponse::json(
            r#"{"choices":[{"message":{"content":"local ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}}"#,
        )
    });

    let declaration = ProviderDeclaration {
        id: "ollama".to_owned(),
        base_url: server.base_url(),
        format: "chat-completions".to_owned(),
        catalog_url: None,
        catalog_reader: None,
        models: vec![ModelEntry {
            id: "qwen3".to_owned(),
            display_name: None,
            context_window: Some(32768),
            output_limit: Some(4096),
            thinking_levels: vec!["low".to_owned(), "high".to_owned()],
            thinking_style: Some(ThinkingStyle::Effort),
            input_image: Some(true),
        }],
        auth: AuthEntry::None,
        extra_headers: vec![("x-local".to_owned(), "1".to_owned())],
    };

    let provider = build_provider_with_flows(declaration, credentials, catalog, LoginRegistry::new())
        .unwrap();
    let request = ModelRequest {
        model: "qwen3".to_owned(),
        messages: vec![ModelMessage::User {
            text: "hi".to_owned(),
        }],
        thinking: 1.0,
        max_output_tokens: Some(256),
        temperature: Some(0.2),
        response_format: Some(ResponseFormat::JsonObject),
        ..ModelRequest::default()
    };
    let response = provider.complete(&request).await.unwrap();
    assert_eq!(response.text.as_deref(), Some("local ok"));
    assert_eq!(response.finish_reason, Some(FinishReason::Stop));
    assert!(seen_auth.lock().unwrap().is_none());
    assert_eq!(*seen_path.lock().unwrap(), vec!["/chat/completions"]);
    let body: Value = serde_json::from_str(&seen_body.lock().unwrap()).unwrap();
    assert_eq!(body["reasoning_effort"], "high");
    assert_eq!(body["max_tokens"], 256);
    assert_eq!(body["temperature"], 0.2);
    assert_eq!(body["response_format"]["type"], "json_object");
}

#[tokio::test]
async fn custom_auth_header_prefix_and_extra_headers_are_sent() {
    let home = temp_home();
    let user = open_user_database(&home);
    let credentials = open_credential_store(open_auth_database(&home));
    credentials
        .put(
            "azure",
            "api-key",
            &Credential::ApiKey {
                api_key: Secret::new("az-key-123"),
            },
            TimestampMs(1),
        )
        .await
        .unwrap();
    let catalog = build_catalog_fetcher(&user, &empty_extensions());

    let captured_headers = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let slot = Arc::clone(&captured_headers);
    let server = StubServer::start(move |req| {
        *slot.lock().unwrap() = req.headers.clone();
        StubResponse::json(
            r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"length"}]}"#,
        )
    });

    let declaration = ProviderDeclaration {
        id: "azure".to_owned(),
        base_url: server.base_url(),
        format: "chat-completions".to_owned(),
        catalog_url: None,
        catalog_reader: None,
        models: Vec::new(),
        auth: AuthEntry::ApiKey {
            header: Some("api-key".to_owned()),
            prefix: Some(String::new()),
            env_var: Some("CUSTOM_AZURE_KEY".to_owned()),
        },
        extra_headers: vec![
            ("HTTP-Referer".to_owned(), "https://lh.local".to_owned()),
            ("X-Title".to_owned(), "lh".to_owned()),
        ],
    };

    let provider = build_provider_with_flows(declaration, credentials, catalog, LoginRegistry::new())
        .unwrap();
    let response = provider
        .complete(&ModelRequest {
            model: "gpt".to_owned(),
            messages: vec![ModelMessage::User {
                text: "hi".to_owned(),
            }],
            ..ModelRequest::default()
        })
        .await
        .unwrap();
    assert_eq!(response.finish_reason, Some(FinishReason::Length));
    let headers = captured_headers.lock().unwrap();
    assert!(
        headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("api-key") && v == "az-key-123")
    );
    assert!(
        !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("authorization"))
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("http-referer") && v == "https://lh.local")
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-title") && v == "lh")
    );
}

struct CustomFlow {
    refreshes: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl LoginFlow for CustomFlow {
    fn flow_name(&self) -> &str {
        "custom-oauth"
    }

    async fn refresh(
        &self,
        _provider_id: &str,
        tokens: &LoginTokens,
        now: TimestampMs,
    ) -> Result<LoginTokens, ProviderError> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        Ok(LoginTokens {
            access_token: Secret::new("fresh-token"),
            refresh_token: tokens.refresh_token.clone(),
            id_token: tokens.id_token.clone(),
            client_id: tokens.client_id.clone(),
            expires_at_ms: TimestampMs(now.0 + 3_600_000),
            scopes: tokens.scopes.clone(),
        })
    }
}

#[tokio::test]
async fn login_registry_dispatches_by_flow_name_and_rejects_unknown_flows() {
    let home = temp_home();
    let user = open_user_database(&home);
    let credentials = open_credential_store(open_auth_database(&home));
    let catalog = build_catalog_fetcher(&user, &empty_extensions());

    let unknown_decl = ProviderDeclaration {
        id: "mystery".to_owned(),
        base_url: "http://127.0.0.1:1".to_owned(),
        format: "chat-completions".to_owned(),
        catalog_url: None,
        catalog_reader: None,
        models: Vec::new(),
        auth: AuthEntry::Login {
            flow: "missing-flow".to_owned(),
        },
        extra_headers: Vec::new(),
    };
    let err = build_provider_with_flows(
        unknown_decl,
        credentials.clone(),
        catalog.clone(),
        LoginRegistry::new(),
    )
    .err()
    .unwrap();
    assert_eq!(err.kind, ProviderErrorKind::Resolution);
    assert!(err.to_string().contains("missing-flow"));

    credentials
        .put(
            "custom",
            "custom-oauth",
            &Credential::Login(LoginTokens {
                access_token: Secret::new("stale-token"),
                refresh_token: Secret::new("refresh"),
                id_token: String::new(),
                client_id: "cid".to_owned(),
                expires_at_ms: TimestampMs(0),
                scopes: Vec::new(),
            }),
            TimestampMs(1),
        )
        .await
        .unwrap();

    let seen_auth = Arc::new(Mutex::new(String::new()));
    let slot = Arc::clone(&seen_auth);
    let server = StubServer::start(move |req| {
        *slot.lock().unwrap() = req.header("authorization").unwrap_or("").to_owned();
        StubResponse::json(r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#)
    });

    let refreshes = Arc::new(AtomicUsize::new(0));
    let mut registry = LoginRegistry::new();
    registry.register(Arc::new(CustomFlow {
        refreshes: Arc::clone(&refreshes),
    }));

    let custom_decl = ProviderDeclaration {
        id: "custom".to_owned(),
        base_url: server.base_url(),
        format: "chat-completions".to_owned(),
        catalog_url: None,
        catalog_reader: None,
        models: Vec::new(),
        auth: AuthEntry::Login {
            flow: "custom-oauth".to_owned(),
        },
        extra_headers: Vec::new(),
    };
    let (set, errors) = ProviderSet::new(vec![custom_decl]);
    assert!(errors.is_empty());
    let factory = build_provider_factory_with_flows(set, credentials, catalog, registry);
    let resolved = factory
        .resolve(&ModelReference::parse("custom/m1").unwrap())
        .unwrap();
    let response = resolved
        .provider
        .complete(&ModelRequest {
            model: resolved.model,
            messages: vec![ModelMessage::User {
                text: "go".to_owned(),
            }],
            ..ModelRequest::default()
        })
        .await
        .unwrap();
    assert_eq!(response.text.as_deref(), Some("ok"));
    assert_eq!(refreshes.load(Ordering::SeqCst), 1);
    assert_eq!(seen_auth.lock().unwrap().as_str(), "Bearer fresh-token");
}

#[test]
fn gemini_wire_format_round_trips_tools_thinking_structured_output_and_streaming() {
    let seen_path = Arc::new(Mutex::new(String::new()));
    let seen_body = Arc::new(Mutex::new(String::new()));
    let path_slot = Arc::clone(&seen_path);
    let body_slot = Arc::clone(&seen_body);
    let server = StubServer::start(move |req| {
        *path_slot.lock().unwrap() = req.path.clone();
        *body_slot.lock().unwrap() = req.body.clone();
        if req.path.contains("streamGenerateContent") {
            StubResponse::sse(concat!(
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"thought\":true,\"text\":\"plan\",\"thoughtSignature\":\"sig-1\"}]}}]}\n\n",
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"hello\"},{\"functionCall\":{\"id\":\"c1\",\"name\":\"read\",\"args\":{\"path\":\"a.txt\"}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":20,\"cachedContentTokenCount\":5,\"candidatesTokenCount\":12,\"thoughtsTokenCount\":4}}\n\n",
            ))
        } else {
            StubResponse::json(
                r#"{"candidates":[{"content":{"role":"model","parts":[{"thought":true,"text":"think","thoughtSignature":"sig-0"},{"text":"done"}]},"finishReason":"MAX_TOKENS"}],"usageMetadata":{"promptTokenCount":15,"cachedContentTokenCount":3,"candidatesTokenCount":9,"thoughtsTokenCount":2}}"#,
            )
        }
    });

    let request = ModelRequest {
        model: "gemini-2.5-pro".to_owned(),
        system: vec!["Be precise.".to_owned()],
        messages: vec![
            ModelMessage::User {
                text: "check".to_owned(),
            },
            ModelMessage::AssistantReasoning {
                blocks: vec![
                    ReasoningBlock {
                        format: "gemini".to_owned(),
                        kind: "thought".to_owned(),
                        text: Some("prior thought".to_owned()),
                        signature: Some("sig-prev".to_owned()),
                        data: None,
                        id: None,
                    },
                    ReasoningBlock {
                        format: "messages".to_owned(),
                        kind: "thinking".to_owned(),
                        text: Some("foreign ignored".to_owned()),
                        signature: Some("foreign-sig".to_owned()),
                        data: None,
                        id: None,
                    },
                ],
            },
            ModelMessage::AssistantToolCall {
                call: ToolCall {
                    call_id: "call-0".to_owned(),
                    tool_name: "read".to_owned(),
                    arguments: r#"{"path":"x"}"#.to_owned(),
                },
            },
            ModelMessage::ToolResult {
                call_id: "call-0".to_owned(),
                text: "contents".to_owned(),
                images: Vec::new(),
            },
        ],
        tools: vec![ToolDefinition {
            name: "read".to_owned(),
            description: "reads file".to_owned(),
            input_schema: json!({"type": "object"}),
        }],
        thinking: 0.5,
        max_output_tokens: Some(1024),
        temperature: Some(0.1),
        response_format: Some(ResponseFormat::JsonSchema {
            name: "out".to_owned(),
            schema: json!({"type": "object"}),
            strict: true,
        }),
    };
    let caps = ModelCapabilities {
        thinking_levels: vec!["1024".to_owned(), "4096".to_owned()],
        thinking_style: Some(ThinkingStyle::Budget),
        input_image: Some(true),
    };

    let http_req = Gemini.build_request(&server.base_url(), &request, &caps).unwrap();
    let response = execute_with_cancel(
        &HttpClient::new(),
        &Gemini,
        "google",
        &http_req,
        RetryPolicy::default(),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(response.text.as_deref(), Some("done"));
    assert_eq!(response.finish_reason, Some(FinishReason::Length));
    assert_eq!(response.reasoning.len(), 1);
    assert_eq!(response.reasoning[0].signature.as_deref(), Some("sig-0"));
    assert_eq!(response.usage.unwrap().uncached_input, 12);
    assert_eq!(response.usage.unwrap().cache_read, 3);
    assert_eq!(response.usage.unwrap().reasoning, Some(2));
    assert!(seen_path.lock().unwrap().contains("gemini-2.5-pro:generateContent"));
    let body: Value = serde_json::from_str(&seen_body.lock().unwrap()).unwrap();
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 1024);
    assert_eq!(body["generationConfig"]["responseMimeType"], "application/json");
    assert_eq!(body["contents"][1]["parts"][0]["thoughtSignature"], "sig-prev");
    assert_eq!(body["contents"][2]["parts"][0]["functionResponse"]["name"], "read");

    let stream_req = Gemini
        .build_stream_request(&server.base_url(), &request, &caps)
        .unwrap();
    let events = std::sync::Mutex::new(Vec::new());
    let streamed = execute_stream(
        &HttpClient::new(),
        &Gemini,
        "google",
        &stream_req,
        RetryPolicy::default(),
        &|event| events.lock().unwrap().push(event),
        &AtomicBool::new(false),
    )
    .unwrap();
    let events = events.into_inner().unwrap();
    assert_eq!(streamed.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(streamed.tool_calls.len(), 1);
    assert!(events.iter().any(|e| matches!(e, ModelStreamEvent::ThinkingDelta(t) if t == "plan")));
    assert!(events.iter().any(|e| matches!(e, ModelStreamEvent::TextDelta(t) if t == "hello")));
    assert!(events.iter().any(|e| matches!(e, ModelStreamEvent::ToolCallDelta { tool_name: Some(n), .. } if n == "read")));
}

#[test]
fn opaque_reasoning_and_stream_deltas_round_trip_on_messages_and_responses() {
    let msg_sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"step 1\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-anth\"}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"read\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"p\\\":1}\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":8}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    let msg_server = StubServer::start(move |_| StubResponse::sse(msg_sse));
    let msg_events = std::sync::Mutex::new(Vec::new());
    let msg_req = Messages
        .build_request(
            &msg_server.base_url(),
            &ModelRequest {
                model: "claude".to_owned(),
                messages: vec![
                    ModelMessage::User {
                        text: "go".to_owned(),
                    },
                    ModelMessage::AssistantReasoning {
                        blocks: vec![
                            ReasoningBlock {
                                format: "messages".to_owned(),
                                kind: "thinking".to_owned(),
                                text: Some("prior".to_owned()),
                                signature: Some("sig-prev".to_owned()),
                                data: None,
                                id: None,
                            },
                            ReasoningBlock {
                                format: "responses".to_owned(),
                                kind: "reasoning".to_owned(),
                                text: None,
                                signature: None,
                                data: Some("enc".to_owned()),
                                id: None,
                            },
                        ],
                    },
                    ModelMessage::AssistantToolCall {
                        call: ToolCall {
                            call_id: "t0".to_owned(),
                            tool_name: "read".to_owned(),
                            arguments: "{}".to_owned(),
                        },
                    },
                ],
                ..ModelRequest::default()
            },
            &ModelCapabilities::default(),
        )
        .unwrap();
    let sent_msg_body: Value = serde_json::from_str(msg_req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent_msg_body["messages"][1]["role"], "assistant");
    assert_eq!(sent_msg_body["messages"][1]["content"][0]["type"], "thinking");
    assert_eq!(
        sent_msg_body["messages"][1]["content"][0]["signature"],
        "sig-prev"
    );
    assert_eq!(sent_msg_body["messages"][1]["content"][1]["type"], "tool_use");
    let msg_resp = execute_stream(
        &HttpClient::new(),
        &Messages,
        "anthropic",
        &msg_req,
        RetryPolicy::default(),
        &|e| msg_events.lock().unwrap().push(e),
        &AtomicBool::new(false),
    )
    .unwrap();
    let msg_events = msg_events.into_inner().unwrap();
    assert_eq!(msg_resp.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(msg_resp.reasoning.len(), 1);
    assert_eq!(msg_resp.reasoning[0].signature.as_deref(), Some("sig-anth"));
    assert!(msg_events.iter().any(|e| matches!(e, ModelStreamEvent::ThinkingDelta(t) if t == "step 1")));
    assert!(msg_events.iter().any(|e| matches!(e, ModelStreamEvent::ToolCallDelta { arguments_delta, .. } if arguments_delta == "{\"p\":1}")));

    let resp_sse = concat!(
        "event: response.reasoning_summary_text.delta\ndata: {\"delta\":\"oai think\"}\n\n",
        "event: response.output_item.done\ndata: {\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"enc-blob\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"oai think\"}]}}\n\n",
        "event: response.output_item.added\ndata: {\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"c1\",\"name\":\"bash\"}}\n\n",
        "event: response.function_call_arguments.delta\ndata: {\"item_id\":\"fc_1\",\"delta\":\"{\\\"cmd\\\":\\\"ls\\\"}\"}\n\n",
        "event: response.output_item.done\ndata: {\"item\":{\"type\":\"function_call\",\"call_id\":\"c1\",\"name\":\"bash\",\"arguments\":\"{\\\"cmd\\\":\\\"ls\\\"}\"}}\n\n",
        "event: response.completed\ndata: {\"response\":{\"usage\":{\"input_tokens\":5,\"output_tokens\":6}}}\n\n",
    );
    let resp_server = StubServer::start(move |_| StubResponse::sse(resp_sse));
    let resp_events = std::sync::Mutex::new(Vec::new());
    let resp_req = Responses
        .build_request(
            &resp_server.base_url(),
            &ModelRequest {
                model: "o3".to_owned(),
                messages: vec![
                    ModelMessage::User {
                        text: "hi".to_owned(),
                    },
                    ModelMessage::AssistantReasoning {
                        blocks: vec![ReasoningBlock {
                            format: "responses".to_owned(),
                            kind: "reasoning".to_owned(),
                            text: Some("sum".to_owned()),
                            signature: None,
                            data: Some("enc-prior".to_owned()),
                            id: Some("rs_0".to_owned()),
                        }],
                    },
                ],
                thinking: 1.0,
                ..ModelRequest::default()
            },
            &ModelCapabilities {
                thinking_levels: vec!["high".to_owned()],
                thinking_style: Some(ThinkingStyle::Effort),
                input_image: None,
            },
        )
        .unwrap();
    let sent_resp_body: Value = serde_json::from_str(resp_req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent_resp_body["include"][0], "reasoning.encrypted_content");
    assert_eq!(sent_resp_body["input"][1]["encrypted_content"], "enc-prior");
    let resp = execute_stream(
        &HttpClient::new(),
        &Responses,
        "openai",
        &resp_req,
        RetryPolicy::default(),
        &|e| resp_events.lock().unwrap().push(e),
        &AtomicBool::new(false),
    )
    .unwrap();
    let resp_events = resp_events.into_inner().unwrap();
    assert_eq!(resp.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(resp.reasoning.len(), 1);
    assert_eq!(resp.reasoning[0].data.as_deref(), Some("enc-blob"));
    assert!(resp_events.iter().any(|e| matches!(e, ModelStreamEvent::ThinkingDelta(t) if t == "oai think")));
    assert!(resp_events.iter().any(|e| matches!(e, ModelStreamEvent::ToolCallDelta { arguments_delta, .. } if arguments_delta == "{\"cmd\":\"ls\"}")));
}

#[test]
fn context_length_exceeded_is_distinguished_from_invalid_request() {
    let cases = [
        (
            400,
            r#"{"error":{"code":"context_length_exceeded","message":"This model's maximum context length is 128000 tokens."}}"#,
        ),
        (
            400,
            r#"{"error":{"type":"invalid_request_error","message":"prompt is too long: 210000 tokens > 200000 maximum"}}"#,
        ),
        (
            400,
            r#"{"error":{"message":"The input token count exceeds the maximum number of tokens allowed."}}"#,
        ),
    ];
    for (status, body) in cases {
        let err = ChatCompletions.classify_error("p", status, body);
        assert_eq!(err.kind, ProviderErrorKind::ContextLengthExceeded, "body: {body}");
    }
    let ordinary = ChatCompletions.classify_error(
        "p",
        400,
        r#"{"error":{"message":"unknown parameter foo"}}"#,
    );
    assert_eq!(ordinary.kind, ProviderErrorKind::InvalidRequest);
}

#[test]
fn retry_after_is_honored_and_retry_backoff_is_cancellable() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_clone = Arc::clone(&attempts);
    let server = StubServer::start(move |_| {
        if attempts_clone.fetch_add(1, Ordering::SeqCst) == 0 {
            StubResponse::status(429, r#"{"error":{"message":"rate limited"}}"#)
                .with_header("Retry-After", "0")
        } else {
            StubResponse::json(
                r#"{"choices":[{"message":{"content":"recovered"},"finish_reason":"stop"}]}"#,
            )
        }
    });
    let req = ChatCompletions
        .build_request(
            &server.base_url(),
            &ModelRequest {
                model: "m".to_owned(),
                messages: vec![ModelMessage::User {
                    text: "hi".to_owned(),
                }],
                ..ModelRequest::default()
            },
            &ModelCapabilities::default(),
        )
        .unwrap();
    let started = Instant::now();
    let resp = execute_with_cancel(
        &HttpClient::new(),
        &ChatCompletions,
        "p",
        &req,
        RetryPolicy {
            max_attempts: 3,
            base_ms: 5_000,
            cap_ms: 10_000,
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(resp.text.as_deref(), Some("recovered"));
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "Retry-After: 0 must skip the 5s default backoff"
    );

    let fail_server = StubServer::start(|_| {
        StubResponse::status(503, r#"{"error":{"message":"busy"}}"#)
    });
    let fail_req = ChatCompletions
        .build_request(
            &fail_server.base_url(),
            &ModelRequest {
                model: "m".to_owned(),
                messages: vec![ModelMessage::User {
                    text: "hi".to_owned(),
                }],
                ..ModelRequest::default()
            },
            &ModelCapabilities::default(),
        )
        .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_trigger = Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        cancel_trigger.store(true, Ordering::SeqCst);
    });
    let cancel_start = Instant::now();
    let err = execute_with_cancel(
        &HttpClient::new(),
        &ChatCompletions,
        "p",
        &fail_req,
        RetryPolicy {
            max_attempts: 4,
            base_ms: 10_000,
            cap_ms: 20_000,
        },
        &cancel,
    )
    .unwrap_err();
    assert_eq!(err.kind, ProviderErrorKind::Cancelled);
    assert!(
        cancel_start.elapsed() < Duration::from_secs(2),
        "cancellation must interrupt retry backoff promptly"
    );
}
