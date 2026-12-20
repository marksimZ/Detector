use crate::models::{SessionSummary, TurnStep};

pub fn models_match(selected: &str, routed: &str) -> bool {
    let sel = selected.trim().to_lowercase();
    let rtd = routed.trim().to_lowercase();
    if sel.is_empty() || rtd.is_empty() || rtd == "unknown" {
        return true;
    }
    if sel == rtd {
        return true;
    }
    // Claude Code bare family aliases in settings.json ("opus", "sonnet", "haiku")
    if sel == "opus" && rtd.contains("opus") {
        return true;
    }
    if sel == "sonnet" && rtd.contains("sonnet") {
        return true;
    }
    if sel == "haiku" && rtd.contains("haiku") {
        return true;
    }
    false
}

/// Enriches all steps with `delta_surface_tokens`, `cache_hit_pct`, `is_context_spike`,
/// `is_cache_cliff`, and `is_route_mismatch`, and writes aggregate counters onto `summary`.
pub fn enrich_steps_and_summary(steps: &mut [TurnStep], summary: &mut SessionSummary) {
    let mut prev_surface: Option<u64> = None;
    let mut prev_cache_pct: Option<f64> = None;
    let mut cliff_count = 0u32;
    let mut max_spike = 0u64;
    let mut mismatch_count = 0u32;
    let mut orchestrated_count = 0u32;

    for st in steps.iter_mut() {
        let hit_pct = if st.surface_tokens > 0 {
            (st.cached_input as f64 / st.surface_tokens as f64) * 100.0
        } else {
            0.0
        };
        st.cache_hit_pct = hit_pct;

        let delta = match prev_surface {
            Some(p) => st.surface_tokens as i64 - p as i64,
            None => st.surface_tokens as i64,
        };
        st.delta_surface_tokens = delta;

        let is_spike = prev_surface.is_some() && !st.is_compaction && delta >= 25_000;
        st.is_context_spike = is_spike;
        if is_spike && (delta as u64) > max_spike {
            max_spike = delta as u64;
        }

        let is_cliff = match (prev_surface, prev_cache_pct) {
            (Some(ps), Some(pc)) => {
                !st.is_compaction
                    && ps >= 10_000
                    && pc >= 50.0
                    && (pc - hit_pct) >= 35.0
                    && st.uncached_input >= 8_000
            }
            _ => false,
        };
        st.is_cache_cliff = is_cliff;
        if is_cliff {
            cliff_count += 1;
        }

        let raw_diff = !st.is_compaction && !models_match(&st.requested_model, &st.routed_model);
        let is_orch_relay = raw_diff
            && (st.is_orchestrated_relay
                || summary.is_subagent
                || (summary.is_orchestrated && st.phase == "Executor"));
        st.is_orchestrated_relay = is_orch_relay;
        st.is_route_mismatch = raw_diff && !is_orch_relay;
        if is_orch_relay {
            orchestrated_count += 1;
        } else if st.is_route_mismatch {
            mismatch_count += 1;
        }

        if st.surface_tokens > 0 || st.is_compaction {
            prev_surface = Some(st.surface_tokens);
            prev_cache_pct = Some(hit_pct);
        }
    }

    let latest_diff = !models_match(&summary.selected_model, &summary.current_model);
    let latest_is_orch = latest_diff
        && (summary.is_subagent
            || (summary.is_orchestrated && summary.current_phase == "Executor")
            || steps.last().map(|s| s.is_orchestrated_relay).unwrap_or(false));
    if orchestrated_count > 0 {
        summary.is_orchestrated = true;
    }
    summary.cache_cliff_count = cliff_count;
    summary.max_spike_tokens = max_spike;
    summary.orchestrated_step_count = orchestrated_count;
    summary.mismatch_step_count = mismatch_count;
    summary.is_orchestrated_relay = latest_is_orch;
    summary.is_route_mismatch = latest_diff && !latest_is_orch;
}
