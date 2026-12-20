use crate::adapters::client_meta::{concise_short_title, ClientMetadataCache};
use crate::adapters::diagnostics::enrich_steps_and_summary;
use crate::adapters::token_est::{clean_title, estimate_tokens, make_preview};
use crate::models::{
    AnatomyPreview, BlockCategory, ContextAnatomy, ContextBlock, HarnessKind, SessionDetail,
    SessionSummary, TurnStep,
};
use crate::pricing::PricingResolver;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub fn parse_dsh_projcache(
    projcache_path: &Path,
    dsh_root: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
    decode_zstd_blocks: bool,
) -> Result<SessionDetail, String> {
    parse_dsh_projcache_with_meta(
        projcache_path,
        dsh_root,
        pricing,
        file_mtime_ms,
        decode_zstd_blocks,
        &ClientMetadataCache::default(),
    )
}

pub fn parse_dsh_projcache_with_meta(
    projcache_path: &Path,
    dsh_root: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
    decode_zstd_blocks: bool,
    client_meta: &ClientMetadataCache,
) -> Result<SessionDetail, String> {
    let raw = std::fs::read_to_string(projcache_path).map_err(|e| e.to_string())?;
    let root: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

    let raw_session_id = projcache_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "unknown-dsh".to_string());

    let record = root.get("record").unwrap_or(&Value::Null);
    let identity = record.get("identity").unwrap_or(&Value::Null);
    let rows = record.get("rows").unwrap_or(&Value::Null);

    let created_ms = identity
        .get("createdAt")
        .and_then(|v| v.as_i64())
        .unwrap_or(file_mtime_ms);
    let started_at = chrono::DateTime::from_timestamp_millis(created_ms)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default();

    let last_msg_ms = rows
        .get("timeContext")
        .and_then(|t| t.get("val"))
        .and_then(|v| v.get("lastMessageTime"))
        .and_then(|v| v.as_i64())
        .unwrap_or(file_mtime_ms);
    let updated_at_ms = last_msg_ms.max(file_mtime_ms);

    let cwd = rows
        .get("workingDirectory")
        .and_then(|w| w.get("val"))
        .and_then(|v| v.as_str())
        .or_else(|| identity.get("cwd").and_then(|v| v.as_str()))
        .unwrap_or("DSH Workspace")
        .to_string();

    let title_raw = rows
        .get("title")
        .and_then(|t| t.get("val"))
        .and_then(|v| v.as_str())
        .unwrap_or("DSH Session");
    let title = concise_short_title(title_raw, 22);

    let model_sel_val = rows
        .get("modelSelection")
        .and_then(|m| m.get("val"))
        .unwrap_or(&Value::Null);
    let model_val = model_sel_val
        .get("lastUsed")
        .unwrap_or(&Value::Null);
    let raw_current_model = model_val
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("deepseek-flash");
    let current_model = client_meta.resolve_dsh_model(raw_current_model);
    let pending_model = model_sel_val
        .get("pending")
        .and_then(|p| p.get("model"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let raw_selected_model = if !pending_model.is_empty() {
        pending_model
    } else if !client_meta.dsh_default_model.is_empty() {
        client_meta.dsh_default_model.as_str()
    } else {
        raw_current_model
    };
    let selected_model = client_meta.resolve_dsh_model(raw_selected_model);
    let effort = model_val
        .get("reasoningEffort")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let subagent_identity = rows
        .get("subagent")
        .and_then(|s| s.get("val"))
        .and_then(|v| v.get("identity"));
    let is_subagent = subagent_identity
        .map(|i| !i.is_null())
        .unwrap_or(false);
    let subagent_label = subagent_identity
        .and_then(|i| i.get("label"))
        .and_then(|l| l.as_str())
        .unwrap_or("");
    let title_is_client_summary = is_subagent && !subagent_label.trim().is_empty();
    let title = if title_is_client_summary {
        make_preview(subagent_label.trim(), 24)
    } else {
        title
    };

    let mut child_session_ids: Vec<String> = Vec::new();
    if let Some(vals) = rows
        .get("subagentCatalog")
        .and_then(|c| c.get("val"))
        .and_then(|v| v.get("head"))
        .and_then(|h| h.get("values"))
        .and_then(|a| a.as_array())
    {
        for item in vals {
            if let Some(cid) = item.get("childId").and_then(|v| v.as_str()) {
                if !cid.is_empty() {
                    child_session_ids.push(format!("dsh:{cid}"));
                }
            }
        }
    }

    // Context pressure
    let cp = rows
        .get("contextPressure")
        .and_then(|c| c.get("val"))
        .unwrap_or(&Value::Null);
    let surface_tokens = cp
        .get("surfaceTokens")
        .and_then(|v| v.as_u64())
        .filter(|&x| x > 0)
        .or_else(|| cp.get("pressureTokens").and_then(|v| v.as_u64()))
        .unwrap_or(0);
    let reported_ctx = cp.get("contextWindow").and_then(|v| v.as_u64());
    let context_window = pricing.resolve_context_window(&current_model, reported_ctx);
    let fill_pct = if context_window > 0 {
        (surface_tokens as f64 / context_window as f64) * 100.0
    } else {
        0.0
    };

    // Context breakdown
    let bd = rows
        .get("contextBreakdown")
        .and_then(|c| c.get("val"))
        .and_then(|v| v.get("breakdown"))
        .unwrap_or(&Value::Null);
    let system_base_tokens = bd.get("systemTokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let tools_tokens = bd.get("toolsTokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let message_tokens = bd
        .get("messageTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    // Token usage totals
    let tu = rows
        .get("tokenUsage")
        .and_then(|t| t.get("val"))
        .unwrap_or(&Value::Null);
    let totals = tu.get("totals").unwrap_or(&Value::Null);
    let total_uncached_input = totals
        .get("uncachedInputTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let total_cached_input = totals
        .get("cacheReadTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let total_cache_write = totals
        .get("cacheWriteTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let total_output = totals
        .get("outputTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let last_buckets = tu
        .get("last")
        .and_then(|l| l.get("buckets"))
        .unwrap_or(&Value::Null);
    let last_uncached = last_buckets
        .get("uncachedInputTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let last_cached = last_buckets
        .get("cacheReadTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let last_cw = last_buckets
        .get("cacheWriteTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let last_out = last_buckets
        .get("outputTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let last_in_sum = last_uncached + last_cached;
    let last_cache_hit_pct = if last_in_sum > 0 {
        (last_cached as f64 / last_in_sum as f64) * 100.0
    } else {
        0.0
    };
    let tot_in_sum = (total_uncached_input + total_cached_input).max(1) as f64;
    let avg_cache_hit_pct = (total_cached_input as f64 / tot_in_sum) * 100.0;
    let estimated_cost_usd = pricing.compute_cost_usd(
        &current_model,
        total_uncached_input,
        total_cached_input,
        total_cache_write,
        total_output,
    );

    let mut steps: Vec<TurnStep> = Vec::new();
    let mut blocks: Vec<ContextBlock> = Vec::new();
    let mut distinct_models = vec![current_model.clone()];
    let mut model_switch_count = 0u32;
    let mut compaction_count = 0u32;

    if decode_zstd_blocks {
        if let Some(zstd_path) = find_dsh_zstd_file(dsh_root, &raw_session_id) {
            if let Ok((mut parsed_steps, mut parsed_blocks, models, switches, compactions)) =
                parse_dsh_zstd_stream(&zstd_path, pricing, &current_model)
            {
                if !parsed_steps.is_empty() {
                    for step in &mut parsed_steps {
                        step.requested_model = client_meta.resolve_dsh_model(&step.requested_model);
                        step.routed_model = client_meta.resolve_dsh_model(&step.routed_model);
                    }
                    steps = parsed_steps;
                }
                if !parsed_blocks.is_empty() {
                    for block in &mut parsed_blocks {
                        if let Some(m) = block.model.as_mut() {
                            *m = client_meta.resolve_dsh_model(m);
                        }
                    }
                    blocks = parsed_blocks;
                }
                if !models.is_empty() {
                    let mut seen = HashSet::new();
                    let mut resolved_models = Vec::new();
                    for m in models {
                        let resolved = client_meta.resolve_dsh_model(&m);
                        if seen.insert(resolved.clone()) {
                            resolved_models.push(resolved);
                        }
                    }
                    distinct_models = resolved_models;
                }
                model_switch_count = switches;
                compaction_count = compactions;
            }
        }
    }

    if steps.is_empty() && (total_uncached_input > 0 || total_cached_input > 0 || total_output > 0)
    {
        let last_step_seq = tu
            .get("last")
            .and_then(|l| l.get("step"))
            .and_then(|v| v.as_i64())
            .unwrap_or(1);
        steps.push(TurnStep {
            step_seq: last_step_seq,
            timestamp: chrono::DateTime::from_timestamp_millis(updated_at_ms)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default(),
            phase: if effort.is_empty() {
                "DSH Run".to_string()
            } else {
                effort.clone()
            },
            requested_model: selected_model.clone(),
            routed_model: current_model.clone(),
            surface_tokens,
            uncached_input: last_uncached,
            cached_input: last_cached,
            cache_write: last_cw,
            output_tokens: last_out,
            reasoning_tokens: 0,
            cost_usd: estimated_cost_usd,
            is_compaction: false,
            is_model_switch: false,
            prev_model: None,
            subagent_launched: None,
            latency_ms: 0,
            note: Some("Aggregated from session_projcache".to_string()),
            delta_surface_tokens: 0,
            cache_hit_pct: 0.0,
            is_cache_cliff: false,
            is_context_spike: false,
            is_route_mismatch: false,
            is_orchestrated_relay: false,
        });
    }

    if blocks.is_empty() {
        // Provide turnOutline previews if zstd wasn't decoded or had no blocks
        if let Some(turns) = rows
            .get("turnOutline")
            .and_then(|t| t.get("val"))
            .and_then(|v| v.get("turns"))
            .and_then(|v| v.as_array())
        {
            for (i, t) in turns.iter().enumerate() {
                let prompt = t.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                let resp = t.get("response").and_then(|v| v.as_str()).unwrap_or("");
                if !prompt.is_empty() {
                    blocks.push(ContextBlock {
                        block_id: format!("dsh-turn-{i}-u"),
                        step_seq: (i as i64) + 1,
                        category: BlockCategory::Messages,
                        role_label: "User Turn".to_string(),
                        title: clean_title(prompt, 56),
                        model: None,
                        timestamp: started_at.clone(),
                        est_tokens: estimate_tokens(prompt),
                        is_inferred: false,
                        evicted: false,
                        is_truncated: false,
                        content_preview: make_preview(prompt, 220),
                        full_content: Some(prompt.to_string()),
                    });
                }
                if !resp.is_empty() {
                    blocks.push(ContextBlock {
                        block_id: format!("dsh-turn-{i}-a"),
                        step_seq: (i as i64) + 1,
                        category: BlockCategory::Messages,
                        role_label: "Assistant Summary".to_string(),
                        title: clean_title(resp, 56),
                        model: Some(current_model.clone()),
                        timestamp: started_at.clone(),
                        est_tokens: estimate_tokens(resp),
                        is_inferred: false,
                        evicted: false,
                        is_truncated: false,
                        content_preview: make_preview(resp, 220),
                        full_content: Some(resp.to_string()),
                    });
                }
            }
        }
    }

    let subagent_count = child_session_ids.len() as u32;
    let mut summary = SessionSummary {
        session_id: format!("dsh:{raw_session_id}"),
        harness: HarnessKind::Dsh,
        title,
        cwd,
        current_model,
        current_phase: if effort.is_empty() {
            "Standard".to_string()
        } else {
            effort
        },
        model_switch_count,
        distinct_models,
        compaction_count,
        surface_tokens,
        context_window,
        fill_pct,
        total_uncached_input,
        total_cached_input,
        total_cache_write,
        total_output,
        total_reasoning: 0,
        last_cache_hit_pct,
        avg_cache_hit_pct,
        estimated_cost_usd,
        is_subagent,
        subagent_count,
        started_at,
        updated_at_ms,
        last_activity_ms: updated_at_ms,
        is_archived: false,
        source_path: projcache_path.to_string_lossy().to_string(),
        breakdown_preview: AnatomyPreview {
            system_base_tokens,
            tools_tokens,
            tool_results_tokens: 0,
            messages_tokens: message_tokens,
            thinking_tokens: 0,
            is_inferred_base: false,
        },
        rate_limit: None,
        cache_cliff_count: 0,
        max_spike_tokens: 0,
        parent_session_id: None,
        child_session_ids,
        tree_total_cost_usd: estimated_cost_usd,
        tree_total_tokens: total_uncached_input + total_cached_input + total_output,
        selected_model,
        is_route_mismatch: false,
        mismatch_step_count: 0,
        is_orchestrated: is_subagent || subagent_count > 0,
        is_orchestrated_relay: false,
        orchestrated_step_count: 0,
        title_is_client_summary,
    };

    enrich_steps_and_summary(&mut steps, &mut summary);

    Ok(SessionDetail {
        summary,
        anatomy: ContextAnatomy {
            system_base_tokens,
            tools_tokens,
            tool_results_tokens: 0,
            messages_tokens: message_tokens,
            thinking_tokens: 0,
            active_surface_tokens: surface_tokens,
            context_window,
            is_inferred_base: false,
            base_note: "精确采集自 DSH session_projcache (contextBreakdown + contextPressure) 与 session.v4.jsonl.zstd".to_string(),
        },
        steps,
        blocks,
    })
}

fn find_dsh_zstd_file(dsh_root: &Path, session_id: &str) -> Option<PathBuf> {
    let sessions_dir = dsh_root.join("sessions");
    if !sessions_dir.exists() {
        return None;
    }
    for entry in WalkDir::new(sessions_dir).max_depth(4).into_iter().flatten() {
        if entry.file_type().is_file() && entry.file_name() == "session.v4.jsonl.zstd" {
            let p_str = entry.path().to_string_lossy();
            if p_str.contains(session_id) {
                return Some(entry.path().to_path_buf());
            }
        }
    }
    None
}

pub fn decode_zstd_to_string(zstd_path: &Path) -> Result<String, String> {
    let file = File::open(zstd_path).map_err(|e| e.to_string())?;
    let mut decoder = ruzstd::StreamingDecoder::new(file).map_err(|e| format!("{e:?}"))?;
    let mut buf = Vec::new();
    decoder.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

pub fn parse_dsh_zstd_stream(
    zstd_path: &Path,
    pricing: &PricingResolver,
    fallback_model: &str,
) -> Result<(Vec<TurnStep>, Vec<ContextBlock>, Vec<String>, u32, u32), String> {
    let text = decode_zstd_to_string(zstd_path)?;
    parse_dsh_jsonl_str(&text, pricing, fallback_model)
}

pub fn parse_dsh_jsonl_str(
    text: &str,
    pricing: &PricingResolver,
    fallback_model: &str,
) -> Result<(Vec<TurnStep>, Vec<ContextBlock>, Vec<String>, u32, u32), String> {
    let mut steps: Vec<TurnStep> = Vec::new();
    let mut blocks: Vec<ContextBlock> = Vec::new();
    let mut models: Vec<String> = Vec::new();
    let mut seen_models = HashSet::new();
    let mut switches = 0u32;
    let mut compactions = 0u32;
    let mut prev_model = String::new();
    let mut active_model = fallback_model.to_string();

    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let obj: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let seq = obj.get("seq").and_then(|v| v.as_i64()).unwrap_or(idx as i64);
        let ts = obj
            .get("timestamp")
            .or_else(|| obj.get("ts"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = obj
            .get("type")
            .or_else(|| obj.get("kind"))
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if let Some(m) = obj
            .get("model")
            .or_else(|| obj.get("payload").and_then(|p| p.get("model")))
            .and_then(|v| v.as_str())
        {
            if !prev_model.is_empty() && prev_model != m {
                switches += 1;
            }
            prev_model = m.to_string();
            active_model = m.to_string();
            if seen_models.insert(m.to_string()) {
                models.push(m.to_string());
            }
        }

        let payload = obj.get("payload").unwrap_or(&obj);
        if kind.contains("compact") {
            compactions += 1;
            for b in &mut blocks {
                b.evicted = true;
            }
        }

        // Extract text content for context blocks
        let content_str = payload
            .get("content")
            .or_else(|| payload.get("text"))
            .or_else(|| payload.get("output"))
            .and_then(|v| {
                if let Some(s) = v.as_str() {
                    Some(s.to_string())
                } else {
                    serde_json::to_string_pretty(v).ok()
                }
            });

        if let Some(txt) = content_str {
            if !txt.trim().is_empty() {
                let role = payload
                    .get("role")
                    .and_then(|v| v.as_str())
                    .unwrap_or(kind);
                let category = if kind.contains("system") || role == "system" {
                    BlockCategory::SystemBase
                } else if kind.contains("tool_result") || kind.contains("tool_output") {
                    BlockCategory::ToolResults
                } else if kind.contains("tool") {
                    BlockCategory::Tools
                } else if kind.contains("think") || kind.contains("reason") {
                    BlockCategory::Thinking
                } else {
                    BlockCategory::Messages
                };
                blocks.push(ContextBlock {
                    block_id: format!("dsh-z-{seq}"),
                    step_seq: seq,
                    category,
                    role_label: if role.is_empty() {
                        "Event".to_string()
                    } else {
                        role.to_string()
                    },
                    title: clean_title(&txt, 56),
                    model: Some(active_model.clone()),
                    timestamp: ts.clone(),
                    est_tokens: estimate_tokens(&txt),
                    is_inferred: false,
                    evicted: false,
                    is_truncated: false,
                    content_preview: make_preview(&txt, 220),
                    full_content: Some(txt),
                });
            }
        }

        // Usage step if present
        if let Some(usage) = payload.get("usage").or_else(|| obj.get("usage")) {
            let uncached = usage
                .get("uncachedInputTokens")
                .or_else(|| usage.get("input_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let cached = usage
                .get("cacheReadTokens")
                .or_else(|| usage.get("cache_read_input_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let out_t = usage
                .get("outputTokens")
                .or_else(|| usage.get("output_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let surface = uncached + cached;
            if surface > 0 || out_t > 0 {
                let cost = pricing.compute_cost_usd(&active_model, uncached, cached, 0, out_t);
                steps.push(TurnStep {
                    step_seq: seq,
                    timestamp: ts,
                    phase: kind.to_string(),
                    requested_model: active_model.clone(),
                    routed_model: active_model.clone(),
                    surface_tokens: surface,
                    uncached_input: uncached,
                    cached_input: cached,
                    cache_write: 0,
                    output_tokens: out_t,
                    reasoning_tokens: 0,
                    cost_usd: cost,
                    is_compaction: kind.contains("compact"),
                    is_model_switch: false,
                    prev_model: None,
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
        }
    }

    Ok((steps, blocks, models, switches, compactions))
}
