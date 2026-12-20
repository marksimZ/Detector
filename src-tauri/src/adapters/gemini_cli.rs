use crate::adapters::client_meta::concise_short_title;
use crate::adapters::diagnostics::enrich_steps_and_summary;
use crate::adapters::token_est::{clean_title, estimate_tokens, make_preview, parse_rfc3339_ms};
use crate::models::{
    AnatomyPreview, BlockCategory, ContextAnatomy, ContextBlock, HarnessKind, SessionDetail,
    SessionSummary, TurnStep,
};
use crate::pricing::PricingResolver;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

pub fn parse_gemini_cli_session(
    json_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
) -> Result<SessionDetail, String> {
    let raw = std::fs::read_to_string(json_path).map_err(|e| e.to_string())?;
    let root: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

    let session_id = root
        .get("sessionId")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            json_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "gemini-unknown".to_string())
        });

    let started_at = root
        .get("startTime")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let updated_at_ms = root
        .get("lastUpdated")
        .and_then(|v| v.as_str())
        .and_then(parse_rfc3339_ms)
        .unwrap_or(file_mtime_ms);

    let mut title = String::new();
    let mut current_model = String::new();
    let mut prev_model = String::new();
    let mut distinct_models: Vec<String> = Vec::new();
    let mut seen_models: HashSet<String> = HashSet::new();
    let mut model_switch_count: u32 = 0;

    let mut steps: Vec<TurnStep> = Vec::new();
    let mut blocks: Vec<ContextBlock> = Vec::new();

    let mut total_uncached: u64 = 0;
    let mut total_cached: u64 = 0;
    let mut total_output: u64 = 0;
    let mut total_reasoning: u64 = 0;
    let mut total_cost_usd: f64 = 0.0;
    let mut last_surface_tokens: u64 = 0;
    let mut last_cache_hit_pct: f64 = 0.0;
    let mut step_counter: i64 = 0;

    if let Some(messages) = root.get("messages").and_then(|v| v.as_array()) {
        for (idx, m) in messages.iter().enumerate() {
            let mtype = m.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let ts = m
                .get("timestamp")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let content_str = m
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            if mtype == "user" {
                if title.is_empty() && !content_str.trim().is_empty() {
                    title = concise_short_title(&content_str, 22);
                }
                if !content_str.trim().is_empty() {
                    blocks.push(ContextBlock {
                        block_id: format!("gem-{idx}-u"),
                        step_seq: step_counter,
                        category: BlockCategory::Messages,
                        role_label: "User".to_string(),
                        title: clean_title(&content_str, 56),
                        model: None,
                        timestamp: ts,
                        est_tokens: estimate_tokens(&content_str),
                        is_inferred: false,
                        evicted: false,
                        is_truncated: false,
                        content_preview: make_preview(&content_str, 220),
                        full_content: Some(content_str),
                    });
                }
            } else if mtype == "gemini" {
                let model = m
                    .get("model")
                    .and_then(|v| v.as_str())
                    .unwrap_or("gemini-2.5-pro")
                    .to_string();
                let is_switch = !prev_model.is_empty() && prev_model != model;
                if is_switch {
                    model_switch_count += 1;
                }
                if seen_models.insert(model.clone()) {
                    distinct_models.push(model.clone());
                }

                if let Some(tok) = m.get("tokens") {
                    let inp = tok.get("input").and_then(|v| v.as_u64()).unwrap_or(0);
                    let cached = tok.get("cached").and_then(|v| v.as_u64()).unwrap_or(0);
                    let out_t = tok.get("output").and_then(|v| v.as_u64()).unwrap_or(0);
                    let thoughts = tok.get("thoughts").and_then(|v| v.as_u64()).unwrap_or(0);
                    let surface = if inp >= cached { inp } else { inp + cached };
                    let uncached = surface.saturating_sub(cached);
                    let cost = pricing.compute_cost_usd(&model, uncached, cached, 0, out_t + thoughts);

                    total_uncached += uncached;
                    total_cached += cached;
                    total_output += out_t + thoughts;
                    total_reasoning += thoughts;
                    total_cost_usd += cost;
                    last_surface_tokens = surface;
                    last_cache_hit_pct = if surface > 0 {
                        (cached as f64 / surface as f64) * 100.0
                    } else {
                        0.0
                    };

                    step_counter += 1;
                    steps.push(TurnStep {
                        step_seq: step_counter,
                        timestamp: ts.clone(),
                        phase: "Gemini Turn".to_string(),
                        requested_model: model.clone(),
                        routed_model: model.clone(),
                        surface_tokens: surface,
                        uncached_input: uncached,
                        cached_input: cached,
                        cache_write: 0,
                        output_tokens: out_t + thoughts,
                        reasoning_tokens: thoughts,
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
                }

                prev_model = model.clone();
                current_model = model.clone();

                if let Some(thoughts_arr) = m.get("thoughts").and_then(|v| v.as_array()) {
                    let combined = serde_json::to_string_pretty(thoughts_arr).unwrap_or_default();
                    if !combined.trim().is_empty() && combined != "[]" {
                        blocks.push(ContextBlock {
                            block_id: format!("gem-{idx}-th"),
                            step_seq: step_counter,
                            category: BlockCategory::Thinking,
                            role_label: "Thinking".to_string(),
                            title: format!("Step {step_counter} Thoughts"),
                            model: Some(model.clone()),
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&combined),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&combined, 220),
                            full_content: Some(combined),
                        });
                    }
                }
                if let Some(tcalls) = m.get("toolCalls").and_then(|v| v.as_array()) {
                    for (ti, tc) in tcalls.iter().enumerate() {
                        let name = tc.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let args_s = serde_json::to_string_pretty(
                            tc.get("args").unwrap_or(&Value::Null),
                        )
                        .unwrap_or_default();
                        blocks.push(ContextBlock {
                            block_id: format!("gem-{idx}-tc-{ti}"),
                            step_seq: step_counter,
                            category: BlockCategory::Tools,
                            role_label: "Tool Call".to_string(),
                            title: name.to_string(),
                            model: Some(model.clone()),
                            timestamp: ts.clone(),
                            est_tokens: estimate_tokens(&args_s),
                            is_inferred: false,
                            evicted: false,
                            is_truncated: false,
                            content_preview: make_preview(&args_s, 220),
                            full_content: Some(args_s),
                        });
                        if let Some(res) = tc.get("result") {
                            let res_s = serde_json::to_string_pretty(res).unwrap_or_default();
                            if !res_s.trim().is_empty() {
                                blocks.push(ContextBlock {
                                    block_id: format!("gem-{idx}-tr-{ti}"),
                                    step_seq: step_counter,
                                    category: BlockCategory::ToolResults,
                                    role_label: "Tool Result".to_string(),
                                    title: format!("{name} Output"),
                                    model: None,
                                    timestamp: ts.clone(),
                                    est_tokens: estimate_tokens(&res_s),
                                    is_inferred: false,
                                    evicted: false,
                                    is_truncated: false,
                                    content_preview: make_preview(&res_s, 220),
                                    full_content: Some(res_s),
                                });
                            }
                        }
                    }
                }
                if !content_str.trim().is_empty() {
                    blocks.push(ContextBlock {
                        block_id: format!("gem-{idx}-asst"),
                        step_seq: step_counter,
                        category: BlockCategory::Messages,
                        role_label: "Gemini".to_string(),
                        title: clean_title(&content_str, 56),
                        model: Some(model.clone()),
                        timestamp: ts,
                        est_tokens: estimate_tokens(&content_str),
                        is_inferred: false,
                        evicted: false,
                        is_truncated: false,
                        content_preview: make_preview(&content_str, 220),
                        full_content: Some(content_str),
                    });
                }
            }
        }
    }

    if title.is_empty() {
        title = format!("Gemini CLI {}", &session_id[..session_id.len().min(8)]);
    }
    if current_model.is_empty() {
        current_model = "gemini-2.5-pro".to_string();
    }

    let context_window = pricing.resolve_context_window(&current_model, None);
    let fill_pct = if context_window > 0 {
        (last_surface_tokens as f64 / context_window as f64) * 100.0
    } else {
        0.0
    };
    let tot_in = (total_uncached + total_cached).max(1) as f64;
    let avg_cache_hit_pct = (total_cached as f64 / tot_in) * 100.0;

    let mut tools_tokens = 0u64;
    let mut tool_results_tokens = 0u64;
    let mut messages_tokens = 0u64;
    let mut thinking_tokens = 0u64;
    for b in &blocks {
        match b.category {
            BlockCategory::Tools => tools_tokens += b.est_tokens,
            BlockCategory::ToolResults => tool_results_tokens += b.est_tokens,
            BlockCategory::Messages => messages_tokens += b.est_tokens,
            BlockCategory::Thinking => thinking_tokens += b.est_tokens,
            BlockCategory::SystemBase => {}
        }
    }

    let selected_model = current_model.clone();
    let mut summary = SessionSummary {
        session_id: format!("gem:{session_id}"),
        harness: HarnessKind::Gem,
        title,
        cwd: "Gemini CLI Workspace".to_string(),
        current_model,
        current_phase: "CLI".to_string(),
        model_switch_count,
        distinct_models,
        compaction_count: 0,
        surface_tokens: last_surface_tokens,
        context_window,
        fill_pct,
        total_uncached_input: total_uncached,
        total_cached_input: total_cached,
        total_cache_write: 0,
        total_output,
        total_reasoning,
        last_cache_hit_pct,
        avg_cache_hit_pct,
        estimated_cost_usd: total_cost_usd,
        is_subagent: false,
        subagent_count: 0,
        started_at,
        updated_at_ms,
        last_activity_ms: updated_at_ms,
        is_archived: false,
        source_path: json_path.to_string_lossy().to_string(),
        breakdown_preview: AnatomyPreview {
            system_base_tokens: 0,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            is_inferred_base: false,
        },
        rate_limit: None,
        cache_cliff_count: 0,
        max_spike_tokens: 0,
        parent_session_id: None,
        child_session_ids: Vec::new(),
        tree_total_cost_usd: total_cost_usd,
        tree_total_tokens: total_uncached + total_cached + total_output,
        selected_model,
        is_route_mismatch: false,
        mismatch_step_count: 0,
        is_orchestrated: false,
        is_orchestrated_relay: false,
        orchestrated_step_count: 0,
        title_is_client_summary: false,
    };

    enrich_steps_and_summary(&mut steps, &mut summary);

    Ok(SessionDetail {
        summary,
        anatomy: ContextAnatomy {
            system_base_tokens: 0,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            active_surface_tokens: last_surface_tokens,
            context_window,
            is_inferred_base: false,
            base_note: "精确采集自 Gemini CLI (~/.gemini/tmp/*/chats/session-*.json)".to_string(),
        },
        steps,
        blocks,
    })
}
