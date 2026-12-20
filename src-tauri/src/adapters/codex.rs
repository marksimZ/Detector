use crate::adapters::client_meta::{
    concise_short_title, strip_win_verbatim_prefix, ClientMetadataCache,
};
use crate::adapters::diagnostics::enrich_steps_and_summary;
use crate::adapters::token_est::{clean_title, estimate_tokens, make_preview, parse_rfc3339_ms};
use crate::models::{
    AnatomyPreview, BlockCategory, ContextAnatomy, ContextBlock, HarnessKind, RateLimitInfo,
    RateLimitWindow, SessionDetail, SessionSummary, TurnStep,
};
use crate::pricing::PricingResolver;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

fn is_codex_preamble(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("# AGENTS.md")
        || t.starts_with("<environment_context>")
        || t.starts_with("<cwd>")
        || t.starts_with("<permissions")
        || t.starts_with("<recommended_plugins>")
        || t.starts_with("<INSTRUCTIONS>")
        || t.starts_with("<subagent_notification>")
        || t.starts_with("<turn_aborted>")
}

pub(super) fn derive_rollout_unique_id(rollout_path: &Path) -> (String, bool) {
    let stem = rollout_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "codex-unknown".to_string());
    // Standard Codex rollout filenames: rollout-YYYY-MM-DDTHH-MM-SS-<uuid>[_<fork_uuid>]
    if stem.starts_with("rollout-") && stem.len() > 28 && stem.as_bytes().get(18) == Some(&b'T') {
        return (stem[28..].to_string(), true);
    }
    (stem, false)
}

pub fn parse_codex_rollout(
    rollout_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
) -> Result<SessionDetail, String> {
    parse_codex_rollout_with_meta(
        rollout_path,
        pricing,
        file_mtime_ms,
        &ClientMetadataCache::default(),
    )
}

pub fn parse_codex_rollout_with_meta(
    rollout_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
    client_meta: &ClientMetadataCache,
) -> Result<SessionDetail, String> {
    let file = File::open(rollout_path).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);

    let (mut session_id, has_unique_rollout_stem) = derive_rollout_unique_id(rollout_path);
    let mut cwd = String::new();
    let mut title = String::new();
    let mut fallback_title = String::new();
    let mut started_at = String::new();
    let mut updated_at_ms = file_mtime_ms;

    let mut current_model = String::new();
    let mut selected_model = client_meta.codex_default_model.clone();
    let mut prev_model = String::new();
    let mut current_effort = String::new();
    let mut reported_ctx_window: Option<u64> = None;
    let mut distinct_models: Vec<String> = Vec::new();
    let mut seen_models: HashSet<String> = HashSet::new();
    let mut model_switch_count: u32 = 0;
    let mut compaction_count: u32 = 0;
    let mut pending_model_switch = false;

    let mut steps: Vec<TurnStep> = Vec::new();
    let mut blocks: Vec<ContextBlock> = Vec::new();

    // Codex total_token_usage tracks cumulative totals across the rollout
    let mut tot_input_including_cached: u64 = 0;
    let mut tot_cached: u64 = 0;
    let mut tot_cache_write: u64 = 0;
    let mut tot_output: u64 = 0;
    let mut tot_reasoning: u64 = 0;

    let mut last_surface_tokens: u64 = 0;
    let mut last_cache_hit_pct: f64 = 0.0;
    let mut total_cost_usd: f64 = 0.0;
    let mut step_counter: i64 = 0;
    let mut latest_rate_limit: Option<RateLimitInfo> = None;
    let mut is_subagent = false;
    let mut parent_session_id: Option<String> = None;

    for (idx, line_res) in reader.lines().enumerate() {
        let line = match line_res {
            Ok(l) if !l.trim().is_empty() => l,
            _ => continue,
        };
        let obj: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let ts = obj
            .get("timestamp")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if started_at.is_empty() && !ts.is_empty() {
            started_at = ts.clone();
        }
        if let Some(ms) = parse_rfc3339_ms(&ts) {
            if ms > updated_at_ms {
                updated_at_ms = ms;
            }
        }
        let kind = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let payload = obj.get("payload").unwrap_or(&Value::Null);

        match kind {
            "session_meta" => {
                if !has_unique_rollout_stem {
                    if let Some(id) = payload
                        .get("session_id")
                        .or_else(|| payload.get("id"))
                        .and_then(|v| v.as_str())
                    {
                        session_id = id.to_string();
                    }
                }
                if let Some(c) = payload.get("cwd").and_then(|v| v.as_str()) {
                    cwd = strip_win_verbatim_prefix(c);
                }
                if let Some(cw) = payload.get("context_window").and_then(|v| v.as_u64()) {
                    reported_ctx_window = Some(cw);
                }
                if let Some(tsrc) = payload.get("thread_source") {
                    if let Some(s) = tsrc.as_str() {
                        if s != "user" {
                            is_subagent = true;
                        }
                    } else if let Some(obj_src) = tsrc.as_object() {
                        if let Some(sub) = obj_src.get("subagent").or_else(|| Some(tsrc)) {
                            is_subagent = true;
                            if let Some(pid) = sub
                                .get("parent_thread_id")
                                .or_else(|| obj_src.get("parent_thread_id"))
                                .and_then(|v| v.as_str())
                            {
                                parent_session_id = Some(format!("cdx:{pid}"));
                            }
                        }
                    }
                }
                if let Some(bi) = payload.get("base_instructions") {
                    let text = if let Some(s) = bi.as_str() {
                        s.to_string()
                    } else if let Some(t) = bi.get("text").and_then(|x| x.as_str()) {
                        t.to_string()
                    } else {
                        serde_json::to_string_pretty(bi).unwrap_or_default()
                    };
                    if !text.trim().is_empty() {
                        blocks.push(ContextBlock {
                            block_id: format!("cdx-{idx}-base"),
                            step_seq: idx as i64,
                            category: BlockCategory::SystemBase,
                            role_label: "Base Instructions".to_string(),
                            title: "Codex System Base Instructions".to_string(),
                            model: None,
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&text),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&text, 220),
                            full_content: Some(text),
                        });
                    }
                }
            }
            "turn_context" => {
                if let Some(c) = payload.get("cwd").and_then(|v| v.as_str()) {
                    if !c.is_empty() {
                        cwd = strip_win_verbatim_prefix(c);
                    }
                }
                if let Some(eff) = payload.get("effort").and_then(|v| v.as_str()) {
                    current_effort = eff.to_string();
                }
                if let Some(m) = payload.get("model").and_then(|v| v.as_str()) {
                    if !current_model.is_empty() && current_model != m {
                        prev_model = current_model.clone();
                        model_switch_count += 1;
                        pending_model_switch = true;
                    }
                    current_model = m.to_string();
                    if seen_models.insert(m.to_string()) {
                        distinct_models.push(m.to_string());
                    }
                }
            }
            "event_msg" => {
                let pt = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match pt {
                    "thread_settings_applied" => {
                        if let Some(m) = payload
                            .get("thread_settings")
                            .and_then(|s| s.get("model"))
                            .and_then(|v| v.as_str())
                        {
                            if !current_model.is_empty() && current_model != m {
                                prev_model = current_model.clone();
                                model_switch_count += 1;
                                pending_model_switch = true;
                            }
                            selected_model = m.to_string();
                            current_model = m.to_string();
                            if seen_models.insert(m.to_string()) {
                                distinct_models.push(m.to_string());
                            }
                        }
                    }
                    "task_started" => {
                        if let Some(cw) = payload
                            .get("model_context_window")
                            .and_then(|v| v.as_u64())
                        {
                            reported_ctx_window = Some(cw);
                        }
                    }
                    "token_count" => {
                        if let Some(rl) = payload.get("rate_limits") {
                            let parse_win = |w: Option<&Value>| -> Option<RateLimitWindow> {
                                let obj_w = w?.as_object()?;
                                Some(RateLimitWindow {
                                    used_pct: obj_w
                                        .get("used_percent")
                                        .and_then(|v| v.as_f64())
                                        .unwrap_or(0.0),
                                    window_minutes: obj_w
                                        .get("window_minutes")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0),
                                    resets_at_sec: obj_w
                                        .get("resets_at")
                                        .and_then(|v| v.as_i64())
                                        .unwrap_or(0),
                                })
                            };
                            let primary = parse_win(rl.get("primary"));
                            let secondary = parse_win(rl.get("secondary"));
                            let plan_type = rl
                                .get("plan_type")
                                .and_then(|v| v.as_str())
                                .map(String::from);
                            if primary.is_some() || secondary.is_some() {
                                latest_rate_limit = Some(RateLimitInfo {
                                    plan_type,
                                    primary,
                                    secondary,
                                });
                            }
                        }
                        if let Some(info) = payload.get("info") {
                            if let Some(cw) = info
                                .get("model_context_window")
                                .and_then(|v| v.as_u64())
                            {
                                reported_ctx_window = Some(cw);
                            }
                            if let Some(tot) = info.get("total_token_usage") {
                                tot_input_including_cached =
                                    tot.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                                tot_cached = tot
                                    .get("cached_input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                tot_cache_write = tot
                                    .get("cache_write_input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                tot_output = tot
                                    .get("output_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                tot_reasoning = tot
                                    .get("reasoning_output_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                            }
                            if let Some(last) = info.get("last_token_usage") {
                                // OpenAI Responses API: input_tokens ALREADY includes cached_input_tokens
                                let surface = last
                                    .get("input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let cached = last
                                    .get("cached_input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let cw = last
                                    .get("cache_write_input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let uncached = surface.saturating_sub(cached);
                                let out_t = last
                                    .get("output_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let reas = last
                                    .get("reasoning_output_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);

                                let cost = pricing.compute_cost_usd(
                                    &current_model,
                                    uncached,
                                    cached,
                                    cw,
                                    out_t,
                                );
                                total_cost_usd += cost;
                                last_surface_tokens = surface;
                                last_cache_hit_pct = if surface > 0 {
                                    (cached as f64 / surface as f64) * 100.0
                                } else {
                                    0.0
                                };

                                step_counter += 1;
                                let phase = if current_effort.is_empty() {
                                    "Agent Turn".to_string()
                                } else {
                                    format!("Turn ({current_effort})")
                                };
                                let req_model = if selected_model.is_empty() {
                                    current_model.clone()
                                } else {
                                    selected_model.clone()
                                };
                                steps.push(TurnStep {
                                    step_seq: step_counter,
                                    timestamp: ts.clone(),
                                    phase,
                                    requested_model: req_model,
                                    routed_model: current_model.clone(),
                                    surface_tokens: surface,
                                    uncached_input: uncached,
                                    cached_input: cached,
                                    cache_write: cw,
                                    output_tokens: out_t,
                                    reasoning_tokens: reas,
                                    cost_usd: cost,
                                    is_compaction: false,
                                    is_model_switch: pending_model_switch,
                                    prev_model: if pending_model_switch {
                                        Some(prev_model.clone())
                                    } else {
                                        None
                                    },
                                    subagent_launched: None,
                                    latency_ms: 0,
                                    note: None,
                                    delta_surface_tokens: 0,
                                    cache_hit_pct: 0.0,
                                    is_cache_cliff: false,
                                    is_context_spike: false,
                                    is_route_mismatch: false,
                                    is_orchestrated_relay: false,
                                });
                                pending_model_switch = false;
                            }
                        }
                    }
                    _ => {}
                }
            }
            "response_item" => {
                let pt = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match pt {
                    "message" => {
                        let role = payload.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                        let mut combined = String::new();
                        if let Some(arr) = payload.get("content").and_then(|v| v.as_array()) {
                            for item in arr {
                                if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                                    if !combined.is_empty() {
                                        combined.push('\n');
                                    }
                                    combined.push_str(t);
                                }
                            }
                        }
                        if combined.trim().is_empty() {
                            continue;
                        }
                        let category = if role == "developer" || role == "system" {
                            BlockCategory::SystemBase
                        } else {
                            BlockCategory::Messages
                        };
                        if role == "user" && title.is_empty() {
                            if !is_codex_preamble(&combined) {
                                title = concise_short_title(&combined, 22);
                            } else if fallback_title.is_empty() {
                                let stripped = combined.replace("<environment_context>", "");
                                fallback_title = concise_short_title(&stripped, 22);
                            }
                        }
                        blocks.push(ContextBlock {
                            block_id: format!("cdx-{idx}-msg"),
                            step_seq: step_counter,
                            category,
                            role_label: format!("Message ({role})"),
                            title: clean_title(&combined, 56),
                            model: if role == "assistant" && !current_model.is_empty() {
                                Some(current_model.clone())
                            } else {
                                None
                            },
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&combined),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&combined, 220),
                            full_content: Some(combined),
                        });
                    }
                    "reasoning" => {
                        let mut text = String::new();
                        if let Some(arr) = payload.get("summary").and_then(|v| v.as_array()) {
                            for s in arr {
                                if let Some(t) = s.get("text").and_then(|v| v.as_str()) {
                                    text.push_str(t);
                                    text.push('\n');
                                }
                            }
                        }
                        if text.trim().is_empty() {
                            text = "[Encrypted reasoning tokens]".to_string();
                        }
                        blocks.push(ContextBlock {
                            block_id: format!("cdx-{idx}-reas"),
                            step_seq: step_counter,
                            category: BlockCategory::Thinking,
                            role_label: "Reasoning".to_string(),
                            title: clean_title(&text, 56),
                            model: Some(current_model.clone()),
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&text),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&text, 220),
                            full_content: Some(text),
                        });
                    }
                    "function_call" | "custom_tool_call" => {
                        let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let raw_args = payload
                            .get("arguments")
                            .or_else(|| payload.get("input"))
                            .map(|v| {
                                if let Some(s) = v.as_str() {
                                    s.to_string()
                                } else {
                                    serde_json::to_string_pretty(v).unwrap_or_default()
                                }
                            })
                            .unwrap_or_default();
                        blocks.push(ContextBlock {
                            block_id: format!("cdx-{idx}-call"),
                            step_seq: step_counter,
                            category: BlockCategory::Tools,
                            role_label: "Tool Call".to_string(),
                            title: name.to_string(),
                            model: Some(current_model.clone()),
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&raw_args),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&raw_args, 220),
                            full_content: Some(raw_args),
                        });
                    }
                    "function_call_output" | "custom_tool_call_output" => {
                        let out_str = payload
                            .get("output")
                            .map(|v| {
                                if let Some(s) = v.as_str() {
                                    s.to_string()
                                } else {
                                    serde_json::to_string_pretty(v).unwrap_or_default()
                                }
                            })
                            .unwrap_or_default();
                        blocks.push(ContextBlock {
                            block_id: format!("cdx-{idx}-out"),
                            step_seq: step_counter,
                            category: BlockCategory::ToolResults,
                            role_label: "Tool Output".to_string(),
                            title: clean_title(&out_str, 56),
                            model: None,
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&out_str),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&out_str, 220),
                            full_content: Some(out_str),
                        });
                    }
                    _ => {}
                }
            }
            "compacted" => {
                compaction_count += 1;
                for b in &mut blocks {
                    if b.category != BlockCategory::SystemBase {
                        b.evicted = true;
                    }
                }
                let msg = payload
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Context compacted");
                step_counter += 1;
                steps.push(TurnStep {
                    step_seq: step_counter,
                    timestamp: ts.clone(),
                    phase: "Compaction".to_string(),
                    requested_model: current_model.clone(),
                    routed_model: current_model.clone(),
                    surface_tokens: last_surface_tokens,
                    uncached_input: 0,
                    cached_input: 0,
                    cache_write: 0,
                    output_tokens: 0,
                    reasoning_tokens: 0,
                    cost_usd: 0.0,
                    is_compaction: true,
                    is_model_switch: false,
                    prev_model: None,
                    subagent_launched: None,
                    latency_ms: 0,
                    note: Some(make_preview(msg, 120)),
                    delta_surface_tokens: 0,
                    cache_hit_pct: 0.0,
                    is_cache_cliff: false,
                    is_context_spike: false,
                    is_route_mismatch: false,
                    is_orchestrated_relay: false,
                });
                blocks.push(ContextBlock {
                    block_id: format!("cdx-{idx}-cmp"),
                    step_seq: step_counter,
                    category: BlockCategory::Messages,
                    role_label: "Compacted Summary".to_string(),
                    title: format!("Compaction Window #{compaction_count}"),
                    model: None,
                    timestamp: ts.clone(),
                    est_tokens: estimate_tokens(msg),
                    is_inferred: false,
                    evicted: false,
                    is_truncated: false,
                    content_preview: make_preview(msg, 220),
                    full_content: Some(msg.to_string()),
                });
            }
            _ => {}
        }
    }

    // Check official Codex thread_name / state_5.sqlite using base thread UUID
    let base_thread_id = session_id.split('_').next().unwrap_or(&session_id);
    let mut title_is_client_summary = false;
    let mut is_archived = false;
    let mut last_activity_ms = updated_at_ms;
    if let Some(meta) = client_meta.codex_threads.get(base_thread_id) {
        is_archived = meta.deleted;
        is_subagent |= meta.is_subagent;
        if cwd.is_empty() && !meta.cwd.is_empty() {
            cwd = meta.cwd.clone();
        }
        last_activity_ms = updated_at_ms.max(meta.last_viewed_ms);
        if !meta.title.trim().is_empty() {
            title = make_preview(meta.title.trim(), 26);
            title_is_client_summary = true;
        } else if meta.thread_source == "guardian_review" {
            title = "Guardian 权限审查".to_string();
            title_is_client_summary = true;
            is_subagent = true;
        }
    }
    if !title_is_client_summary && is_subagent && title.contains("Codex agent history") {
        title = "Guardian 权限审查".to_string();
        title_is_client_summary = true;
    }

    if title.is_empty() {
        title = if !fallback_title.is_empty() {
            fallback_title
        } else {
            format!("Codex {}", &session_id[..session_id.len().min(8)])
        };
    }
    if cwd.is_empty() {
        cwd = "Codex Workspace".to_string();
    }
    if current_model.is_empty() {
        current_model = "gpt-5.5".to_string();
    }
    let final_selected_model = if selected_model.is_empty() {
        current_model.clone()
    } else {
        selected_model
    };

    let context_window = pricing.resolve_context_window(&current_model, reported_ctx_window);
    let fill_pct = if context_window > 0 {
        (last_surface_tokens as f64 / context_window as f64) * 100.0
    } else {
        0.0
    };

    let total_uncached_input = tot_input_including_cached.saturating_sub(tot_cached);
    let total_in_den = tot_input_including_cached.max(1) as f64;
    let avg_cache_hit_pct = (tot_cached as f64 / total_in_den) * 100.0;

    let mut sys_base = 0u64;
    let mut tools_tokens = 0u64;
    let mut tool_results_tokens = 0u64;
    let mut messages_tokens = 0u64;
    let mut thinking_tokens = 0u64;
    for b in &blocks {
        if b.evicted {
            continue;
        }
        match b.category {
            BlockCategory::SystemBase => sys_base += b.est_tokens,
            BlockCategory::Tools => tools_tokens += b.est_tokens,
            BlockCategory::ToolResults => tool_results_tokens += b.est_tokens,
            BlockCategory::Messages => messages_tokens += b.est_tokens,
            BlockCategory::Thinking => thinking_tokens += b.est_tokens,
        }
    }

    let mut summary = SessionSummary {
        session_id: format!("cdx:{session_id}"),
        harness: HarnessKind::Cdx,
        title,
        cwd,
        current_model,
        current_phase: if current_effort.is_empty() {
            "Default".to_string()
        } else {
            current_effort
        },
        model_switch_count,
        distinct_models,
        compaction_count,
        surface_tokens: last_surface_tokens,
        context_window,
        fill_pct,
        total_uncached_input,
        total_cached_input: tot_cached,
        total_cache_write: tot_cache_write,
        total_output: tot_output,
        total_reasoning: tot_reasoning,
        last_cache_hit_pct,
        avg_cache_hit_pct,
        estimated_cost_usd: total_cost_usd,
        is_subagent,
        subagent_count: 0,
        started_at,
        updated_at_ms,
        last_activity_ms,
        is_archived,
        source_path: rollout_path.to_string_lossy().to_string(),
        breakdown_preview: AnatomyPreview {
            system_base_tokens: sys_base,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            is_inferred_base: false,
        },
        rate_limit: latest_rate_limit,
        cache_cliff_count: 0,
        max_spike_tokens: 0,
        parent_session_id,
        child_session_ids: Vec::new(),
        tree_total_cost_usd: total_cost_usd,
        tree_total_tokens: total_uncached_input + tot_cached + tot_output,
        selected_model: final_selected_model,
        is_route_mismatch: false,
        mismatch_step_count: 0,
        is_orchestrated: is_subagent,
        is_orchestrated_relay: false,
        orchestrated_step_count: 0,
        title_is_client_summary,
    };

    enrich_steps_and_summary(&mut steps, &mut summary);

    Ok(SessionDetail {
        summary,
        anatomy: ContextAnatomy {
            system_base_tokens: sys_base,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            active_surface_tokens: last_surface_tokens,
            context_window,
            is_inferred_base: false,
            base_note: "精确采集自 Codex rollout-*.jsonl (token_count + base_instructions + developer messages)".to_string(),
        },
        steps,
        blocks,
    })
}
