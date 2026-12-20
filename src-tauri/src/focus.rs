use crate::models::{HarnessKind, SessionSummary};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindowInfo {
    pub pid: u32,
    pub exe_path: String,
    pub exe_name: String,
    pub window_title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForegroundClass {
    SelfDetector,
    Harness(HarnessKind),
    IdeOrTerminal,
    Other,
}

#[cfg(target_os = "windows")]
mod win32 {
    use super::ForegroundWindowInfo;
    use std::path::Path;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowTextW(hwnd: isize, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> isize;
        fn QueryFullProcessImageNameW(
            h_process: isize,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    pub fn query_foreground_window() -> Option<ForegroundWindowInfo> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd == 0 {
                return None;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }

            let mut title_buf = [0u16; 512];
            let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
            let window_title = if title_len > 0 {
                String::from_utf16_lossy(&title_buf[..title_len as usize])
            } else {
                String::new()
            };

            let mut exe_path = String::new();
            let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if proc_handle != 0 {
                let mut path_buf = [0u16; 1024];
                let mut size = path_buf.len() as u32;
                if QueryFullProcessImageNameW(proc_handle, 0, path_buf.as_mut_ptr(), &mut size) != 0
                    && size > 0
                {
                    exe_path = String::from_utf16_lossy(&path_buf[..size as usize]);
                }
                CloseHandle(proc_handle);
            }

            let exe_name = Path::new(&exe_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();

            Some(ForegroundWindowInfo {
                pid,
                exe_path,
                exe_name,
                window_title,
            })
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win32 {
    use super::ForegroundWindowInfo;
    pub fn query_foreground_window() -> Option<ForegroundWindowInfo> {
        None
    }
}

pub fn query_foreground_window() -> Option<ForegroundWindowInfo> {
    win32::query_foreground_window()
}

pub fn classify_foreground_window(info: &ForegroundWindowInfo) -> ForegroundClass {
    let exe_name = info.exe_name.to_lowercase();
    let exe_path = info.exe_path.to_lowercase();
    let title = info.window_title.trim().to_lowercase();

    if exe_name == "detector.exe" {
        return ForegroundClass::SelfDetector;
    }

    if exe_name.contains("antigravity")
        || exe_path.contains("\\antigravity\\")
        || exe_path.contains("/antigravity/")
        || title.ends_with("- antigravity")
        || title == "antigravity"
    {
        return ForegroundClass::Harness(HarnessKind::Agy);
    }

    if exe_name == "codex.exe"
        || exe_name.starts_with("codex-")
        || exe_name == "chatgpt.exe"
        || exe_path.contains("openai.codex")
        || exe_path.contains("\\openai\\codex\\")
        || exe_path.contains("/openai/codex/")
        || title == "codex"
        || title.ends_with("- codex")
        || title.starts_with("codex -")
    {
        return ForegroundClass::Harness(HarnessKind::Cdx);
    }

    if exe_name.contains("deepseek harness")
        || exe_name == "dsh.exe"
        || exe_path.contains("\\dsh\\")
        || exe_path.contains("/dsh/")
        || title.contains("deepseek harness")
    {
        return ForegroundClass::Harness(HarnessKind::Dsh);
    }

    if matches!(
        exe_name.as_str(),
        "msedge.exe" | "chrome.exe" | "brave.exe" | "firefox.exe" | "arc.exe"
    ) && (title.contains("deepseek harness")
        || title.starts_with("dsh ")
        || title.contains(" - dsh")
        || title.contains("dsh web"))
    {
        return ForegroundClass::Harness(HarnessKind::Dsh);
    }

    if exe_name == "claude.exe"
        || exe_path.contains("\\claude\\")
        || exe_path.contains("/claude/")
        || title.contains("claude code")
        || title.starts_with("claude ")
        || title.ends_with("- claude")
    {
        return ForegroundClass::Harness(HarnessKind::Clc);
    }

    if exe_name == "gemini.exe" || title.contains("gemini cli") {
        return ForegroundClass::Harness(HarnessKind::Gem);
    }

    if matches!(
        exe_name.as_str(),
        "code.exe"
            | "cursor.exe"
            | "windsurf.exe"
            | "windowsterminal.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "cmd.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "mintty.exe"
    ) {
        if title.contains("claude") {
            return ForegroundClass::Harness(HarnessKind::Clc);
        }
        if title.contains("codex") {
            return ForegroundClass::Harness(HarnessKind::Cdx);
        }
        if title.contains("gemini") {
            return ForegroundClass::Harness(HarnessKind::Gem);
        }
        if title.contains("deepseek harness") || title.contains("dsh") {
            return ForegroundClass::Harness(HarnessKind::Dsh);
        }
        return ForegroundClass::IdeOrTerminal;
    }

    ForegroundClass::Other
}

fn is_empty_or_generic_cwd(cwd: &str) -> bool {
    let lower = cwd.trim().to_lowercase();
    lower.is_empty()
        || matches!(
            lower.as_str(),
            "antigravity workspace"
                | "codex workspace"
                | "dsh workspace"
                | "claude workspace"
                | "gemini cli workspace"
        )
}

fn leaf_folder_lower(cwd: &str) -> Option<String> {
    if is_empty_or_generic_cwd(cwd) {
        return None;
    }
    let trimmed = cwd.trim().trim_end_matches(['\\', '/']);
    let leaf = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_lowercase();
    if leaf.chars().count() < 3 || matches!(leaf.as_str(), "users" | "vibecoding") {
        return None;
    }
    Some(leaf)
}

fn contains_token_or_phrase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let is_ascii_word = needle.chars().all(|c| c.is_ascii_alphanumeric());
    if !is_ascii_word {
        return haystack.contains(needle);
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .map(|c| !c.is_ascii_alphanumeric())
            .unwrap_or(true);
        let after_ok = haystack[end..]
            .chars()
            .next()
            .map(|c| !c.is_ascii_alphanumeric())
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
        if start >= haystack.len() {
            break;
        }
    }
    false
}

fn cwd_matches_window_title(cwd: &str, session_title: &str, window_title_lower: &str) -> bool {
    if window_title_lower.is_empty() {
        return false;
    }
    if let Some(leaf) = leaf_folder_lower(cwd) {
        if contains_token_or_phrase(window_title_lower, &leaf) {
            return true;
        }
    }
    let st = session_title.trim().to_lowercase();
    if st.chars().count() >= 4 && window_title_lower.contains(&st) {
        return true;
    }
    false
}

fn effective_activity_ms(session: &SessionSummary, all_sessions: &[SessionSummary]) -> i64 {
    let mut best = session.last_activity_ms.max(session.updated_at_ms);
    for other in all_sessions {
        if session.child_session_ids.contains(&other.session_id)
            || other.parent_session_id.as_deref() == Some(session.session_id.as_str())
        {
            best = best.max(other.last_activity_ms).max(other.updated_at_ms);
        }
    }
    best
}

pub fn pick_best_for_harness<'a>(
    all_sessions: &'a [SessionSummary],
    harness: Option<HarnessKind>,
    window_title: &str,
) -> Option<&'a SessionSummary> {
    if all_sessions.is_empty() {
        return None;
    }

    let pool_harness: Vec<&SessionSummary> = match harness {
        Some(h) => all_sessions.iter().filter(|s| s.harness == h).collect(),
        None => all_sessions.iter().collect(),
    };
    if pool_harness.is_empty() {
        return None;
    }

    let non_archived: Vec<&SessionSummary> = pool_harness
        .iter()
        .copied()
        .filter(|s| !s.is_archived)
        .collect();
    let stage1 = if non_archived.is_empty() {
        pool_harness
    } else {
        non_archived
    };

    let main_only: Vec<&SessionSummary> = stage1
        .iter()
        .copied()
        .filter(|s| !s.is_subagent)
        .collect();
    let candidates = if main_only.is_empty() {
        stage1
    } else {
        main_only
    };

    let best_by_activity = |slice: &[&'a SessionSummary]| -> Option<&'a SessionSummary> {
        slice
            .iter()
            .copied()
            .max_by_key(|s| (effective_activity_ms(s, all_sessions), s.updated_at_ms))
    };

    let best_any = best_by_activity(&candidates)?;
    let title_lower = window_title.trim().to_lowercase();
    if !title_lower.is_empty() {
        let matched: Vec<&SessionSummary> = candidates
            .iter()
            .copied()
            .filter(|s| cwd_matches_window_title(&s.cwd, &s.title, &title_lower))
            .collect();
        if let Some(best_match) = best_by_activity(&matched) {
            if is_empty_or_generic_cwd(&best_any.cwd)
                && effective_activity_ms(best_any, all_sessions)
                    > effective_activity_ms(best_match, all_sessions)
            {
                return Some(best_any);
            }
            return Some(best_match);
        }
    }

    Some(best_any)
}

#[derive(Debug, Default)]
pub struct FocusTracker {
    pub last_active_harness: Option<HarnessKind>,
    pub active_session_id: Option<String>,
    pub preferred_cdx_thread_id: Option<String>,
    pub dashboard_selected_id: Option<String>,
    pub foreground_app: String,
}

impl FocusTracker {
    fn pick_codex<'a>(
        &self,
        sessions: &'a [SessionSummary],
        title: &str,
    ) -> Option<&'a SessionSummary> {
        if let Some(tid) = &self.preferred_cdx_thread_id {
            let preferred_id = format!("cdx:{tid}");
            let matches_preferred = |s: &SessionSummary| {
                s.session_id
                    .strip_prefix(&preferred_id)
                    .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('_'))
            };
            let title_lower = title.trim().to_lowercase();
            let explicitly_matches_other = !matches!(title_lower.as_str(), "" | "codex" | "chatgpt")
                && sessions.iter().any(|s| {
                    s.harness == HarnessKind::Cdx
                        && !s.is_archived
                        && !s.is_subagent
                        && !matches_preferred(s)
                        && cwd_matches_window_title(&s.cwd, &s.title, &title_lower)
                });
            if !explicitly_matches_other {
                if let Some(preferred) = sessions
                    .iter()
                    .filter(|s| {
                        s.harness == HarnessKind::Cdx && !s.is_archived && matches_preferred(s)
                    })
                    .max_by_key(|s| s.updated_at_ms)
                {
                    return Some(preferred);
                }
            }
        }
        pick_best_for_harness(sessions, Some(HarnessKind::Cdx), title)
    }

    pub fn resolve(
        &mut self,
        fg: Option<&ForegroundWindowInfo>,
        sessions: &[SessionSummary],
    ) -> bool {
        let prev_sid = self.active_session_id.clone();
        let prev_harness = self.last_active_harness;
        if let Some(info) = fg {
            if !info.exe_name.is_empty() {
                self.foreground_app = info.exe_name.clone();
            }
        }

        let title = fg.map(|f| f.window_title.as_str()).unwrap_or("");
        match fg.map(classify_foreground_window) {
            Some(ForegroundClass::Harness(h)) => {
                self.dashboard_selected_id = None;
                self.last_active_harness = Some(h);
                let chosen = if h == HarnessKind::Cdx {
                    self.pick_codex(sessions, title)
                } else {
                    pick_best_for_harness(sessions, Some(h), title)
                };
                self.active_session_id = chosen
                    .or_else(|| pick_best_for_harness(sessions, None, ""))
                    .map(|s| s.session_id.clone());
            }
            Some(ForegroundClass::IdeOrTerminal) => {
                self.dashboard_selected_id = None;
                let title_lower = fg
                    .map(|f| f.window_title.trim().to_lowercase())
                    .unwrap_or_default();
                let ide_matched = if !title_lower.is_empty() {
                    sessions
                        .iter()
                        .filter(|s| {
                            !s.is_archived
                                && !s.is_subagent
                                && cwd_matches_window_title(&s.cwd, &s.title, &title_lower)
                        })
                        .max_by_key(|s| (effective_activity_ms(s, sessions), s.updated_at_ms))
                } else {
                    None
                };
                if let Some(m) = ide_matched {
                    self.last_active_harness = Some(m.harness);
                    self.active_session_id = Some(m.session_id.clone());
                } else {
                    let chosen = pick_best_for_harness(sessions, self.last_active_harness, "")
                        .or_else(|| pick_best_for_harness(sessions, None, ""));
                    if let Some(c) = chosen {
                        self.last_active_harness = Some(c.harness);
                        self.active_session_id = Some(c.session_id.clone());
                    } else {
                        self.active_session_id = None;
                    }
                }
            }
            Some(ForegroundClass::SelfDetector) => {
                if let Some(sel) = self.dashboard_selected_id.clone() {
                    if let Some(found) = sessions.iter().find(|s| s.session_id == sel) {
                        self.active_session_id = Some(found.session_id.clone());
                        self.last_active_harness = Some(found.harness);
                    }
                } else if self.last_active_harness == Some(HarnessKind::Cdx) {
                    self.active_session_id = self
                        .pick_codex(sessions, title)
                        .or_else(|| pick_best_for_harness(sessions, None, ""))
                        .map(|s| s.session_id.clone());
                } else if let Some(curr_sid) = &self.active_session_id {
                    if !sessions.iter().any(|s| &s.session_id == curr_sid) {
                        let chosen = pick_best_for_harness(sessions, self.last_active_harness, "")
                            .or_else(|| pick_best_for_harness(sessions, None, ""));
                        self.active_session_id = chosen.map(|s| s.session_id.clone());
                    }
                } else {
                    let chosen = pick_best_for_harness(sessions, None, "");
                    if let Some(c) = chosen {
                        self.last_active_harness = Some(c.harness);
                        self.active_session_id = Some(c.session_id.clone());
                    }
                }
            }
            Some(ForegroundClass::Other) | None => {
                let sticky = if self.last_active_harness == Some(HarnessKind::Cdx) {
                    self.pick_codex(sessions, title)
                } else {
                    pick_best_for_harness(sessions, self.last_active_harness, "")
                };
                let chosen = sticky
                    .or_else(|| pick_best_for_harness(sessions, None, ""));
                if let Some(c) = chosen {
                    if self.last_active_harness.is_none() {
                        self.last_active_harness = Some(c.harness);
                    }
                    self.active_session_id = Some(c.session_id.clone());
                } else {
                    self.active_session_id = None;
                }
            }
        }

        prev_sid != self.active_session_id || prev_harness != self.last_active_harness
    }
}
