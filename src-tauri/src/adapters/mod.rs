pub mod antigravity;
pub mod claude;
pub mod client_meta;
pub mod codex;
pub mod diagnostics;
pub mod dsh;
pub mod gemini_cli;
pub mod token_est;

use crate::adapters::client_meta::ClientMetadataCache;
use crate::adapters::token_est::make_preview;
use crate::db::Database;
use crate::models::{
    AppSettings, HarnessKind, RoutingAlert, SessionDetail, SessionSummary, WatchPathHealth,
};
use crate::pricing::PricingResolver;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Clone)]
pub struct CachedFileEntry {
    pub mtime_ms: i64,
    pub len: u64,
    pub detail: SessionDetail,
}

pub struct TelemetryCoordinator {
    pub cache: HashMap<PathBuf, CachedFileEntry>,
    pub proxy_sessions: HashMap<String, SessionDetail>,
    pub recent_alerts: Vec<RoutingAlert>,
    pub initial_scan_done: bool,
    pub client_meta: ClientMetadataCache,
}

impl TelemetryCoordinator {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            proxy_sessions: HashMap::new(),
            recent_alerts: Vec::new(),
            initial_scan_done: false,
            client_meta: ClientMetadataCache::default(),
        }
    }

    fn file_mtime_and_len(entry: &walkdir::DirEntry) -> Option<(i64, u64)> {
        let meta = entry.metadata().ok()?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Some((mtime, meta.len()))
    }

    pub fn scan_once(
        &mut self,
        settings: &AppSettings,
        db: &Database,
        pricing: &PricingResolver,
    ) -> (Vec<SessionSummary>, Vec<RoutingAlert>, Vec<WatchPathHealth>) {
        let mut agy_files: Vec<(HarnessKind, PathBuf, i64, u64)> = Vec::new();
        let mut codex_files: Vec<(HarnessKind, PathBuf, i64, u64)> = Vec::new();
        let mut dsh_files: Vec<(HarnessKind, PathBuf, i64, u64)> = Vec::new();
        let mut claude_files: Vec<(HarnessKind, PathBuf, i64, u64)> = Vec::new();
        let mut gemini_files: Vec<(HarnessKind, PathBuf, i64, u64)> = Vec::new();
        let mut health = Vec::new();

        // 1. Antigravity
        let agy_root = Path::new(&settings.agy_root);
        let mut agy_count = 0usize;
        if agy_root.exists() {
            for entry in WalkDir::new(agy_root).max_depth(4).into_iter().flatten() {
                if entry.file_type().is_file() && entry.file_name() == "transcript.jsonl" {
                    if let Some((mtime, len)) = Self::file_mtime_and_len(&entry) {
                        agy_files.push((HarnessKind::Agy, entry.path().to_path_buf(), mtime, len));
                        agy_count += 1;
                    }
                }
            }
        }
        health.push(WatchPathHealth {
            harness: HarnessKind::Agy,
            path: settings.agy_root.clone(),
            exists: agy_root.exists(),
            discovered_files: agy_count,
        });

        // 2. Codex
        let codex_roots = client_meta::candidate_codex_session_roots(settings);
        let mut seen_codex_files = HashSet::new();
        for codex_root in &codex_roots {
            for entry in WalkDir::new(codex_root).max_depth(5).into_iter().flatten() {
                if entry.file_type().is_file() {
                    let name = entry.file_name().to_string_lossy();
                    if name.starts_with("rollout-") && name.ends_with(".jsonl") {
                        if let Some((mtime, len)) = Self::file_mtime_and_len(&entry) {
                            if seen_codex_files.insert(client_meta::session_path_key(entry.path())) {
                                codex_files.push((
                                    HarnessKind::Cdx,
                                    entry.path().to_path_buf(),
                                    mtime,
                                    len,
                                ));
                            }
                        }
                    }
                }
            }
        }
        health.push(WatchPathHealth {
            harness: HarnessKind::Cdx,
            path: settings.codex_root.clone(),
            exists: codex_roots.iter().any(|root| root.exists()),
            discovered_files: codex_files.len(),
        });

        // 3. DSH projcache
        let dsh_root = Path::new(&settings.dsh_root);
        let dsh_proj_dir = dsh_root
            .join("storages")
            .join("session_projcache")
            .join("sessions");
        let mut dsh_count = 0usize;
        if dsh_proj_dir.exists() {
            for entry in WalkDir::new(&dsh_proj_dir).max_depth(1).into_iter().flatten() {
                if entry.file_type().is_file()
                    && entry.path().extension().and_then(|e| e.to_str()) == Some("json")
                {
                    if let Some((mtime, len)) = Self::file_mtime_and_len(&entry) {
                        dsh_files.push((HarnessKind::Dsh, entry.path().to_path_buf(), mtime, len));
                        dsh_count += 1;
                    }
                }
            }
        }
        health.push(WatchPathHealth {
            harness: HarnessKind::Dsh,
            path: settings.dsh_root.clone(),
            exists: dsh_root.exists(),
            discovered_files: dsh_count,
        });

        // 4. Claude Code
        let claude_root = Path::new(&settings.claude_root);
        let mut claude_count = 0usize;
        if claude_root.exists() {
            for entry in WalkDir::new(claude_root).max_depth(5).into_iter().flatten() {
                if entry.file_type().is_file()
                    && entry.path().extension().and_then(|e| e.to_str()) == Some("jsonl")
                {
                    if let Some((mtime, len)) = Self::file_mtime_and_len(&entry) {
                        claude_files.push((
                            HarnessKind::Clc,
                            entry.path().to_path_buf(),
                            mtime,
                            len,
                        ));
                        claude_count += 1;
                    }
                }
            }
        }
        health.push(WatchPathHealth {
            harness: HarnessKind::Clc,
            path: settings.claude_root.clone(),
            exists: claude_root.exists(),
            discovered_files: claude_count,
        });

        // 5. Gemini CLI
        let gemini_root = Path::new(&settings.gemini_root);
        let mut gemini_count = 0usize;
        if gemini_root.exists() {
            for entry in WalkDir::new(gemini_root).max_depth(4).into_iter().flatten() {
                if entry.file_type().is_file() {
                    let name = entry.file_name().to_string_lossy();
                    if name.starts_with("session-") && name.ends_with(".json") {
                        if let Some((mtime, len)) = Self::file_mtime_and_len(&entry) {
                            gemini_files.push((
                                HarnessKind::Gem,
                                entry.path().to_path_buf(),
                                mtime,
                                len,
                            ));
                            gemini_count += 1;
                        }
                    }
                }
            }
        }
        health.push(WatchPathHealth {
            harness: HarnessKind::Gem,
            path: settings.gemini_root.clone(),
            exists: gemini_root.exists(),
            discovered_files: gemini_count,
        });

        self.client_meta = client_meta::load_client_metadata(settings);

        // Keep the open Codex conversation eligible even when its rollout is older.
        let active_cdx = self.client_meta.codex_active_thread_id.as_deref();
        for bucket in [
            &mut agy_files,
            &mut codex_files,
            &mut dsh_files,
            &mut claude_files,
            &mut gemini_files,
        ] {
            bucket.sort_by_cached_key(|(harness, path, mtime, _)| {
                let is_open_thread = *harness == HarnessKind::Cdx
                    && active_cdx.is_some_and(|active| {
                        let (id, _) = codex::derive_rollout_unique_id(path);
                        id.split('_').next() == Some(active)
                    });
                std::cmp::Reverse((is_open_thread, *mtime))
            });
            bucket.truncate(50);
        }

        let mut discovered = Vec::new();
        discovered.extend(agy_files);
        discovered.extend(codex_files);
        discovered.extend(dsh_files);
        discovered.extend(claude_files);
        discovered.extend(gemini_files);
        discovered.sort_by(|a, b| b.2.cmp(&a.2));

        let mut new_alerts = Vec::new();
        for (harness, path, mtime, len) in discovered {
            let needs_parse = match self.cache.get(&path) {
                Some(c) => c.mtime_ms != mtime || c.len != len,
                None => true,
            };
            if !needs_parse {
                // Refresh official client summary titles, view timestamps, and archive state if client DB/index updated asynchronously
                if let Some(entry) = self.cache.get_mut(&path) {
                    let sid = entry.detail.summary.session_id.clone();
                    if let Some(raw_agy) = sid.strip_prefix("agy:") {
                        if let Some(official) = self.client_meta.agy_summaries.get(raw_agy) {
                            let new_act = entry.detail.summary.updated_at_ms.max(official.last_viewed_ms);
                            entry.detail.summary.last_activity_ms = new_act;
                            entry.detail.summary.is_archived = official.archived;
                            if !official.title.trim().is_empty() {
                                let short_t = make_preview(official.title.trim(), 26);
                                if entry.detail.summary.title != short_t {
                                    entry.detail.summary.title = short_t;
                                    entry.detail.summary.title_is_client_summary = true;
                                    let _ = db.upsert_session_with_steps(
                                        &entry.detail.summary,
                                        &entry.detail.steps,
                                    );
                                }
                            }
                        }
                    } else if let Some(raw_cdx) = sid.strip_prefix("cdx:") {
                        let base_id = raw_cdx.split('_').next().unwrap_or(raw_cdx);
                        let summary = &mut entry.detail.summary;
                        let mut persist = false;
                        if let Some(meta) = self.client_meta.codex_threads.get(base_id) {
                            summary.is_archived = meta.deleted;
                            summary.last_activity_ms = summary.updated_at_ms.max(meta.last_viewed_ms);
                            summary.is_subagent |= meta.is_subagent;
                            if !meta.cwd.is_empty() && summary.cwd == "Codex Workspace" {
                                summary.cwd = meta.cwd.clone();
                                persist = true;
                            }
                            if !meta.title.trim().is_empty() {
                                let short_t = make_preview(meta.title.trim(), 26);
                                persist |= summary.title != short_t;
                                summary.title = short_t;
                                summary.title_is_client_summary = true;
                            }
                        } else {
                            summary.is_archived = false;
                            summary.last_activity_ms = summary.updated_at_ms;
                        }
                        if persist {
                            let _ = db.upsert_session_with_steps(summary, &entry.detail.steps);
                        }
                    } else if sid.starts_with("dsh:") {
                        let summary = &mut entry.detail.summary;
                        let new_cur = self.client_meta.resolve_dsh_model(&summary.current_model);
                        let new_sel = self.client_meta.resolve_dsh_model(&summary.selected_model);
                        if new_cur != summary.current_model || new_sel != summary.selected_model {
                            summary.current_model = new_cur;
                            summary.selected_model = new_sel;
                            let mut seen = HashSet::new();
                            let mut resolved_distinct = Vec::new();
                            for m in &summary.distinct_models {
                                let rm = self.client_meta.resolve_dsh_model(m);
                                if seen.insert(rm.clone()) {
                                    resolved_distinct.push(rm);
                                }
                            }
                            summary.distinct_models = resolved_distinct;
                            for step in &mut entry.detail.steps {
                                step.requested_model =
                                    self.client_meta.resolve_dsh_model(&step.requested_model);
                                step.routed_model =
                                    self.client_meta.resolve_dsh_model(&step.routed_model);
                            }
                            let _ = db.upsert_session_with_steps(summary, &entry.detail.steps);
                        }
                    }
                }
                continue;
            }

            let parsed = match harness {
                HarnessKind::Agy => antigravity::parse_agy_transcript_with_meta(
                    &path,
                    pricing,
                    mtime,
                    &self.client_meta,
                ),
                HarnessKind::Cdx => {
                    codex::parse_codex_rollout_with_meta(&path, pricing, mtime, &self.client_meta)
                }
                HarnessKind::Dsh => dsh::parse_dsh_projcache_with_meta(
                    &path,
                    dsh_root,
                    pricing,
                    mtime,
                    false,
                    &self.client_meta,
                ),
                HarnessKind::Clc => claude::parse_claude_jsonl_with_meta(
                    &path,
                    pricing,
                    mtime,
                    &self.client_meta,
                ),
                HarnessKind::Gem => gemini_cli::parse_gemini_cli_session(&path, pricing, mtime),
                HarnessKind::Prx => continue,
            };

            if let Ok(detail) = parsed {
                if self.initial_scan_done {
                    if let Some(prev) = self.cache.get(&path) {
                        Self::detect_alerts(
                            &prev.detail.summary,
                            &detail.summary,
                            settings,
                            &mut new_alerts,
                        );
                    }
                }
                let _ = db.upsert_session_with_steps(&detail.summary, &detail.steps);
                self.cache.insert(
                    path,
                    CachedFileEntry {
                        mtime_ms: mtime,
                        len,
                        detail,
                    },
                );
            }
        }

        if !new_alerts.is_empty() {
            for a in new_alerts.iter().rev() {
                self.recent_alerts.insert(0, a.clone());
            }
            self.recent_alerts.truncate(30);
        }
        self.initial_scan_done = true;

        let summaries = self.list_summaries();
        (summaries, new_alerts, health)
    }

    pub fn detect_alerts(
        prev: &SessionSummary,
        curr: &SessionSummary,
        settings: &AppSettings,
        out: &mut Vec<RoutingAlert>,
    ) {
        let now = chrono::Utc::now().timestamp_millis();
        let is_orch_handoff = curr.is_orchestrated
            && (curr.current_phase != prev.current_phase
                || curr.is_orchestrated_relay
                || prev.is_orchestrated_relay);
        if !is_orch_handoff
            && !prev.current_model.is_empty()
            && !curr.current_model.is_empty()
            && prev.current_model != curr.current_model
        {
            out.push(RoutingAlert {
                id: uuid::Uuid::new_v4().to_string(),
                session_id: curr.session_id.clone(),
                harness: curr.harness,
                kind: "model_switch".into(),
                title: format!("{} → {}", prev.current_model, curr.current_model),
                detail: format!("{} switched model route", curr.title),
                severity: "info".into(),
                timestamp_ms: now,
            });
        }
        if curr.compaction_count > prev.compaction_count {
            out.push(RoutingAlert {
                id: uuid::Uuid::new_v4().to_string(),
                session_id: curr.session_id.clone(),
                harness: curr.harness,
                kind: "compaction".into(),
                title: format!("Context Compacted (#{})", curr.compaction_count),
                detail: format!("{} evicted older context", curr.title),
                severity: "warn".into(),
                timestamp_ms: now,
            });
        }
        if curr.cache_cliff_count > prev.cache_cliff_count {
            out.push(RoutingAlert {
                id: uuid::Uuid::new_v4().to_string(),
                session_id: curr.session_id.clone(),
                harness: curr.harness,
                kind: "cache_cliff".into(),
                title: "Cache Cliff 缓存断崖失效".into(),
                detail: format!("{} hit rate dropped sharply", curr.title),
                severity: "warn".into(),
                timestamp_ms: now,
            });
        }
        if (!prev.is_route_mismatch && curr.is_route_mismatch)
            || curr.mismatch_step_count > prev.mismatch_step_count
        {
            out.push(RoutingAlert {
                id: uuid::Uuid::new_v4().to_string(),
                session_id: curr.session_id.clone(),
                harness: curr.harness,
                kind: "route_mismatch".into(),
                title: format!("路由偏离所选: {} → {}", curr.selected_model, curr.current_model),
                detail: curr.title.clone(),
                severity: "warn".into(),
                timestamp_ms: now,
            });
        }
        if prev.fill_pct < settings.critical_threshold_pct
            && curr.fill_pct >= settings.critical_threshold_pct
        {
            out.push(RoutingAlert {
                id: uuid::Uuid::new_v4().to_string(),
                session_id: curr.session_id.clone(),
                harness: curr.harness,
                kind: "threshold".into(),
                title: format!("Critical Context {:.1}%", curr.fill_pct),
                detail: format!("{} exceeded critical watermark", curr.title),
                severity: "critical".into(),
                timestamp_ms: now,
            });
        } else if prev.fill_pct < settings.warn_threshold_pct
            && curr.fill_pct >= settings.warn_threshold_pct
        {
            out.push(RoutingAlert {
                id: uuid::Uuid::new_v4().to_string(),
                session_id: curr.session_id.clone(),
                harness: curr.harness,
                kind: "threshold".into(),
                title: format!("High Context {:.1}%", curr.fill_pct),
                detail: format!("{} exceeded warning watermark", curr.title),
                severity: "warn".into(),
                timestamp_ms: now,
            });
        }
    }

    pub fn list_summaries(&self) -> Vec<SessionSummary> {
        let mut by_id: HashMap<String, SessionSummary> = HashMap::new();
        for c in self.cache.values() {
            let s = &c.detail.summary;
            by_id
                .entry(s.session_id.clone())
                .and_modify(|existing| {
                    if s.updated_at_ms > existing.updated_at_ms {
                        *existing = s.clone();
                    }
                })
                .or_insert_with(|| s.clone());
        }
        for p in self.proxy_sessions.values() {
            let s = &p.summary;
            by_id
                .entry(s.session_id.clone())
                .and_modify(|existing| {
                    if s.updated_at_ms > existing.updated_at_ms {
                        *existing = s.clone();
                    }
                })
                .or_insert_with(|| s.clone());
        }

        // Bidirectional Parent <-> Child linkage resolution
        let parent_child_pairs: Vec<(String, Vec<String>)> = by_id
            .iter()
            .filter(|(_, s)| !s.child_session_ids.is_empty())
            .map(|(id, s)| (id.clone(), s.child_session_ids.clone()))
            .collect();
        for (pid, children) in parent_child_pairs {
            for cid in children {
                if let Some(child) = by_id.get_mut(&cid) {
                    if child.parent_session_id.is_none() {
                        child.parent_session_id = Some(pid.clone());
                    }
                    child.is_subagent = true;
                }
            }
        }

        let child_parent_pairs: Vec<(String, String)> = by_id
            .iter()
            .filter_map(|(id, s)| s.parent_session_id.as_ref().map(|p| (id.clone(), p.clone())))
            .collect();
        for (cid, pid) in child_parent_pairs {
            if let Some(parent) = by_id.get_mut(&pid) {
                if !parent.child_session_ids.contains(&cid) {
                    parent.child_session_ids.push(cid);
                    parent.subagent_count = parent
                        .subagent_count
                        .max(parent.child_session_ids.len() as u32);
                }
            }
        }

        // Compute tree_total_cost_usd & tree_total_tokens (depth-bounded BFS)
        let snapshot: HashMap<String, (f64, u64, Vec<String>)> = by_id
            .iter()
            .map(|(id, s)| {
                let own_tokens =
                    s.total_uncached_input + s.total_cached_input + s.total_cache_write + s.total_output;
                (
                    id.clone(),
                    (s.estimated_cost_usd, own_tokens, s.child_session_ids.clone()),
                )
            })
            .collect();

        for (id, summary) in by_id.iter_mut() {
            let mut visited = HashSet::new();
            let mut queue = vec![(id.clone(), 0u8)];
            let mut sum_cost = 0.0;
            let mut sum_tokens = 0u64;
            while let Some((curr_id, depth)) = queue.pop() {
                if depth > 5 || !visited.insert(curr_id.clone()) {
                    continue;
                }
                if let Some((c, t, ch)) = snapshot.get(&curr_id) {
                    sum_cost += *c;
                    sum_tokens += *t;
                    for child in ch {
                        if !visited.contains(child) {
                            queue.push((child.clone(), depth + 1));
                        }
                    }
                }
            }
            summary.tree_total_cost_usd = sum_cost;
            summary.tree_total_tokens = sum_tokens;
        }

        let mut out: Vec<SessionSummary> = by_id.into_values().collect();
        out.sort_by(|a, b| {
            b.last_activity_ms
                .cmp(&a.last_activity_ms)
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });
        out
    }

    pub fn codex_active_thread_id(&self) -> Option<String> {
        self.client_meta.codex_active_thread_id.clone()
    }

    pub fn refresh_codex_view_times(&mut self, settings: &AppSettings) -> bool {
        let mut global = ClientMetadataCache::default();
        let roots = client_meta::candidate_codex_session_roots(settings);
        for base in roots.iter().filter_map(|root| root.parent()) {
            global.merge_codex_global_sqlite(client_meta::load_codex_global_sqlite_fast(base));
        }
        let mut changed = self.client_meta.codex_active_thread_id != global.codex_active_thread_id;
        self.client_meta.codex_active_thread_id = global.codex_active_thread_id;
        for entry in self.cache.values_mut() {
            let summary = &mut entry.detail.summary;
            if summary.harness != HarnessKind::Cdx {
                continue;
            }
            let Some(id) = summary.session_id.strip_prefix("cdx:") else {
                continue;
            };
            let base_id = id.split('_').next().unwrap_or(id);
            let Some(fresh) = global.codex_threads.get(base_id) else {
                continue;
            };
            let meta = self.client_meta.codex_threads.entry(base_id.to_string()).or_default();
            meta.last_viewed_ms = meta.last_viewed_ms.max(fresh.last_viewed_ms);
            meta.deleted |= fresh.deleted;
            if meta.title.is_empty() {
                meta.title.clone_from(&fresh.title);
            }
            let activity_ms = summary.updated_at_ms.max(meta.last_viewed_ms);
            changed |= summary.last_activity_ms != activity_ms || summary.is_archived != meta.deleted;
            summary.last_activity_ms = activity_ms;
            summary.is_archived = meta.deleted;
            if !summary.title_is_client_summary && !fresh.title.trim().is_empty() {
                let title = make_preview(fresh.title.trim(), 26);
                changed |= summary.title != title;
                summary.title = title;
            }
        }
        changed
    }

    pub fn refresh_agy_view_times(&mut self, agy_root: &Path) -> bool {
        let anns = client_meta::load_agy_annotations_fast(agy_root);
        if anns.is_empty() {
            return false;
        }
        let mut changed = false;
        for entry in self.cache.values_mut() {
            if entry.detail.summary.harness != HarnessKind::Agy {
                continue;
            }
            if let Some(raw_agy) = entry.detail.summary.session_id.strip_prefix("agy:") {
                if let Some((opt_title, viewed_ms, archived, _plan_exec)) = anns.get(raw_agy) {
                    let new_act = entry.detail.summary.updated_at_ms.max(*viewed_ms);
                    if entry.detail.summary.last_activity_ms != new_act {
                        entry.detail.summary.last_activity_ms = new_act;
                        changed = true;
                    }
                    if entry.detail.summary.is_archived != *archived {
                        entry.detail.summary.is_archived = *archived;
                        changed = true;
                    }
                    if !entry.detail.summary.title_is_client_summary {
                        if let Some(t) = opt_title {
                            let short_t = make_preview(t.trim(), 26);
                            if !short_t.is_empty() && entry.detail.summary.title != short_t {
                                entry.detail.summary.title = short_t;
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        changed
    }

    pub fn get_detail(
        &self,
        session_id: &str,
        settings: &AppSettings,
        pricing: &PricingResolver,
    ) -> Option<SessionDetail> {
        let mut detail = if let Some(p) = self.proxy_sessions.get(session_id) {
            p.clone()
        } else {
            let mut found = None;
            for c in self.cache.values() {
                if c.detail.summary.session_id == session_id {
                    if c.detail.summary.harness == HarnessKind::Dsh {
                        let p = Path::new(&c.detail.summary.source_path);
                        let dsh_root = Path::new(&settings.dsh_root);
                        if let Ok(full) = dsh::parse_dsh_projcache_with_meta(
                            p,
                            dsh_root,
                            pricing,
                            c.mtime_ms,
                            true,
                            &self.client_meta,
                        ) {
                            found = Some(full);
                            break;
                        }
                    }
                    found = Some(c.detail.clone());
                    break;
                }
            }
            found?
        };

        // Overlay resolved tree fields from list_summaries()
        if let Some(resolved) = self
            .list_summaries()
            .into_iter()
            .find(|s| s.session_id == session_id)
        {
            detail.summary.parent_session_id = resolved.parent_session_id;
            detail.summary.child_session_ids = resolved.child_session_ids;
            detail.summary.tree_total_cost_usd = resolved.tree_total_cost_usd;
            detail.summary.tree_total_tokens = resolved.tree_total_tokens;
            detail.summary.is_subagent = resolved.is_subagent;
            detail.summary.subagent_count = resolved.subagent_count;
        }

        Some(detail)
    }
}
