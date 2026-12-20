use crate::models::ModelCatalogEntry;
use std::collections::HashMap;
use std::path::Path;

pub fn default_catalog_entries() -> Vec<ModelCatalogEntry> {
    let now = chrono::Utc::now().timestamp();
    let mut entries = vec![
        // Gemini 4 family (AGY)
        ModelCatalogEntry {
            model_pattern: "gemini-4-carbon-medium".into(),
            display_name: "Gemini 4 Carbon (Medium)".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 1.25,
            cache_read_price_per_m: 0.31,
            cache_write_price_per_m: 1.25,
            output_price_per_m: 10.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gemini-4-carbon-low".into(),
            display_name: "Gemini 4 Carbon (Low)".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 0.60,
            cache_read_price_per_m: 0.15,
            cache_write_price_per_m: 0.60,
            output_price_per_m: 4.5,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gemini-4-hydrogen-*".into(),
            display_name: "Gemini 4 Hydrogen".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 1.25,
            cache_read_price_per_m: 0.31,
            cache_write_price_per_m: 1.25,
            output_price_per_m: 10.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gemini-4-neon-*".into(),
            display_name: "Gemini 4 Neon".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 0.30,
            cache_read_price_per_m: 0.075,
            cache_write_price_per_m: 0.30,
            output_price_per_m: 2.5,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gemini-4-*".into(),
            display_name: "Gemini 4 Series".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 1.25,
            cache_read_price_per_m: 0.31,
            cache_write_price_per_m: 1.25,
            output_price_per_m: 10.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gemini-2.5-pro*".into(),
            display_name: "Gemini 2.5 Pro".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 1.25,
            cache_read_price_per_m: 0.31,
            cache_write_price_per_m: 1.25,
            output_price_per_m: 10.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gemini-2.5-flash*".into(),
            display_name: "Gemini 2.5 Flash".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            input_price_per_m: 0.15,
            cache_read_price_per_m: 0.0375,
            cache_write_price_per_m: 0.15,
            output_price_per_m: 0.60,
            updated_at: now,
        },
        // Claude family
        ModelCatalogEntry {
            model_pattern: "claude-opus-5-5-*".into(),
            display_name: "Claude Opus 5.5".into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            input_price_per_m: 15.0,
            cache_read_price_per_m: 1.50,
            cache_write_price_per_m: 18.75,
            output_price_per_m: 75.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "claude-opus-4-*".into(),
            display_name: "Claude Opus 4".into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            input_price_per_m: 15.0,
            cache_read_price_per_m: 1.50,
            cache_write_price_per_m: 18.75,
            output_price_per_m: 75.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "claude-sonnet-*".into(),
            display_name: "Claude Sonnet".into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            input_price_per_m: 3.0,
            cache_read_price_per_m: 0.30,
            cache_write_price_per_m: 3.75,
            output_price_per_m: 15.0,
            updated_at: now,
        },
        // OpenAI / Codex family
        ModelCatalogEntry {
            model_pattern: "gpt-6-astra*".into(),
            display_name: "GPT-6 Astra".into(),
            provider: "openai".into(),
            context_window: 272_000,
            input_price_per_m: 2.50,
            cache_read_price_per_m: 0.25,
            cache_write_price_per_m: 2.50,
            output_price_per_m: 15.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gpt-reserve*".into(),
            display_name: "GPT Reserve".into(),
            provider: "openai".into(),
            context_window: 272_000,
            input_price_per_m: 2.50,
            cache_read_price_per_m: 0.25,
            cache_write_price_per_m: 2.50,
            output_price_per_m: 15.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gpt-5.6-*".into(),
            display_name: "GPT-5.6 Series".into(),
            provider: "openai".into(),
            context_window: 272_000,
            input_price_per_m: 2.00,
            cache_read_price_per_m: 0.20,
            cache_write_price_per_m: 2.00,
            output_price_per_m: 10.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gpt-5.5*".into(),
            display_name: "GPT-5.5".into(),
            provider: "openai".into(),
            context_window: 272_000,
            input_price_per_m: 1.75,
            cache_read_price_per_m: 0.175,
            cache_write_price_per_m: 1.75,
            output_price_per_m: 8.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "codex-auto-review".into(),
            display_name: "Codex Auto Review".into(),
            provider: "openai".into(),
            context_window: 272_000,
            input_price_per_m: 1.50,
            cache_read_price_per_m: 0.15,
            cache_write_price_per_m: 1.50,
            output_price_per_m: 6.0,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "gpt-4o*".into(),
            display_name: "GPT-4o".into(),
            provider: "openai".into(),
            context_window: 128_000,
            input_price_per_m: 2.50,
            cache_read_price_per_m: 1.25,
            cache_write_price_per_m: 2.50,
            output_price_per_m: 10.0,
            updated_at: now,
        },
        // DeepSeek family
        ModelCatalogEntry {
            model_pattern: "deepseek-flash*".into(),
            display_name: "DeepSeek Flash".into(),
            provider: "deepseek".into(),
            context_window: 1_048_576,
            input_price_per_m: 0.28,
            cache_read_price_per_m: 0.028,
            cache_write_price_per_m: 0.28,
            output_price_per_m: 0.42,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "deepseek-reasoner*".into(),
            display_name: "DeepSeek Reasoner".into(),
            provider: "deepseek".into(),
            context_window: 131_072,
            input_price_per_m: 0.55,
            cache_read_price_per_m: 0.14,
            cache_write_price_per_m: 0.55,
            output_price_per_m: 2.19,
            updated_at: now,
        },
        ModelCatalogEntry {
            model_pattern: "deepseek-chat*".into(),
            display_name: "DeepSeek Chat".into(),
            provider: "deepseek".into(),
            context_window: 131_072,
            input_price_per_m: 0.27,
            cache_read_price_per_m: 0.07,
            cache_write_price_per_m: 0.27,
            output_price_per_m: 1.10,
            updated_at: now,
        },
    ];
    entries.extend(default_codex_6_entries(now));
    entries
}

pub(crate) fn default_codex_6_entries(now: i64) -> [ModelCatalogEntry; 3] {
    [
        ("gpt-6.2-*", "GPT-6.2 Series"),
        ("gpt-6.1-*", "GPT-6.1 Series"),
        ("gpt-6-*", "GPT-6 Series"),
    ]
    .map(|(pattern, display_name)| ModelCatalogEntry {
        model_pattern: pattern.into(),
        display_name: display_name.into(),
        provider: "openai".into(),
        context_window: 272_000,
        input_price_per_m: 2.50,
        cache_read_price_per_m: 0.25,
        cache_write_price_per_m: 2.50,
        output_price_per_m: 15.0,
        updated_at: now,
    })
}

#[derive(Clone)]
pub struct PricingResolver {
    entries: Vec<ModelCatalogEntry>,
    codex_cache: HashMap<String, u64>,
}

impl PricingResolver {
    pub fn new(entries: Vec<ModelCatalogEntry>, codex_models_cache_path: Option<&Path>) -> Self {
        let mut codex_cache = HashMap::new();
        if let Some(p) = codex_models_cache_path {
            if let Ok(raw) = std::fs::read_to_string(p) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let arr = val
                        .as_array()
                        .or_else(|| val.get("models").and_then(|m| m.as_array()));
                    if let Some(items) = arr {
                        for item in items {
                            let slug = item
                                .get("slug")
                                .or_else(|| item.get("id"))
                                .and_then(|s| s.as_str());
                            let ctx = item.get("context_window").and_then(|c| c.as_u64());
                            if let (Some(s), Some(c)) = (slug, ctx) {
                                if c > 0 {
                                    codex_cache.insert(s.to_lowercase(), c);
                                }
                            }
                        }
                    }
                }
            }
        }
        Self {
            entries,
            codex_cache,
        }
    }

    pub fn match_entry(&self, model: &str) -> Option<&ModelCatalogEntry> {
        let lower = model.trim().to_lowercase();
        if lower.is_empty() {
            return None;
        }
        // 1. Exact match first
        if let Some(exact) = self
            .entries
            .iter()
            .find(|e| e.model_pattern.to_lowercase() == lower)
        {
            return Some(exact);
        }
        // 2. Wildcard prefix match (longest pattern wins)
        let mut best: Option<(&ModelCatalogEntry, usize)> = None;
        for e in &self.entries {
            let pat = e.model_pattern.to_lowercase();
            if let Some(prefix) = pat.strip_suffix('*') {
                if lower.starts_with(prefix) {
                    let score = prefix.len();
                    if best.map(|b| score > b.1).unwrap_or(true) {
                        best = Some((e, score));
                    }
                }
            } else if lower.contains(&pat) {
                let score = pat.len();
                if best.map(|b| score > b.1).unwrap_or(true) {
                    best = Some((e, score));
                }
            }
        }
        best.map(|b| b.0)
    }

    pub fn resolve_context_window(&self, model: &str, reported_ctx: Option<u64>) -> u64 {
        if let Some(c) = reported_ctx {
            if c > 0 {
                return c;
            }
        }
        let lower = model.trim().to_lowercase();
        if let Some(c) = self.codex_cache.get(&lower) {
            return *c;
        }
        if let Some(entry) = self.match_entry(model) {
            return entry.context_window;
        }
        if lower.contains("gemini") || lower.contains("deepseek-flash") {
            1_048_576
        } else if lower.contains("claude") {
            200_000
        } else if lower.contains("gpt-5") || lower.contains("gpt-6") || lower.contains("codex") {
            272_000
        } else {
            128_000
        }
    }

    pub fn compute_cost_usd(
        &self,
        model: &str,
        uncached_input: u64,
        cached_input: u64,
        cache_write: u64,
        output: u64,
    ) -> f64 {
        let (in_p, cr_p, cw_p, out_p) = if let Some(entry) = self.match_entry(model) {
            (
                entry.input_price_per_m,
                entry.cache_read_price_per_m,
                entry.cache_write_price_per_m,
                entry.output_price_per_m,
            )
        } else {
            // Sensible fallback rate
            (1.50, 0.25, 1.50, 8.00)
        };
        (uncached_input as f64 * in_p
            + cached_input as f64 * cr_p
            + cache_write as f64 * cw_p
            + output as f64 * out_p)
            / 1_000_000.0
    }
}
