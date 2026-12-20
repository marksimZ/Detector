use crate::adapters::client_meta::{
    concise_short_title, extract_agy_model_changes_from_text, ClientMetadataCache,
};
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
use std::path::{Path, PathBuf};

fn extract_agy_cwd_from_tool_calls(tool_calls: &[Value]) -> Option<String> {
    for tc in tool_calls {
        let args = tc.get("args");
        if let Some(obj) = args.and_then(|a| a.as_object()) {
            for key in ["Path", "Cwd", "CommandLine"] {
                if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
                    let cleaned = val.trim().trim_matches('"');
                    // Find Windows path like d:\... or C:\... outside .gemini
                    if cleaned.len() >= 3
                        && cleaned.as_bytes()[1] == b':'
                        && !cleaned.to_lowercase().contains(".gemini")
                    {
                        let p = Path::new(cleaned);
                        if key == "Path" {
                            if let Some(parent) = p.parent() {
                                return Some(parent.to_string_lossy().to_string());
                            }
                        } else if key == "Cwd" {
                            return Some(cleaned.to_string());
                        }
                    }
                    // Extract path from "cd C:\workspace\Detector; ..."
                    if key == "CommandLine" {
                        for tok in cleaned.split(&[';', ' ', '"', '\''][..]) {
                            let t = tok.trim();
                            if t.len() >= 4
                                && t.as_bytes().get(1) == Some(&b':')
                                && (t.as_bytes().get(2) == Some(&b'\\')
                                    || t.as_bytes().get(2) == Some(&b'/'))
                                && !t.to_lowercase().contains(".gemini")
                            {
                                return Some(t.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn parse_agy_transcript(
    transcript_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
) -> Result<SessionDetail, String> {
    parse_agy_transcript_with_meta(
        transcript_path,
        pricing,
        file_mtime_ms,
        &ClientMetadataCache::default(),
    )
}

pub fn parse_agy_transcript_with_meta(
    transcript_path: &Path,
    pricing: &PricingResolver,
    file_mtime_ms: i64,
    client_meta: &ClientMetadataCache,
) -> Result<SessionDetail, String> {
    let conv_id = transcript_path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "unknown-agy".to_string());

    let file = File::open(transcript_path).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);

    let mut title = String::new();
    let mut cwd = String::new();
    let mut started_at = String::new();
    let mut updated_at_ms = file_mtime_ms;
    let mut active_selected_model = String::new();

    let mut steps: Vec<TurnStep> = Vec::new();
    let mut blocks: Vec<ContextBlock> = Vec::new();

    let official_meta = client_meta.agy_summaries.get(&conv_id);
    let mut is_subagent = official_meta
        .map(|o| !o.parent_id.is_empty() || !o.agent_name.trim().is_empty())
        .unwrap_or(false);
    let mut is_orchestrated = official_meta.map(|o| o.plan_execute).unwrap_or(false);
    let mut in_executor_phase = false;

    let mut current_phase = "Planner".to_string();
    let mut prev_model = String::new();
    let mut current_model = String::new();
    let mut distinct_models: Vec<String> = Vec::new();
    let mut seen_models: HashSet<String> = HashSet::new();
    let mut model_switch_count: u32 = 0;
    let mut compaction_count: u32 = 0;
    let mut subagent_count: u32 = 0;
    let mut child_session_ids: Vec<String> = Vec::new();
    let mut seen_children: HashSet<String> = HashSet::new();

    let mut total_uncached_input: u64 = 0;
    let mut total_cached_input: u64 = 0;
    let mut total_output: u64 = 0;
    let mut total_cost_usd: f64 = 0.0;

    let mut last_surface_tokens: u64 = 0;
    let mut last_cache_hit_pct: f64 = 0.0;

    let mut first_planner_seen = false;
    let mut pre_first_planner_est: u64 = 0;
    let mut inferred_base_tokens: u64 = 0;
    let mut last_compaction_step: Option<i64> = None;

    for (idx, line_res) in reader.lines().enumerate() {
        let line = match line_res {
            Ok(l) if !l.trim().is_empty() => l,
            _ => continue,
        };
        let obj: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let step_seq = obj
            .get("step_index")
            .and_then(|v| v.as_i64())
            .unwrap_or(idx as i64);
        let source = obj.get("source").and_then(|v| v.as_str()).unwrap_or("");
        let kind = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let created_at = obj
            .get("created_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        if started_at.is_empty() && !created_at.is_empty() {
            started_at = created_at.clone();
            let started_ms = parse_rfc3339_ms(&created_at).unwrap_or(0);
            if !is_subagent && active_selected_model.is_empty() && started_ms > 0 {
                if let Some(m) = client_meta.agy_model_at(started_ms) {
                    active_selected_model = m;
                }
            }
        }
        if let Some(ms) = parse_rfc3339_ms(&created_at) {
            if ms > updated_at_ms {
                updated_at_ms = ms;
            }
        }

        let is_truncated = obj
            .get("truncated_fields")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);

        match (source, kind) {
            ("USER_EXPLICIT", "USER_INPUT") => {
                let content = obj.get("content").and_then(|v| v.as_str()).unwrap_or("");
                if title.is_empty() {
                    title = concise_short_title(content, 22);
                }
                for m in extract_agy_model_changes_from_text(content) {
                    active_selected_model = m;
                }
                let est = estimate_tokens(content);
                if !first_planner_seen {
                    pre_first_planner_est += est;
                }
                in_executor_phase = false;
                current_phase = "Planner".to_string();
                blocks.push(ContextBlock {
                    block_id: format!("agy-{step_seq}-user"),
                    step_seq,
                    category: BlockCategory::Messages,
                    role_label: "User Input".to_string(),
                    title: clean_title(content, 56),
                    model: None,
                    timestamp: created_at,
                    est_tokens: est,
                    is_inferred: false,
                    evicted: false,
                    is_truncated,
                    content_preview: make_preview(content, 220),
                    full_content: if is_truncated {
                        None
                    } else {
                        Some(content.to_string())
                    },
                });
            }
            ("SYSTEM", "CHECKPOINT") => {
                compaction_count += 1;
                last_compaction_step = Some(step_seq);
                // Evict prior non-base blocks
                for b in &mut blocks {
                    if b.category != BlockCategory::SystemBase {
                        b.evicted = true;
                    }
                }
                let content = obj.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let uncached = obj
                    .get("input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cached = obj
                    .get("cache_read_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let out_t = obj
                    .get("output_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let surface = uncached + cached;
                let cost = pricing.compute_cost_usd(&current_model, uncached, cached, 0, out_t);
                total_uncached_input += uncached;
                total_cached_input += cached;
                total_output += out_t;
                total_cost_usd += cost;
                if surface > 0 {
                    last_surface_tokens = surface;
                }

                steps.push(TurnStep {
                    step_seq,
                    timestamp: created_at.clone(),
                    phase: "Compaction".to_string(),
                    requested_model: current_model.clone(),
                    routed_model: current_model.clone(),
                    surface_tokens: surface,
                    uncached_input: uncached,
                    cached_input: cached,
                    cache_write: 0,
                    output_tokens: out_t,
                    reasoning_tokens: 0,
                    cost_usd: cost,
                    is_compaction: true,
                    is_model_switch: false,
                    prev_model: None,
                    subagent_launched: None,
                    latency_ms: 0,
                    note: Some("Context compacted into summary checkpoint".to_string()),
                    delta_surface_tokens: 0,
                    cache_hit_pct: 0.0,
                    is_cache_cliff: false,
                    is_context_spike: false,
                    is_route_mismatch: false,
                    is_orchestrated_relay: false,
                });

                blocks.push(ContextBlock {
                    block_id: format!("agy-{step_seq}-ckpt"),
                    step_seq,
                    category: BlockCategory::Messages,
                    role_label: "Checkpoint Summary".to_string(),
                    title: format!("Compaction #{compaction_count} Summary"),
                    model: None,
                    timestamp: created_at,
                    est_tokens: estimate_tokens(content),
                    is_inferred: false,
                    evicted: false,
                    is_truncated,
                    content_preview: make_preview(content, 220),
                    full_content: if is_truncated {
                        None
                    } else {
                        Some(content.to_string())
                    },
                });
            }
            ("SYSTEM", "SYSTEM_MESSAGE") => {
                let content = obj.get("content").and_then(|v| v.as_str()).unwrap_or("");
                if content.contains("Plan mode is off") || content.contains("[plan review due]") {
                    is_orchestrated = true;
                    in_executor_phase = true;
                    current_phase = "Executor".to_string();
                } else if content.contains("Plan mode is on") || content.contains("[plan review]") {
                    is_orchestrated = true;
                    in_executor_phase = false;
                    current_phase = "Planner".to_string();
                }
                let est = estimate_tokens(content);
                if !first_planner_seen {
                    pre_first_planner_est += est;
                }
                blocks.push(ContextBlock {
                    block_id: format!("agy-{step_seq}-sys"),
                    step_seq,
                    category: BlockCategory::Messages,
                    role_label: "System Injection".to_string(),
                    title: clean_title(content, 56),
                    model: None,
                    timestamp: created_at,
                    est_tokens: est,
                    is_inferred: false,
                    evicted: false,
                    is_truncated,
                    content_preview: make_preview(content, 220),
                    full_content: if is_truncated {
                        None
                    } else {
                        Some(content.to_string())
                    },
                });
            }
            ("MODEL", "GENERIC") => {
                let content = obj.get("content").and_then(|v| v.as_str()).unwrap_or("");
                if content.contains("Created the following subagent:") {
                    if let Some(pos) = content.find("\"conversationId\"") {
                        let after = &content[pos + "\"conversationId\"".len()..];
                        if let Some(q1) = after.find('"') {
                            let rest = &after[q1 + 1..];
                            if let Some(q2) = rest.find('"') {
                                let child_uuid = rest[..q2].trim();
                                if !child_uuid.is_empty() {
                                    let cid = format!("agy:{child_uuid}");
                                    if seen_children.insert(cid.clone()) {
                                        child_session_ids.push(cid);
                                    }
                                }
                            }
                        }
                    }
                }
                let est = estimate_tokens(content);
                if !first_planner_seen {
                    pre_first_planner_est += est;
                }
                blocks.push(ContextBlock {
                    block_id: format!("agy-{step_seq}-toolres"),
                    step_seq,
                    category: BlockCategory::ToolResults,
                    role_label: "Tool Output".to_string(),
                    title: clean_title(content, 56),
                    model: None,
                    timestamp: created_at,
                    est_tokens: est,
                    is_inferred: false,
                    evicted: false,
                    is_truncated,
                    content_preview: make_preview(content, 220),
                    full_content: if is_truncated {
                        None
                    } else {
                        Some(content.to_string())
                    },
                });
            }
            ("MODEL", "PLANNER_RESPONSE") => {
                let model = obj
                    .get("model")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                let uncached = obj
                    .get("input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cached = obj
                    .get("cache_read_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let out_t = obj
                    .get("output_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let surface = uncached + cached;

                if !first_planner_seen {
                    first_planner_seen = true;
                    inferred_base_tokens = surface.saturating_sub(pre_first_planner_est);
                    if inferred_base_tokens > 0 {
                        blocks.insert(
                            0,
                            ContextBlock {
                                block_id: format!("agy-inferred-base"),
                                step_seq: 0,
                                category: BlockCategory::SystemBase,
                                role_label: "System & Built-in Tools Base [推算底座]".to_string(),
                                title: "Hidden System Prompt + Built-in Tool Schemas (Turn-1 Delta)".to_string(),
                                model: Some(model.clone()),
                                timestamp: started_at.clone(),
                                est_tokens: inferred_base_tokens,
                                is_inferred: true,
                                evicted: false,
                                is_truncated: false,
                                content_preview: format!(
                                    "由首轮真实输入表面水位 ({surface} tokens) 减去首轮可见输入 ({pre_first_planner_est} tokens) 精确推算得出，包含隐藏系统提示词、Skills 目录与内置工具 Schema。"
                                ),
                                full_content: None,
                            },
                        );
                    }
                }

                let is_switch = !prev_model.is_empty() && prev_model != model;
                if is_switch {
                    model_switch_count += 1;
                }
                if seen_models.insert(model.clone()) {
                    distinct_models.push(model.clone());
                }

                let tool_calls = obj
                    .get("tool_calls")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                if cwd.is_empty() {
                    if let Some(found) = extract_agy_cwd_from_tool_calls(&tool_calls) {
                        cwd = found;
                    }
                }

                let mut subagent_launched: Option<String> = None;
                let mut called_exit_plan = false;
                let mut called_enter_plan = false;
                for tc in &tool_calls {
                    let name = tc.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    if name == "exit_plan_mode" {
                        called_exit_plan = true;
                    } else if name == "enter_plan_mode" {
                        called_enter_plan = true;
                    }
                    if name == "invoke_subagent" {
                        subagent_count += 1;
                        let role = tc
                            .get("args")
                            .and_then(|a| a.get("Role"))
                            .and_then(|r| r.as_str())
                            .unwrap_or("subagent");
                        let sub_model = tc
                            .get("args")
                            .and_then(|a| a.get("Model"))
                            .and_then(|r| r.as_str())
                            .unwrap_or("inherit");
                        subagent_launched = Some(format!("{role} ({sub_model})"));
                    }
                }

                let cost = pricing.compute_cost_usd(&model, uncached, cached, 0, out_t);
                total_uncached_input += uncached;
                total_cached_input += cached;
                total_output += out_t;
                total_cost_usd += cost;
                last_surface_tokens = surface;
                last_cache_hit_pct = if surface > 0 {
                    (cached as f64 / surface as f64) * 100.0
                } else {
                    0.0
                };

                let prev_opt = if is_switch {
                    Some(prev_model.clone())
                } else {
                    None
                };

                if called_exit_plan || called_enter_plan {
                    is_orchestrated = true;
                }
                let step_phase = if called_enter_plan {
                    "Executor".to_string()
                } else if called_exit_plan {
                    "Planner".to_string()
                } else if in_executor_phase {
                    "Executor".to_string()
                } else {
                    "Planner".to_string()
                };

                let req_model = if active_selected_model.is_empty() {
                    model.clone()
                } else {
                    active_selected_model.clone()
                };
                steps.push(TurnStep {
                    step_seq,
                    timestamp: created_at.clone(),
                    phase: step_phase.clone(),
                    requested_model: req_model,
                    routed_model: model.clone(),
                    surface_tokens: surface,
                    uncached_input: uncached,
                    cached_input: cached,
                    cache_write: 0,
                    output_tokens: out_t,
                    reasoning_tokens: 0,
                    cost_usd: cost,
                    is_compaction: false,
                    is_model_switch: is_switch,
                    prev_model: prev_opt,
                    subagent_launched,
                    latency_ms: 0,
                    note: None,
                    delta_surface_tokens: 0,
                    cache_hit_pct: 0.0,
                    is_cache_cliff: false,
                    is_context_spike: false,
                    is_route_mismatch: false,
                    is_orchestrated_relay: false,
                });

                if called_exit_plan {
                    in_executor_phase = true;
                    current_phase = "Executor".to_string();
                } else if called_enter_plan {
                    in_executor_phase = false;
                    current_phase = "Planner".to_string();
                } else {
                    current_phase = step_phase;
                }
                prev_model = model.clone();
                current_model = model.clone();

                if let Some(thinking) = obj.get("thinking").and_then(|v| v.as_str()) {
                    if !thinking.trim().is_empty() {
                        blocks.push(ContextBlock {
                            block_id: format!("agy-{step_seq}-think"),
                            step_seq,
                            category: BlockCategory::Thinking,
                            role_label: "Thinking".to_string(),
                            title: format!("Step {step_seq} Reasoning"),
                            model: Some(model.clone()),
                            timestamp: created_at.clone(),
                            est_tokens: estimate_tokens(thinking),
                            is_inferred: false,
                            evicted: false,
                            is_truncated,
                            content_preview: make_preview(thinking, 220),
                            full_content: if is_truncated {
                                None
                            } else {
                                Some(thinking.to_string())
                            },
                        });
                    }
                }
                if let Some(content) = obj.get("content").and_then(|v| v.as_str()) {
                    if !content.trim().is_empty() {
                        blocks.push(ContextBlock {
                            block_id: format!("agy-{step_seq}-asst"),
                            step_seq,
                            category: BlockCategory::Messages,
                            role_label: "Assistant".to_string(),
                            title: clean_title(content, 56),
                            model: Some(model.clone()),
                            timestamp: created_at.clone(),
                            est_tokens: estimate_tokens(content),
                            is_inferred: false,
                            evicted: false,
                            is_truncated,
                            content_preview: make_preview(content, 220),
                            full_content: if is_truncated {
                                None
                            } else {
                                Some(content.to_string())
                            },
                        });
                    }
                }
                if !tool_calls.is_empty() {
                    let tc_json = serde_json::to_string_pretty(&tool_calls).unwrap_or_default();
                    let names: Vec<String> = tool_calls
                        .iter()
                        .filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(String::from))
                        .collect();
                    blocks.push(ContextBlock {
                        block_id: format!("agy-{step_seq}-tools"),
                        step_seq,
                        category: BlockCategory::Tools,
                        role_label: "Tool Calls".to_string(),
                        title: names.join(", "),
                        model: Some(model.clone()),
                        timestamp: created_at,
                        est_tokens: estimate_tokens(&tc_json),
                        is_inferred: false,
                        evicted: false,
                        is_truncated,
                        content_preview: make_preview(&tc_json, 220),
                        full_content: if is_truncated { None } else { Some(tc_json) },
                    });
                }
            }
            _ => {}
        }
    }

    let mut title_is_client_summary = false;
    let mut parent_session_id: Option<String> = None;

    let mut last_viewed_ms = 0i64;
    let mut is_archived = false;
    if let Some(official) = client_meta.agy_summaries.get(&conv_id) {
        last_viewed_ms = official.last_viewed_ms;
        is_archived = official.archived;
        if !official.cwd.is_empty() {
            cwd = official.cwd.clone();
        }
        if !official.parent_id.is_empty() {
            is_subagent = true;
            parent_session_id = Some(format!("agy:{}", official.parent_id));
        }
        if !official.title.trim().is_empty() {
            title = make_preview(official.title.trim(), 26);
            title_is_client_summary = true;
        } else if !official.agent_name.trim().is_empty() {
            title = format!("{} 子代理", official.agent_name.trim());
            title_is_client_summary = true;
            is_subagent = true;
        }
    }

    if title.is_empty() {
        title = format!("Antigravity {}", &conv_id[..conv_id.len().min(8)]);
    }
    if cwd.is_empty() {
        cwd = "Antigravity Workspace".to_string();
    }
    if current_model.is_empty() {
        current_model = "gemini-4-carbon-medium".to_string();
    }
    let selected_model = if active_selected_model.is_empty() {
        current_model.clone()
    } else {
        active_selected_model
    };

    let context_window = pricing.resolve_context_window(&current_model, None);
    let fill_pct = if context_window > 0 {
        (last_surface_tokens as f64 / context_window as f64) * 100.0
    } else {
        0.0
    };
    let total_in = (total_uncached_input + total_cached_input).max(1) as f64;
    let avg_cache_hit_pct = (total_cached_input as f64 / total_in) * 100.0;

    let mut tools_tokens = 0u64;
    let mut tool_results_tokens = 0u64;
    let mut messages_tokens = 0u64;
    let mut thinking_tokens = 0u64;
    for b in &blocks {
        if b.evicted {
            continue;
        }
        match b.category {
            BlockCategory::SystemBase => {}
            BlockCategory::Tools => tools_tokens += b.est_tokens,
            BlockCategory::ToolResults => tool_results_tokens += b.est_tokens,
            BlockCategory::Messages => messages_tokens += b.est_tokens,
            BlockCategory::Thinking => thinking_tokens += b.est_tokens,
        }
    }

    let base_note = if last_compaction_step.is_some() {
        format!(
            "首轮隐藏系统提示词+内置工具底座推算约 {} tokens；本会话已发生 {} 次 Compaction，较早块已标记归档。",
            inferred_base_tokens, compaction_count
        )
    } else {
        format!(
            "AGY 日志不落盘系统提示词原文；已通过首轮 API 真实上下文水位差值精确推算隐藏底座为 {} tokens。",
            inferred_base_tokens
        )
    };

    let mut summary = SessionSummary {
        session_id: format!("agy:{conv_id}"),
        harness: HarnessKind::Agy,
        title,
        cwd,
        current_model,
        current_phase,
        model_switch_count,
        distinct_models,
        compaction_count,
        surface_tokens: last_surface_tokens,
        context_window,
        fill_pct,
        total_uncached_input,
        total_cached_input,
        total_cache_write: 0,
        total_output,
        total_reasoning: 0,
        last_cache_hit_pct,
        avg_cache_hit_pct,
        estimated_cost_usd: total_cost_usd,
        is_subagent,
        subagent_count,
        started_at,
        updated_at_ms,
        last_activity_ms: updated_at_ms.max(last_viewed_ms),
        is_archived,
        source_path: transcript_path.to_string_lossy().to_string(),
        breakdown_preview: AnatomyPreview {
            system_base_tokens: inferred_base_tokens,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            is_inferred_base: true,
        },
        rate_limit: None,
        cache_cliff_count: 0,
        max_spike_tokens: 0,
        parent_session_id,
        child_session_ids,
        tree_total_cost_usd: total_cost_usd,
        tree_total_tokens: total_uncached_input + total_cached_input + total_output,
        selected_model,
        is_route_mismatch: false,
        mismatch_step_count: 0,
        is_orchestrated,
        is_orchestrated_relay: false,
        orchestrated_step_count: 0,
        title_is_client_summary,
    };

    enrich_steps_and_summary(&mut steps, &mut summary);

    Ok(SessionDetail {
        summary,
        anatomy: ContextAnatomy {
            system_base_tokens: inferred_base_tokens,
            tools_tokens,
            tool_results_tokens,
            messages_tokens,
            thinking_tokens,
            active_surface_tokens: last_surface_tokens,
            context_window,
            is_inferred_base: true,
            base_note,
        },
        steps,
        blocks,
    })
}

pub fn lookup_agy_full_block(transcript_path: &Path, block_id: &str) -> Result<String, String> {
    // block_id format: agy-<step_seq>-<kind>
    let parts: Vec<&str> = block_id.split('-').collect();
    if parts.len() < 3 {
        return Err("Invalid AGY block id".into());
    }
    let step_seq: i64 = parts[1].parse().map_err(|_| "Invalid step seq")?;
    let kind = parts[2];

    let full_path = transcript_path
        .parent()
        .map(|p| p.join("transcript_full.jsonl"))
        .unwrap_or_else(|| PathBuf::from(transcript_path));
    let target_path = if full_path.exists() {
        full_path
    } else {
        transcript_path.to_path_buf()
    };

    let file = File::open(target_path).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);
    for line in reader.lines().flatten() {
        let obj: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if obj.get("step_index").and_then(|v| v.as_i64()) == Some(step_seq) {
            return match kind {
                "think" => Ok(obj
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()),
                "tools" => Ok(serde_json::to_string_pretty(
                    obj.get("tool_calls").unwrap_or(&Value::Null),
                )
                .unwrap_or_default()),
                _ => Ok(obj
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()),
            };
        }
    }
    Err("Block not found in transcript_full.jsonl".into())
}
