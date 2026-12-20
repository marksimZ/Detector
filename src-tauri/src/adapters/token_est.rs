use tiktoken_rs::o200k_base_singleton;

fn floor_char_boundary(s: &str, max_byte: usize) -> usize {
    if max_byte >= s.len() {
        return s.len();
    }
    let mut i = max_byte;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char_boundary(s: &str, min_byte: usize) -> usize {
    if min_byte >= s.len() {
        return s.len();
    }
    let mut i = min_byte;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Exact BPE token count via o200k_base up to 32 KB; sampled BPE scaling for huge blobs.
pub fn estimate_tokens(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    let bpe = o200k_base_singleton();
    if text.len() <= 32_768 {
        return bpe.encode_ordinary(text).len().max(1) as u64;
    }

    let head_end = floor_char_boundary(text, 12_288);
    let tail_start = ceil_char_boundary(text, text.len().saturating_sub(12_288));
    let head = &text[..head_end];
    let tail = &text[tail_start..];
    let sample_bytes = (head.len() + tail.len()).max(1);
    let sample_tokens =
        (bpe.encode_ordinary(head).len() + bpe.encode_ordinary(tail).len()).max(1);
    let scaled = (sample_tokens as f64) * (text.len() as f64 / sample_bytes as f64);
    scaled.ceil().max(1.0) as u64
}

pub fn make_preview(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    format!("{prefix}…")
}

pub fn clean_title(text: &str, max_chars: usize) -> String {
    let mut s = text.to_string();
    if let Some(start) = s.find("<USER_REQUEST>") {
        let after = &s[start + "<USER_REQUEST>".len()..];
        if let Some(end) = after.find("</USER_REQUEST>") {
            s = after[..end].to_string();
        } else {
            s = after.to_string();
        }
    }
    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return "Untitled Session".to_string();
    }
    make_preview(trimmed, max_chars)
}

pub fn parse_rfc3339_ms(ts: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|dt| dt.timestamp_millis())
}
