use crate::adapters::token_est::{make_preview, parse_rfc3339_ms};
use crate::models::AppSettings;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct AgySummaryMeta {
    pub title: String,
    pub cwd: String,
    pub parent_id: String,
    pub agent_name: String,
    pub last_viewed_ms: i64,
    pub archived: bool,
    pub plan_execute: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CodexThreadMeta {
    pub title: String,
    pub model: String,
    pub thread_source: String,
    pub deleted: bool,
    pub last_viewed_ms: i64,
    pub is_subagent: bool,
    pub cwd: String,
}

#[derive(Debug, Clone, Default)]
pub struct ClientMetadataCache {
    pub agy_summaries: HashMap<String, AgySummaryMeta>,
    pub agy_model_timeline: Vec<(i64, String)>,
    pub codex_threads: HashMap<String, CodexThreadMeta>,
    pub codex_active_thread_id: Option<String>,
    pub codex_default_model: String,
    pub dsh_default_model: String,
    pub dsh_model_versions: HashMap<String, String>,
    pub claude_default_model: String,
}

/// Converts AGY UI label like `"Gemini 4 Carbon (Medium)"` or `"Claude Opus 5.5 (Low)"`
/// into internal slug `"gemini-4-carbon-medium"` / `"claude-opus-5-5-low"`.
pub fn normalize_agy_model_label(label: &str) -> String {
    let cleaned = label
        .trim()
        .trim_end_matches('.')
        .trim()
        .to_lowercase()
        .replace(['(', ')'], "");
    if cleaned.is_empty() || cleaned == "none" {
        return String::new();
    }
    let replaced: String = cleaned
        .chars()
        .map(|c| if c == ' ' || c == '.' || c == '_' { '-' } else { c })
        .collect();
    // Collapse multiple dashes
    let mut out = String::with_capacity(replaced.len());
    let mut prev_dash = false;
    for ch in replaced.chars() {
        if ch == '-' {
            if !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        } else {
            out.push(ch);
            prev_dash = false;
        }
    }
    out.trim_matches('-').to_string()
}

pub fn extract_agy_model_changes_from_text(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let marker = "The user changed setting `Model Selection`";
    for line in text.lines() {
        if let Some(pos) = line.find(marker) {
            let after = &line[pos + marker.len()..];
            if let Some(to_pos) = after.find(" to ") {
                let rest = &after[to_pos + 4..];
                let end = rest.find(". ").unwrap_or(rest.len());
                let raw_label = rest[..end].trim().trim_end_matches('.');
                let norm = normalize_agy_model_label(raw_label);
                if !norm.is_empty() {
                    found.push(norm);
                }
            }
        }
    }
    found
}

/// Smart short fallback title (<= max_chars) when no client summary exists.
pub fn concise_short_title(raw: &str, max_chars: usize) -> String {
    let mut s = raw.to_string();
    if let Some(start) = s.find("<USER_REQUEST>") {
        let after = &s[start + "<USER_REQUEST>".len()..];
        if let Some(end) = after.find("</USER_REQUEST>") {
            s = after[..end].to_string();
        } else {
            s = after.to_string();
        }
    }
    // Strip markdown links [text](url) -> text
    while let Some(open) = s.find('[') {
        if let Some(mid) = s[open..].find("](") {
            let abs_mid = open + mid;
            if let Some(close) = s[abs_mid..].find(')') {
                let link_text = s[open + 1..abs_mid].to_string();
                s.replace_range(open..abs_mid + close + 1, &link_text);
                continue;
            }
        }
        break;
    }

    let mut collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    for prefix in [
        "你的任务：只读",
        "你的任务：",
        "请帮我",
        "帮我做下",
        "帮我",
        "写一个能",
        "写一个",
        "我想做一个",
        "我想",
        "我准备根据我目前的",
        "我准备",
        "我用",
    ] {
        if let Some(rest) = collapsed.strip_prefix(prefix) {
            collapsed = rest.trim_start().to_string();
            break;
        }
    }

    // Cut at first clause boundary if it gives a meaningful chunk (>= 5 chars)
    let clause_pos = collapsed.find(['，', '。', '；', ',', ';', '?', '？', '!', '！', '\n']);
    if let Some(pos) = clause_pos {
        let prefix = collapsed[..pos].trim();
        if prefix.chars().count() >= 5 {
            collapsed = prefix.to_string();
        }
    }

    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return "未命名会话".to_string();
    }
    make_preview(trimmed, max_chars)
}

fn decode_file_uri_to_path(uri_json: &str) -> String {
    let first = serde_json::from_str::<Vec<String>>(uri_json)
        .ok()
        .and_then(|v| v.into_iter().next())
        .unwrap_or_default();
    let Some(rest) = first.strip_prefix("file:///") else {
        return String::new();
    };
    let decoded = urlencoding::decode(rest)
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| rest.to_string());
    decoded.replace('/', "\\")
}

fn open_readonly_sqlite(db_path: &Path) -> Option<Connection> {
    if !db_path.exists() {
        return None;
    }
    if let Ok(c) = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        return Some(c);
    }
    // Fallback immutable URI if WAL file is locked
    let uri = format!(
        "file:{}?immutable=1",
        db_path.to_string_lossy().replace('\\', "/")
    );
    Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()
}

pub(crate) fn codex_home_from_env() -> Option<PathBuf> {
    let home = std::env::var("CODEX_HOME").ok()?;
    let home = home.trim();
    (!home.is_empty()).then(|| PathBuf::from(home))
}

pub(super) fn session_path_key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(
            strip_win_verbatim_prefix(&path.to_string_lossy())
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase(),
        )
    } else {
        path.to_path_buf()
    }
}

pub fn candidate_codex_session_roots(settings: &AppSettings) -> Vec<PathBuf> {
    let configured = (!settings.codex_root.trim().is_empty())
        .then(|| PathBuf::from(&settings.codex_root));
    let mut roots: Vec<_> = [
        dirs::home_dir().map(|home| home.join(".codex").join("sessions")),
        codex_home_from_env().map(|home| home.join("sessions")),
        configured.clone(),
    ]
    .into_iter()
    .flatten()
    .filter(|root| root.exists())
    .collect();
    if roots.is_empty() {
        roots.extend(configured);
    }
    let mut seen = HashSet::new();
    roots.reverse();
    roots.retain(|root| {
        let canonical = root.canonicalize().unwrap_or_else(|_| root.clone());
        seen.insert(session_path_key(&canonical))
    });
    roots.reverse();
    roots
}

pub fn strip_win_verbatim_prefix(p: &str) -> String {
    p.strip_prefix(r"\\?\").unwrap_or(p).to_string()
}

pub fn parse_codex_route_thread_id(raw_json_val: &str) -> Option<String> {
    let route = serde_json::from_str::<String>(raw_json_val)
        .unwrap_or_else(|_| raw_json_val.trim().trim_matches('"').to_string());
    let seg = route.rsplit('/').next()?;
    (seg.len() >= 16 && seg.contains('-')).then(|| seg.to_string())
}

type CodexGlobalState = (
    Option<String>,
    HashMap<String, i64>,
    HashMap<String, String>,
    HashSet<String>,
);

const CODEX_DELETED_KEY_PREFIX: &str = "codex-writing-block-deleted-thread-v1:";

pub fn load_codex_global_sqlite_fast(codex_base: &Path) -> CodexGlobalState {
    let mut state = CodexGlobalState::default();
    let Some(conn) = open_readonly_sqlite(&codex_base.join(".codex-global-state.sqlite")) else {
        return state;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT key, value FROM settings
         WHERE key IN ('desktop-last-route-v1', 'thread-user-activity-times-v1', 'thread-descriptions-v1')
         OR key LIKE 'codex-writing-block-deleted-thread-v1:%'",
    ) else {
        return state;
    };
    let Ok(rows) = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
    else {
        return state;
    };
    for (key, value) in rows.flatten() {
        match key.as_str() {
            "desktop-last-route-v1" => {
                if let Some(id) = parse_codex_route_thread_id(&value) {
                    state.0 = Some(id);
                }
            }
            "thread-user-activity-times-v1" => {
                if let Ok(times) = serde_json::from_str::<HashMap<String, Value>>(&value) {
                    for (key, time) in times {
                        if let Some(ms) = time.as_i64() {
                            let id = serde_json::from_str::<Vec<String>>(&key)
                                .ok()
                                .and_then(|mut parts| parts.pop())
                                .unwrap_or(key);
                            let entry = state.1.entry(id).or_default();
                            *entry = (*entry).max(ms);
                        }
                    }
                }
            }
            "thread-descriptions-v1" => {
                if let Ok(descriptions) = serde_json::from_str::<HashMap<String, Value>>(&value) {
                    state.2.extend(descriptions.into_iter().filter_map(|(id, desc)| {
                        let title = desc.as_str()?.trim();
                        (!title.is_empty()).then(|| (id, title.to_string()))
                    }));
                }
            }
            _ if value.trim() == "true" => {
                if let Some(id) = key.strip_prefix(CODEX_DELETED_KEY_PREFIX) {
                    state.3.insert(id.to_string());
                }
            }
            _ => {}
        }
    }
    state
}

pub fn parse_agy_annotation_pbtxt(raw: &str) -> (Option<String>, i64, bool, bool) {
    let mut title = None;
    if let Some(pos) = raw.find("title:\"") {
        let rest = &raw[pos + 7..];
        if let Some(end) = rest.find('"') {
            let t = rest[..end].trim().to_string();
            if !t.is_empty() {
                title = Some(t);
            }
        }
    }

    let mut last_viewed_ms = 0i64;
    if let Some(pos) = raw.find("last_user_view_time:{") {
        let rest = &raw[pos + "last_user_view_time:{".len()..];
        if let Some(end) = rest.find('}') {
            let block = &rest[..end];
            let mut seconds = 0i64;
            let mut nanos = 0i64;
            for tok in block.split_whitespace() {
                if let Some(s) = tok.strip_prefix("seconds:") {
                    seconds = s.parse::<i64>().unwrap_or(0);
                } else if let Some(n) = tok.strip_prefix("nanos:") {
                    nanos = n.parse::<i64>().unwrap_or(0);
                }
            }
            if seconds > 0 {
                last_viewed_ms = seconds.saturating_mul(1000).saturating_add(nanos / 1_000_000);
            }
        }
    }

    let archived = raw.contains("archived:true");
    let plan_execute = raw.contains("plan_execute:true");
    (title, last_viewed_ms, archived, plan_execute)
}

pub fn load_agy_annotations_fast(agy_root: &Path) -> HashMap<String, (Option<String>, i64, bool, bool)> {
    let mut out = HashMap::new();
    let Some(agy_base) = agy_root.parent() else {
        return out;
    };
    let ann_dir = agy_base.join("annotations");
    if !ann_dir.exists() {
        return out;
    }
    if let Ok(entries) = std::fs::read_dir(&ann_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) == Some("pbtxt") {
                if let Some(cid) = p.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        out.insert(cid.to_string(), parse_agy_annotation_pbtxt(&raw));
                    }
                }
            }
        }
    }
    out
}

fn load_codex_threads(codex_base: &Path, meta: &mut ClientMetadataCache) {
    let Some(conn) = open_readonly_sqlite(&codex_base.join("state_5.sqlite")) else {
        return;
    };
    let Ok(mut stmt) = conn
        .prepare(
            "SELECT id, COALESCE(NULLIF(TRIM(name), ''), NULLIF(TRIM(title), '')), model,
                    COALESCE(NULLIF(TRIM(thread_source), ''), source), cwd, archived,
                    updated_at, COALESCE(recency_at_ms, updated_at_ms, 0) FROM threads",
        )
        .or_else(|_| {
            conn.prepare("SELECT id, name, model, thread_source, NULL, 0, 0, 0 FROM threads")
        })
    else {
        return;
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<i64>>(5)?.unwrap_or(0),
            row.get::<_, Option<i64>>(6)?.unwrap_or(0),
            row.get::<_, i64>(7)?,
        ))
    }) else {
        return;
    };
    for (id, name, model, source, cwd, archived, updated_at_sec, recency_ms) in rows.flatten() {
        let entry = meta.codex_threads.entry(id).or_default();
        if let Some(name) = name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            entry.is_subagent |= name.eq_ignore_ascii_case("Guardian review");
            entry.title = name.to_string();
        }
        if let Some(model) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            entry.model = model.to_string();
        }
        if let Some(source) = source {
            let lower = source.to_ascii_lowercase();
            entry.is_subagent |= lower.contains("subagent") || lower.contains("guardian");
            entry.thread_source = source;
        }
        if let Some(cwd) = cwd.filter(|s| !s.trim().is_empty()) {
            entry.cwd = strip_win_verbatim_prefix(&cwd);
        }
        entry.deleted |= archived != 0;
        let db_ms = recency_ms.max(updated_at_sec.max(0).saturating_mul(1000));
        entry.last_viewed_ms = entry.last_viewed_ms.max(db_ms);
    }
}

pub fn load_client_metadata(settings: &AppSettings) -> ClientMetadataCache {
    let mut meta = ClientMetadataCache::default();

    // 1. AGY conversation_summaries.db + annotations + recent Model Selection timeline
    let agy_root = Path::new(&settings.agy_root);
    if let Some(agy_base) = agy_root.parent() {
        let db_path = agy_base.join("conversation_summaries.db");
        if let Some(conn) = open_readonly_sqlite(&db_path) {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT conversation_id, title, workspace_uris, parent_conversation_id, agent_name FROM conversation_summaries",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                }) {
                    for row in rows.flatten() {
                        meta.agy_summaries.insert(
                            row.0,
                            AgySummaryMeta {
                                title: row.1,
                                cwd: decode_file_uri_to_path(&row.2),
                                parent_id: row.3,
                                agent_name: row.4,
                                last_viewed_ms: 0,
                                archived: false,
                                plan_execute: false,
                            },
                        );
                    }
                }
            }
        }

        // Annotations pbtxt fallback titles, view timestamps, archive and plan_execute flags
        for (cid, (opt_title, viewed_ms, archived, plan_execute)) in load_agy_annotations_fast(agy_root) {
            let entry = meta.agy_summaries.entry(cid).or_default();
            if entry.title.is_empty() {
                if let Some(t) = opt_title {
                    entry.title = t;
                }
            }
            entry.last_viewed_ms = entry.last_viewed_ms.max(viewed_ms);
            if archived {
                entry.archived = true;
            }
            if plan_execute {
                entry.plan_execute = true;
            }
        }
    }

    // Collect AGY Model Selection timeline across recent brain transcripts
    if agy_root.exists() {
        if let Ok(entries) = std::fs::read_dir(agy_root) {
            for ent in entries.flatten() {
                let tp = ent.path().join(".system_generated").join("logs").join("transcript.jsonl");
                if tp.exists() {
                    if let Ok(f) = File::open(&tp) {
                        for line in BufReader::new(f).lines().flatten() {
                            if !line.contains("Model Selection") {
                                continue;
                            }
                            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                                let src = v.get("source").and_then(|x| x.as_str()).unwrap_or("");
                                if src != "USER_EXPLICIT" && src != "SYSTEM" {
                                    continue;
                                }
                                let ts = v
                                    .get("created_at")
                                    .and_then(|x| x.as_str())
                                    .and_then(parse_rfc3339_ms)
                                    .unwrap_or(0);
                                if let Some(c) = v.get("content").and_then(|x| x.as_str()) {
                                    for m in extract_agy_model_changes_from_text(c) {
                                        if ts > 0 {
                                            meta.agy_model_timeline.push((ts, m));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        meta.agy_model_timeline.sort_by_key(|x| x.0);
    }

    // 2. Codex configuration, thread index, and desktop state
    let codex_roots = candidate_codex_session_roots(settings);
    for codex_base in codex_roots.iter().filter_map(|root| root.parent()) {
        let cfg_path = codex_base.join("config.toml");
        if let Ok(raw) = std::fs::read_to_string(cfg_path) {
            for line in raw.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("model") {
                    let rest = rest.trim_start();
                    if let Some(val_part) = rest.strip_prefix('=') {
                        let m = val_part.trim().trim_matches('"').trim_matches('\'').to_string();
                        if !m.is_empty() {
                            meta.codex_default_model = m;
                            break;
                        }
                    }
                }
            }
        }

        let gstate_path = codex_base.join(".codex-global-state.json");
        if let Ok(raw) = std::fs::read_to_string(&gstate_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(atom) = v
                    .get("electron-persisted-atom-state")
                    .and_then(|x| x.as_object())
                {
                    if let Some(descs) = atom
                        .get("thread-descriptions-v1")
                        .and_then(|x| x.as_object())
                    {
                        for (tid, desc_val) in descs {
                            if let Some(desc) = desc_val.as_str() {
                                let t = desc.trim();
                                if !t.is_empty() {
                                    let entry = meta.codex_threads.entry(tid.clone()).or_default();
                                    entry.title = t.to_string();
                                }
                            }
                        }
                    }
                    for (k, val) in atom {
                        if let Some(tid) = k.strip_prefix(CODEX_DELETED_KEY_PREFIX) {
                            if val.as_bool() == Some(true) {
                                meta.codex_threads.entry(tid.to_string()).or_default().deleted = true;
                            }
                        }
                    }
                }
            }
        }
        meta.merge_codex_global_sqlite(load_codex_global_sqlite_fast(codex_base));
        load_codex_threads(codex_base, &mut meta);
        let idx_path = codex_base.join("session_index.jsonl");
        if let Ok(f) = File::open(idx_path) {
            for line in BufReader::new(f).lines().flatten() {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if let (Some(id), Some(name)) = (
                        v.get("id").and_then(|x| x.as_str()),
                        v.get("thread_name").and_then(|x| x.as_str()),
                    ) {
                        if !name.trim().is_empty() {
                            let entry = meta.codex_threads.entry(id.to_string()).or_default();
                            entry.title = name.trim().to_string();
                        }
                    }
                }
            }
        }
    }
    for entry in meta.codex_threads.values_mut() {
        entry.is_subagent |= entry.title.eq_ignore_ascii_case("Guardian review");
    }

    // 3. DSH cordis.patch.yml default model
    let dsh_root = Path::new(&settings.dsh_root);
    let patch_path = dsh_root.join("profiles").join("desktop").join("cordis.patch.yml");
    if let Ok(raw) = std::fs::read_to_string(patch_path) {
        let mut in_default_model = false;
        for line in raw.lines() {
            let t = line.trim();
            if t.contains("agent-default-model") {
                in_default_model = true;
                continue;
            }
            if in_default_model {
                if t.starts_with("- id:") {
                    break;
                }
                if let Some(rest) = t.strip_prefix("model:") {
                    let m = rest.trim().trim_matches('"').trim_matches('\'').to_string();
                    if !m.is_empty() {
                        meta.dsh_default_model = m;
                        break;
                    }
                }
            }
        }
    }

    // 3b. DSH model_sniffer.json live version/badge map
    let sniffer_path = dsh_root.join("storages").join("model_sniffer.json");
    if let Ok(raw) = std::fs::read_to_string(sniffer_path) {
        meta.dsh_model_versions = parse_dsh_model_sniffer_json(&raw);
    }

    // 4. Claude Code ~/.claude/settings.json model
    let claude_root = Path::new(&settings.claude_root);
    if let Some(claude_base) = claude_root.parent() {
        let s_path = claude_base.join("settings.json");
        if let Ok(raw) = std::fs::read_to_string(s_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(m) = v.get("model").and_then(|x| x.as_str()) {
                    meta.claude_default_model = m.trim().to_string();
                }
            }
        }
    }

    meta
}

impl ClientMetadataCache {
    pub(super) fn merge_codex_global_sqlite(
        &mut self,
        (active, view_times, descriptions, deleted): CodexGlobalState,
    ) {
        if active.is_some() {
            self.codex_active_thread_id = active;
        }
        for (id, ms) in view_times {
            let entry = self.codex_threads.entry(id).or_default();
            entry.last_viewed_ms = entry.last_viewed_ms.max(ms);
        }
        for (id, title) in descriptions {
            self.codex_threads.entry(id).or_default().title = title;
        }
        for id in deleted {
            self.codex_threads.entry(id).or_default().deleted = true;
        }
    }

    pub fn agy_model_at(&self, started_ms: i64) -> Option<String> {
        if self.agy_model_timeline.is_empty() {
            return None;
        }
        let mut best: Option<&str> = None;
        for (ts, m) in &self.agy_model_timeline {
            if *ts <= started_ms {
                best = Some(m.as_str());
            } else {
                break;
            }
        }
        best.map(String::from)
            .or_else(|| self.agy_model_timeline.last().map(|x| x.1.clone()))
    }

    pub fn resolve_dsh_model(&self, model: &str) -> String {
        let trimmed = model.trim();
        if let Some(resolved) = self.dsh_model_versions.get(trimmed) {
            return resolved.clone();
        }
        model.to_string()
    }
}

fn extract_badge_text(badge: &Value) -> Option<String> {
    let text = badge.get("text")?;
    if let Some(s) = text.as_str() {
        let t = s.trim();
        return (!t.is_empty()).then(|| t.to_string());
    }
    let obj = text.as_object()?;
    if let Some(en) = obj.get("en").and_then(|v| v.as_str()) {
        let t = en.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    obj.values()
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .find(|t| !t.is_empty())
        .map(String::from)
}

/// Parses `~/.dsh/storages/model_sniffer.json` into a `model_id -> versioned_id` map.
pub fn parse_dsh_model_sniffer_json(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return out;
    };
    let Some(models) = root.get("models").and_then(|v| v.as_object()) else {
        return out;
    };
    for (key, entry) in models {
        let id = entry
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(key)
            .trim();
        if id.is_empty() {
            continue;
        }
        if let Some(resp_model) = entry.get("responseModel").and_then(|v| v.as_str()) {
            let rm = resp_model.trim();
            if !rm.is_empty() && rm != id {
                out.insert(id.to_string(), rm.to_string());
                continue;
            }
        }
        if let Some(badge) = entry.get("badge") {
            if let Some(badge_text) = extract_badge_text(badge) {
                if !id.ends_with(&badge_text) {
                    out.insert(id.to_string(), format!("{id}-{badge_text}"));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dsh_model_sniffer_badges_and_response_model() {
        let raw = r#"{
            "updatedAtMs": 1797590378081,
            "models": {
                "deepseek-flash": {
                    "id": "deepseek-flash",
                    "name": "DeepSeek-V4.1-Flash",
                    "badge": { "text": "1214", "tone": "info" },
                    "responseModel": "deepseek-flash"
                },
                "deepseek-v4-pro": {
                    "id": "deepseek-v4-pro",
                    "name": "DeepSeek-V4-Pro",
                    "badge": null,
                    "responseModel": null
                },
                "deepseek-loc": {
                    "id": "deepseek-loc",
                    "badge": { "text": { "zh": "新版", "en": "0120" }, "tone": "info" },
                    "responseModel": null
                },
                "deepseek-routed": {
                    "id": "deepseek-routed",
                    "badge": { "text": "ignored", "tone": "neutral" },
                    "responseModel": "deepseek-routed-0201"
                }
            }
        }"#;
        let map = parse_dsh_model_sniffer_json(raw);
        assert_eq!(
            map.get("deepseek-flash").map(String::as_str),
            Some("deepseek-flash-1214")
        );
        assert_eq!(map.get("deepseek-v4-pro"), None);
        assert_eq!(
            map.get("deepseek-loc").map(String::as_str),
            Some("deepseek-loc-0120")
        );
        assert_eq!(
            map.get("deepseek-routed").map(String::as_str),
            Some("deepseek-routed-0201")
        );
    }
}
