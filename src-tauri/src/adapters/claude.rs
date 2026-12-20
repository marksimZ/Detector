use crate::adapters::client_meta::{concise_short_title, ClientMetadataCache};
use crate::adapters::diagnostics::enrich_steps_and_summary;
use crate::adapters::token_est::{clean_title, estimate_tokens, make_preview, parse_rfc3339_ms};
use crate::models::{
    AnatomyPreview, BlockCategory, ContextAnatomy, ContextBlock, HarnessKind, SessionDetail,
    SessionSummary, TurnStep,
};
use crate::pricing::PricingResolver;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

fn detect_claude_subagent_parent(path: &Path) -> Option<String> {
    // Subagent transcripts live under <proj>/<parent_uuid>/subagents/<agent>.jsonl
    let parent = path.parent()?;
    if parent.file_name()?.to_string_lossy() == "subagents" {
        let parent_uuid = parent.parent()?.file_name()?.to_string_lossy();
        if !parent_uuid.is_empty() {
            return Some(format!("clc:{parent_uuid}"));
        }
    }
    None
}

pub fn parse_claude_jsonl(
    jsonl_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
) -> Result<SessionDetail, String> {
    parse_claude_jsonl_with_meta(
        jsonl_path,
        pricing,
        file_mtime_ms,
        &ClientMetadataCache::default(),
    )
}

pub fn parse_claude_jsonl_with_meta(
    jsonl_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
    client_meta: &ClientMetadataCache,
) -> Result<SessionDetail, String> {
    let file = File::open(jsonl_path).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);

    let mut session_id = jsonl_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "claude-unknown".to_string());
    let parent_session_id = detect_claude_subagent_parent(jsonl_path);
    let is_subagent = parent_session_id.is_some();

    let mut cwd = String::new();
    let mut title = String::new();
    let mut ai_title = String::new();
    let mut started_at = String::new();
    let mut updated_at_ms = file_mtime_ms;

    let mut current_model = String::new();
    let mut prev_model = String::new();
    let mut distinct_models: Vec<String> = Vec::new();
    let mut seen_models: HashSet<String> = HashSet::new();
    let mut model_switch_count: u32 = 0;

    let mut steps: Vec<TurnStep> = Vec::new();
    let mut blocks: Vec<ContextBlock> = Vec::new();

    let mut total_uncached_input: u64 = 0;
    let mut total_cached_input: u64 = 0;
    let mut total_cache_write: u64 = 0;
    let mut total_output: u64 = 0;
    let mut total_reasoning: u64 = 0;
    let mut calc_cost_usd: f64 = 0.0;
    let mut reported_cost_usd: Option<f64> = None;

    let mut last_surface_tokens: u64 = 0;
    let mut last_cache_hit_pct: f64 = 0.0;
    let mut step_counter: i64 = 0;

    for (idx, line_res) in reader.lines().enumerate() {
        let line = match line_res {
            Ok(l) if !l.trim().is_empty() => l,
            _ => continue,
        };
        let obj: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if let Some(sid) = obj.get("sessionId").and_then(|v| v.as_str()) {
            if !is_subagent && !sid.is_empty() {
                session_id = sid.to_string();
            }
        }
        if cwd.is_empty() {
            if let Some(c) = obj.get("cwd").and_then(|v| v.as_str()) {
                cwd = c.to_string();
            }
        }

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
        match kind {
            "ai-title" => {
                if let Some(t) = obj.get("aiTitle").and_then(|v| v.as_str()) {
                    if !t.trim().is_empty() {
                        ai_title = make_preview(t.trim(), 26);
                    }
                }
            }
            "cost-state" => {
                if let Some(c) = obj.get("totalCostUSD").and_then(|v| v.as_f64()) {
                    if c > 0.0 {
                        reported_cost_usd = Some(c);
                    }
                }
            }
            "user" => {
                let is_meta = obj.get("isMeta").and_then(|v| v.as_bool()).unwrap_or(false);
                let msg = obj.get("message").unwrap_or(&Value::Null);
                let content = msg.get("content").unwrap_or(&Value::Null);
                if let Some(s) = content.as_str() {
                    if !s.trim().is_empty() {
                        if title.is_empty() && !is_meta && !s.trim_start().starts_with("<local-command") {
                            title = concise_short_title(s, 22);
                        }
                        blocks.push(ContextBlock {
                            block_id: format!("clc-{idx}-user"),
                            step_seq: step_counter,
                            category: BlockCategory::Messages,
                            role_label: "User".to_string(),
                            title: clean_title(s, 56),
                            model: None,
                            timestamp: ts,
                            est_tokens: estimate_tokens(s),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(s, 220),
                            full_content: Some(s.to_string()),
                        });
                    }
                } else if let Some(arr) = content.as_array() {
                    for (ci, item) in arr.iter().enumerate() {
                        let ctype = item.get("type").and_then(|v| v.as_str()).unwrap_or("text");
                        if ctype == "tool_result" {
                            let txt = item
                                .get("content")
                                .map(|v| {
                                    if let Some(s) = v.as_str() {
                                        s.to_string()
                                    } else {
                                        serde_json::to_string_pretty(v).unwrap_or_default()
                                    }
                                })
                                .unwrap_or_default();
                            if !txt.trim().is_empty() {
                                blocks.push(ContextBlock {
                                    block_id: format!("clc-{idx}-tr-{ci}"),
                                    step_seq: step_counter,
                                    category: BlockCategory::ToolResults,
                                    role_label: "Tool Result".to_string(),
                                    title: clean_title(&txt, 56),
                                    model: None,
                                    timestamp: ts.clone(),
                                    est_tokens: estimate_tokens(&txt),
                                    is_inferred: false,
                                    evicted: false,
                                    is_truncated: false,
                                    content_preview: make_preview(&txt, 220),
                                    full_content: Some(txt),
                                });
                            }
                        } else if let Some(txt) = item.get("text").and_then(|v| v.as_str()) {
                            if !txt.trim().is_empty() {
                                if title.is_empty() && !is_meta {
                                    title = concise_short_title(txt, 22);
                                }
                                blocks.push(ContextBlock {
                                    block_id: format!("clc-{idx}-u-{ci}"),
                                    step_seq: step_counter,
                                    category: BlockCategory::Messages,
                                    role_label: "User".to_string(),
                                    title: clean_title(txt, 56),
                                    model: None,
                                    timestamp: ts.clone(),
                                    est_tokens: estimate_tokens(txt),
                                    is_inferred: false,
                                    evicted: false,
                                    is_truncated: false,
                                    content_preview: make_preview(txt, 220),
                                    full_content: Some(txt.to_string()),
                                });
                            }
                        }
                    }
                }
            }
            "assistant" => {
                let msg = obj.get("message").unwrap_or(&Value::Null);
                let model = msg
                    .get("model")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let usage = msg.get("usage").unwrap_or(&Value::Null);
                let uncached = usage
                    .get("input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cached = usage
                    .get("cache_read_input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cache_write = usage
                    .get("cache_creation_input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let out_t = usage
                    .get("output_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let reas = usage
                    .get("output_tokens_details")
                    .and_then(|d| d.get("thinking_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);

                let surface = uncached + cached + cache_write;
                let is_synthetic = model == "<synthetic>" && surface == 0 && out_t == 0;

                if !is_synthetic && !model.is_empty() {
                    let is_switch = !prev_model.is_empty() && prev_model != model;
                    if is_switch {
                        model_switch_count += 1;
                    }
                    if seen_models.insert(model.clone()) {
                        distinct_models.push(model.clone());
                    }

                    let cost =
                        pricing.compute_cost_usd(&model, uncached, cached, cache_write, out_t);
                    total_uncached_input += uncached;
                    total_cached_input += cached;
                    total_cache_write += cache_write;
                    total_output += out_t;
                    total_reasoning += reas;
                    calc_cost_usd += cost;
                    last_surface_tokens = surface;
                    last_cache_hit_pct = if surface > 0 {
                        (cached as f64 / surface as f64) * 100.0
                    } else {
                        0.0
                    };

                    step_counter += 1;
                    let phase = obj
                        .get("perTurnEffort")
                        .and_then(|v| v.as_str())
                        .map(|e| format!("Claude ({e})"))
                        .unwrap_or_else(|| "Claude Turn".to_string());

                    let req_model = if client_meta.claude_default_model.is_empty() {
                        model.clone()
                    } else {
                        client_meta.claude_default_model.clone()
                    };
                    steps.push(TurnStep {
                        step_seq: step_counter,
                        timestamp: ts.clone(),
                        phase,
                        requested_model: req_model,
                        routed_model: model.clone(),
                        surface_tokens: surface,
                        uncached_input: uncached,
                        cached_input: cached,
                        cache_write,
                        output_tokens: out_t,
                        reasoning_tokens: reas,
                        cost_usd: cost,
                        is_compaction: false,
                        is_model_switch: is_switch,
                        prev_model: if is_switch {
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

                    prev_model = model.clone();
                    current_model = model.clone();
                }

                if let Some(arr) = msg.get("content").and_then(|v| v.as_array()) {
                    for (ci, item) in arr.iter().enumerate() {
                        let ctype = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        match ctype {
                            "thinking" => {
                                let txt = item.get("thinking").and_then(|v| v.as_str()).unwrap_or("");
                                if !txt.trim().is_empty() {
                                    blocks.push(ContextBlock {
                                        block_id: format!("clc-{idx}-th-{ci}"),
                                        step_seq: step_counter,
                                        category: BlockCategory::Thinking,
                                        role_label: "Thinking".to_string(),
                                        title: clean_title(txt, 56),
                                        model: Some(model.clone()),
                                        timestamp: ts.clone(),
                                        est_tokens: estimate_tokens(txt),
                                        is_inferred: false,
                                        evicted: false,
                                        is_truncated: false,
                                        content_preview: make_preview(txt, 220),
                                        full_content: Some(txt.to_string()),
                                    });
                                }
                            }
                            "tool_use" => {
                                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                                let inp = serde_json::to_string_pretty(
                                    item.get("input").unwrap_or(&Value::Null),
                                )
                                .unwrap_or_default();
                                blocks.push(ContextBlock {
                                    block_id: format!("clc-{idx}-tu-{ci}"),
                                    step_seq: step_counter,
                                    category: BlockCategory::Tools,
                                    role_label: "Tool Use".to_string(),
                                    title: name.to_string(),
                                    model: Some(model.clone()),
                                    timestamp: ts.clone(),
                                    est_tokens: estimate_tokens(&inp),
                                    is_inferred: false,
                                    evicted: false,
                                    is_truncated: false,
                                    content_preview: make_preview(&inp, 220),
                                    full_content: Some(inp),
                                });
                            }
                            "text" => {
                                let txt = item.get("text").and_then(|v| v.as_str()).unwrap_or("");
                                if !txt.trim().is_empty() {
                                    blocks.push(ContextBlock {
                                        block_id: format!("clc-{idx}-tx-{ci}"),
                                        step_seq: step_counter,
                                        category: BlockCategory::Messages,
                                        role_label: "Assistant".to_string(),
                                        title: clean_title(txt, 56),
                                        model: Some(model.clone()),
                                        timestamp: ts.clone(),
                                        est_tokens: estimate_tokens(txt),
                                        is_inferred: false,
                                        evicted: false,
                                        is_truncated: false,
                                        content_preview: make_preview(txt, 220),
                                        full_content: Some(txt.to_string()),
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let title_is_client_summary = !ai_title.is_empty();
    if title_is_client_summary {
        title = ai_title;
    } else if title.is_empty() {
        title = format!("Claude {}", &session_id[..session_id.len().min(8)]);
    }
    if cwd.is_empty() {
        cwd = "Claude Code Workspace".to_string();
    }
    if current_model.is_empty() {
        current_model = "claude-sonnet-4".to_string();
    }
    let selected_model = if client_meta.claude_default_model.is_empty() {
        current_model.clone()
    } else {
        client_meta.claude_default_model.clone()
    };

    let context_window = pricing.resolve_context_window(&current_model, None);
    let fill_pct = if context_window > 0 {
        (last_surface_tokens as f64 / context_window as f64) * 100.0
    } else {
        0.0
    };
    let total_in_den = (total_uncached_input + total_cached_input + total_cache_write).max(1) as f64;
    let avg_cache_hit_pct = (total_cached_input as f64 / total_in_den) * 100.0;
    let final_cost = reported_cost_usd.unwrap_or(calc_cost_usd);

    let mut sys_base = 0u64;
    let mut tools_tokens = 0u64;
    let mut tool_results_tokens = 0u64;
    let mut messages_tokens = 0u64;
    let mut thinking_tokens = 0u64;
    for b in &blocks {
        match b.category {
            BlockCategory::SystemBase => sys_base += b.est_tokens,
            BlockCategory::Tools => tools_tokens += b.est_tokens,
            BlockCategory::ToolResults => tool_results_tokens += b.est_tokens,
            BlockCategory::Messages => messages_tokens += b.est_tokens,
            BlockCategory::Thinking => thinking_tokens += b.est_tokens,
        }
    }

    let full_id = if is_subagent {
        let fname = jsonl_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(session_id);
        format!("clc:sub:{fname}")
    } else {
        format!("clc:{session_id}")
    };

    let mut summary = SessionSummary {
        session_id: full_id,
        harness: HarnessKind::Clc,
        title,
        cwd,
        current_model,
        current_phase: if is_subagent {
            "Subagent".to_string()
        } else {
            "Main".to_string()
        },
        model_switch_count,
        distinct_models,
        compaction_count: 0,
        surface_tokens: last_surface_tokens,
        context_window,
        fill_pct,
        total_uncached_input,
        total_cached_input,
        total_cache_write,
        total_output,
        total_reasoning,
        last_cache_hit_pct,
        avg_cache_hit_pct,
        estimated_cost_usd: final_cost,
        is_subagent,
        subagent_count: 0,
        started_at,
        updated_at_ms,
        last_activity_ms: updated_at_ms,
        is_archived: false,
        source_path: jsonl_path.to_string_lossy().to_string(),
        breakdown_preview: AnatomyPreview {
            system_base_tokens: sys_base,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            is_inferred_base: false,
        },
        rate_limit: None,
        cache_cliff_count: 0,
        max_spike_tokens: 0,
        parent_session_id,
        child_session_ids: Vec::new(),
        tree_total_cost_usd: final_cost,
        tree_total_tokens: total_uncached_input + total_cached_input + total_cache_write + total_output,
        selected_model,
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
            base_note: "精确采集自 Claude Code (~/.claude/projects/**/*.jsonl)".to_string(),
        },
        steps,
        blocks,
    })
}
