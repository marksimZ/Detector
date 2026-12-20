#[cfg(test)]
mod tests {
    use detector_lib::adapters::antigravity::parse_agy_transcript;
    use detector_lib::adapters::claude::parse_claude_jsonl;
    use detector_lib::adapters::client_meta::{
        concise_short_title, extract_agy_model_changes_from_text, load_client_metadata,
        load_codex_global_sqlite_fast, normalize_agy_model_label, parse_agy_annotation_pbtxt,
        strip_win_verbatim_prefix,
    };
    use detector_lib::adapters::codex::parse_codex_rollout;
    use detector_lib::adapters::diagnostics::models_match;
    use detector_lib::adapters::dsh::{parse_dsh_jsonl_str, parse_dsh_projcache};
    use detector_lib::adapters::token_est::estimate_tokens;
    use detector_lib::adapters::TelemetryCoordinator;
    use detector_lib::db::Database;
    use detector_lib::focus::{
        classify_foreground_window, FocusTracker, ForegroundClass, ForegroundWindowInfo,
    };
    use detector_lib::instance::{bind_instance_listener, try_wake_existing_instance};
    use detector_lib::models::{AnatomyPreview, AppSettings, HarnessKind, SessionSummary};
    use detector_lib::pricing::{default_catalog_entries, PricingResolver};
    use detector_lib::proxy::{build_proxy_router, ProxySharedState};
    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::response::Response;
    use axum::routing::post;
    use axum::Router;
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use tempfile::TempDir;

    fn test_pricing() -> PricingResolver {
        PricingResolver::new(default_catalog_entries(), None)
    }

    #[test]
    fn test_agy_parser_semantics_and_compaction() {
        let dir = TempDir::new().unwrap();
        let conv_dir = dir
            .path()
            .join("11111111-2222-3333-4444-555555555555")
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&conv_dir).unwrap();
        let transcript = conv_dir.join("transcript.jsonl");

        let lines = [
            serde_json::json!({
                "step_index": 0,
                "source": "USER_EXPLICIT",
                "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:00Z",
                "content": "<USER_REQUEST>\nBuild Detector app\n</USER_REQUEST>"
            })
            .to_string(),
            serde_json::json!({
                "step_index": 1,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:05Z",
                "model": "gemini-4-carbon-medium",
                "input_tokens": 12000,
                "cache_read_tokens": 8000,
                "output_tokens": 250,
                "thinking": "Analyzing request",
                "tool_calls": [{"name": "exit_plan_mode", "args": {}}]
            })
            .to_string(),
            serde_json::json!({
                "step_index": 2,
                "source": "SYSTEM",
                "type": "CHECKPOINT",
                "created_at": "2026-12-08T04:01:00Z",
                "input_tokens": 2000,
                "cache_read_tokens": 10000,
                "output_tokens": 300,
                "content": "# Resuming from a compaction\nSummary here"
            })
            .to_string(),
            serde_json::json!({
                "step_index": 3,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:01:10Z",
                "model": "gemini-4-neon-medium",
                "input_tokens": 1500,
                "cache_read_tokens": 12500,
                "output_tokens": 400,
                "content": "Executing after compaction",
                "tool_calls": [{"name": "invoke_subagent", "args": {"Role": "Verifier", "Model": "flash"}}]
            })
            .to_string(),
        ]
        .join("\n");
        std::fs::write(&transcript, lines).unwrap();

        let detail = parse_agy_transcript(&transcript, &test_pricing(), 1000).unwrap();
        assert_eq!(detail.summary.title, "Build Detector app");
        // AGY surface_tokens = uncached input_tokens + cache_read_tokens on latest step
        assert_eq!(detail.summary.surface_tokens, 14000);
        assert_eq!(detail.summary.compaction_count, 1);
        assert_eq!(detail.summary.model_switch_count, 1);
        assert_eq!(detail.summary.subagent_count, 1);
        assert_eq!(detail.summary.current_model, "gemini-4-neon-medium");
        assert!(detail.anatomy.is_inferred_base);
        // Step 1 surface was 20,000 -> inferred base > 19,900
        assert!(detail.anatomy.system_base_tokens > 19_900);
        // Older non-base blocks before CHECKPOINT must be marked evicted
        assert!(detail.blocks.iter().any(|b| b.evicted));
    }

    #[test]
    fn test_codex_parser_no_double_count_cached() {
        let dir = TempDir::new().unwrap();
        let rollout = dir.path().join("rollout-test.jsonl");
        let lines = [
            serde_json::json!({
                "timestamp": "2026-09-10T09:23:33.815Z",
                "type": "session_meta",
                "payload": {
                    "session_id": "codex-abc-123",
                    "cwd": "C:\\workspace\\Detector",
                    "base_instructions": "You are Codex.",
                    "context_window": 272000
                }
            })
            .to_string(),
            serde_json::json!({
                "timestamp": "2026-09-10T09:23:34.000Z",
                "type": "turn_context",
                "payload": {"model": "gpt-reserve", "effort": "high"}
            })
            .to_string(),
            serde_json::json!({
                "timestamp": "2026-09-10T09:23:40.000Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": {
                        "total_token_usage": {
                            "input_tokens": 164445,
                            "cached_input_tokens": 163584,
                            "cache_write_input_tokens": 0,
                            "output_tokens": 533,
                            "reasoning_output_tokens": 330
                        },
                        "last_token_usage": {
                            "input_tokens": 164445,
                            "cached_input_tokens": 163584,
                            "cache_write_input_tokens": 0,
                            "output_tokens": 533,
                            "reasoning_output_tokens": 330
                        },
                        "model_context_window": 258400
                    }
                }
            })
            .to_string(),
            serde_json::json!({
                "timestamp": "2026-09-10T09:24:00.000Z",
                "type": "compacted",
                "payload": {"message": "Compacted turn 1"}
            })
            .to_string(),
            serde_json::json!({
                "timestamp": "2026-09-10T09:24:05.000Z",
                "type": "turn_context",
                "payload": {"model": "gpt-6-astra", "effort": "medium"}
            })
            .to_string(),
        ]
        .join("\n");
        std::fs::write(&rollout, lines).unwrap();

        let detail = parse_codex_rollout(&rollout, &test_pricing(), 1000).unwrap();
        // Codex input_tokens ALREADY includes cached_input_tokens!
        assert_eq!(detail.summary.surface_tokens, 164_445);
        assert_eq!(detail.summary.total_cached_input, 163_584);
        assert_eq!(detail.summary.total_uncached_input, 164_445 - 163_584);
        assert_eq!(detail.summary.context_window, 258_400);
        assert_eq!(detail.summary.compaction_count, 1);
        assert_eq!(detail.summary.model_switch_count, 1);
        assert_eq!(detail.summary.current_model, "gpt-6-astra");
    }

    #[test]
    fn test_dsh_projcache_and_zstd_real_readonly_check() {
        let dir = TempDir::new().unwrap();
        let proj = dir.path().join("test-dsh-session.json");
        let payload = serde_json::json!({
            "version": 7,
            "record": {
                "identity": {"createdAt": 1794995444688i64, "cwd": "C:\\workspace\\Detector"},
                "rows": {
                    "title": {"val": "DSH telemetry check"},
                    "workingDirectory": {"val": "C:\\workspace\\Detector"},
                    "modelSelection": {"val": {"lastUsed": {"provider": "deepseek-account", "model": "deepseek-flash", "reasoningEffort": "high"}}},
                    "contextPressure": {"val": {"surfaceTokens": 135758, "contextWindow": 1048576}},
                    "contextBreakdown": {"val": {"breakdown": {"systemTokens": 1448, "toolsTokens": 7525, "messageTokens": 134310}}},
                    "tokenUsage": {"val": {
                        "totals": {"uncachedInputTokens": 143901, "outputTokens": 39244, "cacheReadTokens": 5357568, "cacheWriteTokens": 0},
                        "last": {"turn": 1, "step": 59, "buckets": {"uncachedInputTokens": 3090, "outputTokens": 528, "cacheReadTokens": 170240, "cacheWriteTokens": 0}}
                    }}
                }
            }
        });
        std::fs::write(&proj, serde_json::to_string(&payload).unwrap()).unwrap();

        let detail = parse_dsh_projcache(&proj, dir.path(), &test_pricing(), 2000, false).unwrap();
        assert_eq!(detail.summary.surface_tokens, 135_758);
        assert_eq!(detail.summary.context_window, 1_048_576);
        assert_eq!(detail.anatomy.system_base_tokens, 1448);
        assert_eq!(detail.anatomy.tools_tokens, 7525);
        assert_eq!(detail.summary.current_model, "deepseek-flash");

        // Also test JSONL parser helper for DSH zstd lines
        let jsonl = r#"{"seq":1,"type":"assistant","model":"deepseek-flash","content":"hello","usage":{"uncachedInputTokens":100,"cacheReadTokens":900,"outputTokens":50}}"#;
        let (steps, blocks, models, _, _) =
            parse_dsh_jsonl_str(jsonl, &test_pricing(), "deepseek-flash").unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].surface_tokens, 1000);
        assert_eq!(blocks.len(), 1);
        assert_eq!(models, vec!["deepseek-flash"]);

        // Read-only verify real local DSH zstd file if present on developer machine
        if let Some(home) = dirs::home_dir() {
            let dsh_sessions = home.join(".dsh").join("sessions");
            if dsh_sessions.exists() {
                if let Some(entry) = walkdir::WalkDir::new(&dsh_sessions)
                    .max_depth(4)
                    .into_iter()
                    .flatten()
                    .find(|e| e.file_name() == "session.v4.jsonl.zstd")
                {
                    let res = detector_lib::adapters::dsh::decode_zstd_to_string(entry.path());
                    assert!(res.is_ok(), "ruzstd failed on real DSH zstd: {:?}", res.err());
                    assert!(!res.unwrap().is_empty());
                }
            }
        }
    }

    #[tokio::test]
    async fn test_proxy_passthrough_sse_and_upstream_chaining() {
        // 1. Start mock upstream SSE server
        let mock_app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let sse = concat!(
                    "data: {\"id\":\"1\",\"model\":\"gpt-4o-2024-11-20\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
                    "data: {\"id\":\"1\",\"model\":\"gpt-4o-2024-11-20\",\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"prompt_tokens_details\":{\"cached_tokens\":800},\"completion_tokens\":45}}\n\n",
                    "data: [DONE]\n\n"
                );
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "text/event-stream")
                    .body(Body::from(sse))
                    .unwrap()
            }),
        );
        let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_port = mock_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        // 2. Start Detector Proxy server
        let tmp = TempDir::new().unwrap();
        let db = Database::open(tmp.path().join("test.sqlite")).unwrap();
        let coord = Arc::new(Mutex::new(TelemetryCoordinator::new()));
        let pricing = Arc::new(Mutex::new(test_pricing()));
        let settings = Arc::new(Mutex::new(AppSettings {
            warn_threshold_pct: 75.0,
            critical_threshold_pct: 90.0,
            proxy_port: 0,
            proxy_enabled: true,
            agy_root: String::new(),
            codex_root: String::new(),
            dsh_root: String::new(),
            claude_root: String::new(),
            gemini_root: String::new(),
            hud_x: None,
            hud_y: None,
            hud_click_through: false,
            autostart_enabled: false,
            daily_budget_usd: 15.0,
        }));

        let pstate = ProxySharedState {
            client: reqwest::Client::new(),
            db: db.clone(),
            coordinator: coord.clone(),
            pricing,
            settings,
            total_requests: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            on_update: None,
        };
        let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_port = proxy_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(proxy_listener, build_proxy_router(pstate)).await;
        });

        // 3. Call proxy via /upstream/{encoded_origin}/v1/chat/completions
        let upstream_origin = format!("http://127.0.0.1:{mock_port}");
        let encoded = urlencoding::encode(&upstream_origin);
        let url = format!("http://127.0.0.1:{proxy_port}/upstream/{encoded}/v1/chat/completions");

        let client = reqwest::Client::new();
        let resp = client
            .post(&url)
            .header("content-type", "application/json")
            .body(
                serde_json::json!({
                    "model": "gpt-4o",
                    "stream": true,
                    "messages": [{"role": "user", "content": "ping"}]
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let text = resp.text().await.unwrap();
        assert!(text.contains("gpt-4o-2024-11-20"));
        assert!(text.contains("[DONE]"));

        // Allow async tee task to commit to SQLite
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        let logs = db.get_recent_proxy_logs(10).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].requested_model, "gpt-4o");
        assert_eq!(logs[0].routed_model, "gpt-4o-2024-11-20");
        assert_eq!(logs[0].surface_tokens, 1200);
        assert_eq!(logs[0].cached_tokens, 800);
        assert_eq!(logs[0].output_tokens, 45);
        assert!(!logs[0].req_full.is_empty());
        assert!(!logs[0].resp_full.is_empty());
        // Verify virtual proxy session was created with silent-remap alert
        let c = coord.lock().unwrap();
        assert_eq!(c.proxy_sessions.len(), 1);
        assert!(!c.recent_alerts.is_empty());
        assert!(c.recent_alerts[0].title.contains("Remapped"));
        let _ = PathBuf::new();
    }

    #[test]
    fn test_codex_unique_rollout_id_and_skip_preamble_title() {
        let dir = TempDir::new().unwrap();
        let f1 = dir
            .path()
            .join("rollout-2026-09-08T00-05-14-01a07c9d-d7fc-7ad3-aba1-df0802b295b8.jsonl");
        let f2 = dir
            .path()
            .join("rollout-2026-09-10T17-23-33-01a07c9d-d7fc-7ad3-aba1-df0802b295b8_01a08aa1-2ca5-7622-9d46-ee1cf2f27f48.jsonl");

        let make_body = |prompt: &str| {
            [
                serde_json::json!({
                    "timestamp": "2026-09-10T09:23:33.815Z",
                    "type": "session_meta",
                    "payload": {"session_id": "01a07c9d-d7fc-7ad3-aba1-df0802b295b8", "cwd": "C:\\workspace"}
                })
                .to_string(),
                serde_json::json!({
                    "timestamp": "2026-09-10T09:23:34.000Z",
                    "type": "response_item",
                    "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "# AGENTS.md instructions <INSTRUCTIONS>"}]}
                })
                .to_string(),
                serde_json::json!({
                    "timestamp": "2026-09-10T09:23:35.000Z",
                    "type": "response_item",
                    "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": prompt}]}
                })
                .to_string(),
            ]
            .join("\n")
        };

        std::fs::write(&f1, make_body("First Codex Task")).unwrap();
        std::fs::write(&f2, make_body("Resumed Codex Task")).unwrap();

        let d1 = parse_codex_rollout(&f1, &test_pricing(), 1000).unwrap();
        let d2 = parse_codex_rollout(&f2, &test_pricing(), 2000).unwrap();
        assert_ne!(d1.summary.session_id, d2.summary.session_id);
        assert_eq!(d1.summary.title, "First Codex Task");
        assert_eq!(d2.summary.title, "Resumed Codex Task");
    }

    #[test]
    fn test_claude_code_parser_and_subagent_parent() {
        let dir = TempDir::new().unwrap();
        let proj = dir.path().join("c--workspace-Detector");
        let parent_uuid = "10e3b5a8-429d-4395-8a7a-4a8bcf4d7afb";
        let sub_dir = proj.join(parent_uuid).join("subagents");
        std::fs::create_dir_all(&sub_dir).unwrap();

        let parent_file = proj.join(format!("{parent_uuid}.jsonl"));
        let sub_file = sub_dir.join("agent-sub-01.jsonl");

        let parent_lines = [
            serde_json::json!({
                "type": "user",
                "sessionId": parent_uuid,
                "cwd": "C:\\workspace\\Detector",
                "timestamp": "2026-12-08T05:00:00Z",
                "message": {"role": "user", "content": "Analyze architecture"}
            })
            .to_string(),
            serde_json::json!({
                "type": "assistant",
                "sessionId": parent_uuid,
                "timestamp": "2026-12-08T05:00:01Z",
                "message": {
                    "model": "<synthetic>",
                    "usage": {"input_tokens": 0, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0, "output_tokens": 0},
                    "content": [{"type": "text", "text": "No response requested."}]
                }
            })
            .to_string(),
            serde_json::json!({
                "type": "assistant",
                "sessionId": parent_uuid,
                "timestamp": "2026-12-08T05:00:05Z",
                "message": {
                    "model": "claude-opus-5-5",
                    "usage": {
                        "input_tokens": 20,
                        "cache_creation_input_tokens": 24000,
                        "cache_read_input_tokens": 1000,
                        "output_tokens": 450,
                        "output_tokens_details": {"thinking_tokens": 160}
                    },
                    "content": [
                        {"type": "thinking", "thinking": "Checking files"},
                        {"type": "text", "text": "Done."}
                    ]
                }
            })
            .to_string(),
            serde_json::json!({
                "type": "ai-title",
                "sessionId": parent_uuid,
                "aiTitle": "Claude Architecture Review"
            })
            .to_string(),
            serde_json::json!({
                "type": "cost-state",
                "sessionId": parent_uuid,
                "totalCostUSD": 0.42
            })
            .to_string(),
        ]
        .join("\n");
        std::fs::write(&parent_file, parent_lines).unwrap();

        let sub_lines = [
            serde_json::json!({
                "type": "user",
                "sessionId": parent_uuid,
                "timestamp": "2026-12-08T05:00:10Z",
                "message": {"role": "user", "content": "Scan sub-module"}
            })
            .to_string(),
            serde_json::json!({
                "type": "assistant",
                "sessionId": parent_uuid,
                "timestamp": "2026-12-08T05:00:12Z",
                "message": {
                    "model": "claude-sonnet-4",
                    "usage": {"input_tokens": 100, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 5000, "output_tokens": 100},
                    "content": [{"type": "text", "text": "Sub done."}]
                }
            })
            .to_string(),
        ]
        .join("\n");
        std::fs::write(&sub_file, sub_lines).unwrap();

        let p_det = parse_claude_jsonl(&parent_file, &test_pricing(), 1000).unwrap();
        assert_eq!(p_det.summary.title, "Claude Architecture Review");
        assert_eq!(p_det.steps.len(), 1); // <synthetic> skipped
        assert_eq!(p_det.summary.surface_tokens, 25_020);
        assert!((p_det.summary.estimated_cost_usd - 0.42).abs() < 1e-6);
        assert!(!p_det.summary.is_subagent);

        let s_det = parse_claude_jsonl(&sub_file, &test_pricing(), 2000).unwrap();
        assert!(s_det.summary.is_subagent);
        assert_eq!(
            s_det.summary.parent_session_id.as_deref(),
            Some(format!("clc:{parent_uuid}").as_str())
        );

        // Read-only verify real ~/.claude/projects files if present
        if let Some(home) = dirs::home_dir() {
            let cp = home.join(".claude").join("projects");
            if cp.exists() {
                if let Some(entry) = walkdir::WalkDir::new(&cp)
                    .max_depth(4)
                    .into_iter()
                    .flatten()
                    .find(|e| {
                        e.file_type().is_file()
                            && e.path().extension().and_then(|x| x.to_str()) == Some("jsonl")
                    })
                {
                    let res = parse_claude_jsonl(entry.path(), &test_pricing(), 0);
                    assert!(res.is_ok(), "Failed real Claude JSONL: {:?}", res.err());
                }
            }
        }
    }

    #[test]
    fn test_diagnostics_spike_cache_cliff_codex_rate_limit_and_tree_rollup() {
        let dir = TempDir::new().unwrap();

        // 1. AGY Parent + Child tree rollup + Spike + Cache Cliff
        let p_dir = dir
            .path()
            .join("parent-1111")
            .join(".system_generated")
            .join("logs");
        let c_dir = dir
            .path()
            .join("child-2222")
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&p_dir).unwrap();
        std::fs::create_dir_all(&c_dir).unwrap();

        let p_log = p_dir.join("transcript.jsonl");
        let c_log = c_dir.join("transcript.jsonl");

        let p_lines = [
            serde_json::json!({
                "step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:00Z", "content": "<USER_REQUEST>Root task</USER_REQUEST>"
            }).to_string(),
            serde_json::json!({
                "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:05Z", "model": "gemini-4-carbon-medium",
                "input_tokens": 1000, "cache_read_tokens": 19000, "output_tokens": 200,
                "tool_calls": [{"name": "invoke_subagent", "args": {"Role": "Helper", "Model": "flash"}}]
            }).to_string(),
            serde_json::json!({
                "step_index": 2, "source": "MODEL", "type": "GENERIC",
                "created_at": "2026-12-08T04:00:06Z",
                "content": "Created the following subagent:\n{\n  \"conversationId\": \"child-2222\"\n}"
            }).to_string(),
            // Step 3: +30k spike AND Cache Cliff (100% -> 4% cache hit, uncached 48k)
            serde_json::json!({
                "step_index": 3, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:10Z", "model": "gemini-4-carbon-medium",
                "input_tokens": 48000, "cache_read_tokens": 2000, "output_tokens": 300
            }).to_string(),
        ].join("\n");
        std::fs::write(&p_log, p_lines).unwrap();

        let c_lines = [
            serde_json::json!({
                "step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:07Z", "content": "Helper task"
            }).to_string(),
            serde_json::json!({
                "step_index": 1, "source": "MODEL", "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:09Z", "model": "gemini-4-neon-medium",
                "input_tokens": 10000, "cache_read_tokens": 0, "output_tokens": 500
            }).to_string(),
        ].join("\n");
        std::fs::write(&c_log, c_lines).unwrap();

        let db = Database::open(dir.path().join("tree.sqlite")).unwrap();
        let settings = AppSettings {
            warn_threshold_pct: 75.0,
            critical_threshold_pct: 90.0,
            proxy_port: 17890,
            proxy_enabled: false,
            agy_root: dir.path().to_string_lossy().to_string(),
            codex_root: String::new(),
            dsh_root: String::new(),
            claude_root: String::new(),
            gemini_root: String::new(),
            hud_x: None,
            hud_y: None,
            hud_click_through: false,
            autostart_enabled: false,
            daily_budget_usd: 15.0,
        };
        let mut coord = TelemetryCoordinator::new();
        let (summaries, _, _) = coord.scan_once(&settings, &db, &test_pricing());
        assert_eq!(
            summaries
                .iter()
                .filter(|s| s.harness == HarnessKind::Agy)
                .count(),
            2
        );

        let parent = summaries.iter().find(|s| s.session_id == "agy:parent-1111").unwrap();
        let child = summaries.iter().find(|s| s.session_id == "agy:child-2222").unwrap();
        assert_eq!(parent.cache_cliff_count, 1);
        assert_eq!(parent.max_spike_tokens, 30_000);
        assert!(child.is_subagent);
        assert_eq!(child.parent_session_id.as_deref(), Some("agy:parent-1111"));
        assert!((parent.tree_total_cost_usd - (parent.estimated_cost_usd + child.estimated_cost_usd)).abs() < 1e-6);

        // 2. Codex rate_limits extraction
        let cdx_file = dir.path().join("rollout-rl.jsonl");
        let cdx_lines = [
            serde_json::json!({
                "timestamp": "2026-09-10T09:23:33.815Z",
                "type": "session_meta",
                "payload": {"session_id": "rl-1", "thread_source": "guardian_review"}
            }).to_string(),
            serde_json::json!({
                "timestamp": "2026-09-10T09:23:40.000Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": {"last_token_usage": {"input_tokens": 1000, "cached_input_tokens": 500, "output_tokens": 100}},
                    "rate_limits": {
                        "plan_type": "plus",
                        "primary": {"used_percent": 42.0, "window_minutes": 10080, "resets_at": 1789636986}
                    }
                }
            }).to_string(),
        ].join("\n");
        std::fs::write(&cdx_file, cdx_lines).unwrap();
        let cdx_det = parse_codex_rollout(&cdx_file, &test_pricing(), 1000).unwrap();
        assert!(cdx_det.summary.is_subagent);
        let rl = cdx_det.summary.rate_limit.unwrap();
        assert_eq!(rl.plan_type.as_deref(), Some("plus"));
        assert_eq!(rl.primary.unwrap().used_pct, 42.0);
    }

    #[test]
    fn test_single_instance_wakeup_and_bpe_tokenizer() {
        let dir = TempDir::new().unwrap();
        let lock = dir.path().join("instance.lock");
        assert!(!try_wake_existing_instance(&lock));

        let listener = bind_instance_listener(&lock).unwrap();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 16];
                let n = stream.read(&mut buf).unwrap_or(0);
                if std::str::from_utf8(&buf[..n]).unwrap_or("").contains("WAKE") {
                    let _ = stream.write_all(b"OK\n");
                }
            }
        });
        assert!(try_wake_existing_instance(&lock));
        let _ = handle.join();

        // BPE tokenizer checks (small exact + large sampled)
        let small = estimate_tokens("Hello world, this is Detector telemetry!");
        assert!(small >= 6 && small <= 12);
        let huge = "fn main() { println!(\"telemetry\"); }\n".repeat(1500);
        let huge_tok = estimate_tokens(&huge);
        assert!(huge_tok > 5_000);
    }

    #[test]
    fn test_selected_vs_routed_mismatch_and_concise_client_titles() {
        // 1. AGY UI label normalization & mismatch detection
        assert_eq!(
            normalize_agy_model_label("Gemini 4 Carbon (Medium)"),
            "gemini-4-carbon-medium"
        );
        assert_eq!(
            normalize_agy_model_label("Claude Opus 5.5 (Low)"),
            "claude-opus-5-5-low"
        );

        let dir = TempDir::new().unwrap();
        let logs = dir.path().join("conv-mismatch").join(".system_generated").join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let tp = logs.join("transcript.jsonl");
        let lines = [
            serde_json::json!({
                "step_index": 0,
                "source": "USER_EXPLICIT",
                "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:00Z",
                "content": "<USER_REQUEST>\n帮我做下C盘的全面清理，保证我现在在玩的游戏稳步进行\n</USER_REQUEST>\n<USER_SETTINGS_CHANGE>\nThe user changed setting `Model Selection` from None to Gemini 4 Carbon (Medium). No need to comment.\n</USER_SETTINGS_CHANGE>"
            }).to_string(),
            serde_json::json!({
                "step_index": 1,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:05Z",
                "model": "gemini-4-carbon-medium",
                "input_tokens": 1000,
                "cache_read_tokens": 9000,
                "output_tokens": 100
            }).to_string(),
            serde_json::json!({
                "step_index": 2,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:10Z",
                "model": "gemini-4-hydrogen-high",
                "input_tokens": 1000,
                "cache_read_tokens": 10000,
                "output_tokens": 200
            }).to_string(),
        ].join("\n");
        std::fs::write(&tp, lines).unwrap();

        let det = parse_agy_transcript(&tp, &test_pricing(), 1000).unwrap();
        assert_eq!(det.summary.selected_model, "gemini-4-carbon-medium");
        assert_eq!(det.summary.current_model, "gemini-4-hydrogen-high");
        assert!(det.summary.is_route_mismatch);
        assert_eq!(det.summary.mismatch_step_count, 1);
        assert!(!det.steps[0].is_route_mismatch);
        assert!(det.steps[1].is_route_mismatch);
        assert_eq!(det.summary.title, "C盘的全面清理");

        // 2. Claude family alias matching vs mismatch
        assert!(models_match("opus", "claude-opus-5-5"));
        assert!(!models_match("opus", "claude-haiku-4-5"));

        // 3. Concise title shortening
        let short = concise_short_title(
            "写一个能监测token用量 上下文 路由到什么模型 适配codex antigravity dsh等主流harness的APP，先grill我明确需求",
            22,
        );
        assert!(short.chars().count() <= 23);

        // 4. Read-only verify local client metadata store loading if present
        if let Some(home) = dirs::home_dir() {
            let s = AppSettings {
                warn_threshold_pct: 75.0,
                critical_threshold_pct: 90.0,
                proxy_port: 17890,
                proxy_enabled: false,
                agy_root: home.join(".gemini").join("antigravity").join("brain").to_string_lossy().to_string(),
                codex_root: home.join(".codex").join("sessions").to_string_lossy().to_string(),
                dsh_root: home.join(".dsh").to_string_lossy().to_string(),
                claude_root: home.join(".claude").join("projects").to_string_lossy().to_string(),
                gemini_root: home.join(".gemini").join("tmp").to_string_lossy().to_string(),
                hud_x: None,
                hud_y: None,
                hud_click_through: false,
                autostart_enabled: false,
                daily_budget_usd: 15.0,
            };
            let meta = load_client_metadata(&s);
            assert!(!meta.agy_summaries.is_empty() || !meta.codex_threads.is_empty());
        }
    }

    fn make_dummy_session(
        session_id: &str,
        harness: HarnessKind,
        title: &str,
        cwd: &str,
        last_activity_ms: i64,
    ) -> SessionSummary {
        SessionSummary {
            session_id: session_id.to_string(),
            harness,
            title: title.to_string(),
            cwd: cwd.to_string(),
            current_model: "gpt-5.5".to_string(),
            current_phase: "Main".to_string(),
            model_switch_count: 0,
            distinct_models: vec![],
            compaction_count: 0,
            surface_tokens: 1000,
            context_window: 200_000,
            fill_pct: 0.5,
            total_uncached_input: 500,
            total_cached_input: 500,
            total_cache_write: 0,
            total_output: 100,
            total_reasoning: 0,
            last_cache_hit_pct: 50.0,
            avg_cache_hit_pct: 50.0,
            estimated_cost_usd: 0.01,
            is_subagent: false,
            subagent_count: 0,
            started_at: String::new(),
            updated_at_ms: last_activity_ms,
            last_activity_ms,
            is_archived: false,
            source_path: String::new(),
            breakdown_preview: AnatomyPreview::default(),
            rate_limit: None,
            cache_cliff_count: 0,
            max_spike_tokens: 0,
            parent_session_id: None,
            child_session_ids: vec![],
            tree_total_cost_usd: 0.01,
            tree_total_tokens: 1100,
            selected_model: "gpt-5.5".to_string(),
            is_route_mismatch: false,
            mismatch_step_count: 0,
            is_orchestrated: false,
            is_orchestrated_relay: false,
            orchestrated_step_count: 0,
            title_is_client_summary: true,
        }
    }

    #[test]
    fn test_codex_desktop_chatgpt_exe_global_sqlite_route_and_verbatim_cwd() {
        let mut foreground = ForegroundWindowInfo {
            pid: 200,
            exe_path: r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe".into(),
            exe_name: "ChatGPT.exe".into(),
            window_title: "ChatGPT".into(),
        };
        assert_eq!(
            classify_foreground_window(&foreground),
            ForegroundClass::Harness(HarnessKind::Cdx)
        );
        foreground.exe_path.clear();
        assert_eq!(
            classify_foreground_window(&foreground),
            ForegroundClass::Harness(HarnessKind::Cdx)
        );

        let temp = TempDir::new().unwrap();
        let db_path = temp.path().join(".codex-global-state.sqlite");
        let conn = rusqlite::Connection::open(db_path).unwrap();
        conn.execute("CREATE TABLE settings(scope TEXT, key TEXT, value TEXT)", [])
            .unwrap();
        let id = "01a25a81-d6ce-70d0-af15-ee2e49d001ec";
        let viewed_ms = 1_796_730_171_307_i64;
        let mut activity = serde_json::Map::new();
        activity.insert(serde_json::json!(["local", id]).to_string(), viewed_ms.into());
        for (key, value) in [
            (
                "desktop-last-route-v1",
                serde_json::json!(format!("/local/{id}")).to_string(),
            ),
            (
                "thread-user-activity-times-v1",
                serde_json::Value::Object(activity).to_string(),
            ),
        ] {
            conn.execute(
                "INSERT INTO settings(scope, key, value) VALUES ('global', ?1, ?2)",
                rusqlite::params![key, value],
            )
            .unwrap();
        }
        drop(conn);
        let (active_id, view_times, _, _) = load_codex_global_sqlite_fast(temp.path());
        assert_eq!(active_id.as_deref(), Some(id));
        assert_eq!(view_times.get(id), Some(&viewed_ms));

        let cwd = strip_win_verbatim_prefix(r"\\?\C:\workspace\demo-bot");
        assert_eq!(cwd, r"C:\workspace\demo-bot");
        let preferred = format!("cdx:{id}");
        let sessions = [
            make_dummy_session("agy:previous", HarnessKind::Agy, "Previous", "AGY Workspace", 3000),
            make_dummy_session(&preferred, HarnessKind::Cdx, "Open conversation", &cwd, 1000),
            make_dummy_session(
                "cdx:newer",
                HarnessKind::Cdx,
                "Recent rollout",
                r"C:\workspace\Detector",
                2000,
            ),
        ];
        let mut tracker = FocusTracker {
            last_active_harness: Some(HarnessKind::Agy),
            active_session_id: Some("agy:previous".into()),
            preferred_cdx_thread_id: active_id,
            ..FocusTracker::default()
        };
        assert!(tracker.resolve(Some(&foreground), &sessions));
        assert_eq!(tracker.last_active_harness, Some(HarnessKind::Cdx));
        assert_eq!(tracker.active_session_id.as_deref(), Some(preferred.as_str()));

        foreground.window_title = "Detector - Codex".into();
        assert!(tracker.resolve(Some(&foreground), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("cdx:newer"));
        assert!(tracker.resolve(None, &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some(preferred.as_str()));
    }

    #[test]
    fn test_focus_window_classification_and_active_conversation_switching() {
        // 1. Parse AGY annotation pbtxt (title, last_user_view_time, archived)
        let pb = r#"title:"C盘清理与游戏优化"  archived:true  plan_execute:true  last_user_view_time:{seconds:1796730171  nanos:307000000}"#;
        let (title, viewed_ms, archived, plan_exec) = parse_agy_annotation_pbtxt(pb);
        assert_eq!(title.as_deref(), Some("C盘清理与游戏优化"));
        assert_eq!(viewed_ms, 1796730171307);
        assert!(archived);
        assert!(plan_exec);

        // 2. Win32 foreground window classification
        let agy_win = ForegroundWindowInfo {
            pid: 100,
            exe_path: r"C:\Users\alice\AppData\Local\Programs\antigravity\Antigravity.exe".into(),
            exe_name: "Antigravity.exe".into(),
            window_title: "lib.rs - Detector - Antigravity".into(),
        };
        let agy_win2 = ForegroundWindowInfo {
            pid: 101,
            exe_path: r"C:\Users\alice\AppData\Local\Programs\antigravity\Antigravity.exe".into(),
            exe_name: "Antigravity.exe".into(),
            window_title: "index.tsx - WebPortal - Antigravity".into(),
        };
        let agy_win_generic = ForegroundWindowInfo {
            pid: 102,
            exe_path: r"C:\Users\alice\AppData\Local\Programs\antigravity\Antigravity.exe".into(),
            exe_name: "Antigravity.exe".into(),
            window_title: "Antigravity".into(),
        };
        let cdx_win = ForegroundWindowInfo {
            pid: 200,
            exe_path: r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1123.13983.0_x64__2p2nqsd0c76g0\app\Codex.exe".into(),
            exe_name: "Codex.exe".into(),
            window_title: "Codex".into(),
        };
        let dsh_win = ForegroundWindowInfo {
            pid: 300,
            exe_path: r"C:\Programs\dsh\DeepSeek Harness.exe".into(),
            exe_name: "DeepSeek Harness.exe".into(),
            window_title: "DeepSeek Harness".into(),
        };
        let dsh_browser = ForegroundWindowInfo {
            pid: 301,
            exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
            exe_name: "msedge.exe".into(),
            window_title: "DSH Web - DeepSeek Harness".into(),
        };
        let vscode_win = ForegroundWindowInfo {
            pid: 400,
            exe_path: r"C:\Program Files\Microsoft VS Code\Code.exe".into(),
            exe_name: "Code.exe".into(),
            window_title: "lib.rs - Detector - Visual Studio Code".into(),
        };
        let detector_win = ForegroundWindowInfo {
            pid: 500,
            exe_path: r"C:\workspace\Detector\src-tauri\target\release\detector.exe".into(),
            exe_name: "detector.exe".into(),
            window_title: "Detector".into(),
        };

        assert_eq!(classify_foreground_window(&agy_win), ForegroundClass::Harness(HarnessKind::Agy));
        assert_eq!(classify_foreground_window(&cdx_win), ForegroundClass::Harness(HarnessKind::Cdx));
        assert_eq!(classify_foreground_window(&dsh_win), ForegroundClass::Harness(HarnessKind::Dsh));
        assert_eq!(classify_foreground_window(&dsh_browser), ForegroundClass::Harness(HarnessKind::Dsh));
        assert_eq!(classify_foreground_window(&vscode_win), ForegroundClass::IdeOrTerminal);
        assert_eq!(classify_foreground_window(&detector_win), ForegroundClass::SelfDetector);

        // 3. FocusTracker resolution across harnesses & intra-harness workspace / tab clicks
        let mut sessions = vec![
            make_dummy_session("agy:det", HarnessKind::Agy, "HUD 精简", r"C:\workspace\Detector", 1000),
            make_dummy_session("agy:web", HarnessKind::Agy, "Web Portal", r"C:\workspace\WebPortal", 3000),
            make_dummy_session("cdx:app", HarnessKind::Cdx, "Codex 任务", r"C:\workspace\demo-ide", 2000),
            make_dummy_session("dsh:d1", HarnessKind::Dsh, "DSH 分析", r"C:\workspace\dsh-project", 5000),
        ];

        let mut tracker = FocusTracker::default();
        // Focusing AGY workspace "Detector" picks agy:det even though agy:web (3000) & dsh:d1 (5000) are newer
        assert!(tracker.resolve(Some(&agy_win), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("agy:det"));
        assert_eq!(tracker.last_active_harness, Some(HarnessKind::Agy));

        // Alt+Tab to another AGY workspace "WebPortal" switches to agy:web
        assert!(tracker.resolve(Some(&agy_win2), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("agy:web"));

        // Alt+Tab to Codex switches immediately to cdx:app
        assert!(tracker.resolve(Some(&cdx_win), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("cdx:app"));
        assert_eq!(tracker.last_active_harness, Some(HarnessKind::Cdx));

        // Alt+Tab to DeepSeek Harness switches to dsh:d1
        assert!(tracker.resolve(Some(&dsh_win), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("dsh:d1"));
        assert_eq!(tracker.last_active_harness, Some(HarnessKind::Dsh));

        // Focusing Detector keeps dsh:d1 sticky
        assert!(!tracker.resolve(Some(&detector_win), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("dsh:d1"));

        // Clicking agy:det tab inside AGY updates its last_activity_ms to 9000 -> AGY window follows it
        sessions[0].last_activity_ms = 9000;
        assert!(tracker.resolve(Some(&agy_win_generic), &sessions));
        assert_eq!(tracker.active_session_id.as_deref(), Some("agy:det"));
    }

    #[test]
    fn test_orchestration_mode_lightweight_executor_no_false_mismatch() {
        // 1. Version numbers with dots (5.5 / 4.6) must not be truncated
        assert_eq!(
            extract_agy_model_changes_from_text(
                "The user changed setting `Model Selection` from Gemini 4 Neon (High) to Claude Opus 5.5 (Low). No need to comment."
            ),
            vec!["claude-opus-5-5-low".to_string()]
        );
        assert_eq!(
            extract_agy_model_changes_from_text(
                "The user changed setting `Model Selection` from None to Claude Opus 4.6 (Thinking). No need to comment."
            ),
            vec!["claude-opus-4-6-thinking".to_string()]
        );

        // 2. Orchestration Mode (Planner flagship -> exit_plan_mode -> Executor lightweight -> enter_plan_mode)
        let dir = TempDir::new().unwrap();
        let logs = dir.path().join("conv-orch").join(".system_generated").join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let tp = logs.join("transcript.jsonl");
        let lines = [
            serde_json::json!({
                "step_index": 0,
                "source": "USER_EXPLICIT",
                "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:00Z",
                "content": "<USER_REQUEST>\n实现编排模式检测\n</USER_REQUEST>\n<USER_SETTINGS_CHANGE>\nThe user changed setting `Model Selection` from None to Gemini 4 Carbon (Medium). No need to comment.\n</USER_SETTINGS_CHANGE>"
            }).to_string(),
            serde_json::json!({
                "step_index": 1,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:05Z",
                "model": "gemini-4-carbon-medium",
                "input_tokens": 1000,
                "cache_read_tokens": 9000,
                "output_tokens": 120,
                "tool_calls": [{"name": "exit_plan_mode", "args": {}}]
            }).to_string(),
            serde_json::json!({
                "step_index": 2,
                "source": "SYSTEM",
                "type": "SYSTEM_MESSAGE",
                "created_at": "2026-12-08T04:00:06Z",
                "content": "Plan mode is off: this turn runs on the execution model."
            }).to_string(),
            serde_json::json!({
                "step_index": 3,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:10Z",
                "model": "gemini-4-hydrogen-high",
                "input_tokens": 1000,
                "cache_read_tokens": 11000,
                "output_tokens": 250
            }).to_string(),
            serde_json::json!({
                "step_index": 4,
                "source": "USER_EXPLICIT",
                "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:12Z",
                "content": "顺手把这里也改一下"
            }).to_string(),
            serde_json::json!({
                "step_index": 5,
                "source": "SYSTEM",
                "type": "SYSTEM_MESSAGE",
                "created_at": "2026-12-08T04:00:13Z",
                "content": "[plan review due] Call enter_plan_mode now."
            }).to_string(),
            serde_json::json!({
                "step_index": 6,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:15Z",
                "model": "gemini-4-hydrogen-high",
                "input_tokens": 1200,
                "cache_read_tokens": 11500,
                "output_tokens": 80,
                "tool_calls": [{"name": "enter_plan_mode", "args": {}}]
            }).to_string(),
        ]
        .join("\n");
        std::fs::write(&tp, lines).unwrap();

        let det = parse_agy_transcript(&tp, &test_pricing(), 1000).unwrap();
        assert!(det.summary.is_orchestrated);
        assert!(det.summary.is_orchestrated_relay);
        assert_eq!(det.summary.orchestrated_step_count, 2);
        assert!(!det.summary.is_route_mismatch);
        assert_eq!(det.summary.mismatch_step_count, 0);
        assert_eq!(det.steps[0].phase, "Planner");
        assert!(!det.steps[0].is_orchestrated_relay);
        assert_eq!(det.steps[1].phase, "Executor");
        assert!(det.steps[1].is_orchestrated_relay);
        assert!(!det.steps[1].is_route_mismatch);
        assert_eq!(det.steps[2].phase, "Executor");
        assert!(det.steps[2].is_orchestrated_relay);
        assert!(!det.steps[2].is_route_mismatch);

        // 3. Genuine unexpected fallback BEFORE exit_plan_mode (in Planner phase) STILL flags mismatch
        let tp_bad = logs.join("transcript_bad.jsonl");
        let bad_lines = [
            serde_json::json!({
                "step_index": 0,
                "source": "USER_EXPLICIT",
                "type": "USER_INPUT",
                "created_at": "2026-12-08T04:00:00Z",
                "content": "<USER_REQUEST>\nNormal request\n</USER_REQUEST>\n<USER_SETTINGS_CHANGE>\nThe user changed setting `Model Selection` from None to Gemini 4 Carbon (Medium). No need to comment.\n</USER_SETTINGS_CHANGE>"
            }).to_string(),
            serde_json::json!({
                "step_index": 1,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-08T04:00:05Z",
                "model": "gemini-4-hydrogen-high",
                "input_tokens": 1000,
                "cache_read_tokens": 9000,
                "output_tokens": 120
            }).to_string(),
        ]
        .join("\n");
        std::fs::write(&tp_bad, bad_lines).unwrap();
        let det_bad = parse_agy_transcript(&tp_bad, &test_pricing(), 1000).unwrap();
        assert!(det_bad.summary.is_route_mismatch);
        assert_eq!(det_bad.summary.mismatch_step_count, 1);
        assert!(!det_bad.summary.is_orchestrated_relay);
    }
}
