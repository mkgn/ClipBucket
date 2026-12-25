use regex::Regex;

use clipbucket_platform::RawClip;

use crate::{AutoMatchRule, BucketConfig, Config};

enum CompiledRule {
    Regex(Regex),
    SourceProcess(Vec<String>),
    MimePrefix(String),
    MimeExact(String),
}

struct CompiledBucket {
    idx: usize,
    rules: Vec<CompiledRule>,
}

pub struct BucketClassifier {
    buckets: Vec<CompiledBucket>,
    ignore_processes: Vec<String>,
    ignore_regex: Vec<Regex>,
}

impl BucketClassifier {
    pub fn from_config(configs: &[BucketConfig]) -> Self {
        Self::from_full_config(configs, &[], &[])
    }

    pub fn from_app_config(config: &Config) -> Self {
        Self::from_full_config(
            &config.buckets,
            &config.general.ignore_processes,
            &config.general.ignore_regex,
        )
    }

    fn from_full_config(
        configs: &[BucketConfig],
        ignore_procs: &[String],
        ignore_pats: &[String],
    ) -> Self {
        let mut buckets = Vec::with_capacity(configs.len());
        for (idx, b) in configs.iter().enumerate() {
            let mut rules = Vec::new();
            for r in &b.auto_match_rules {
                match r {
                    AutoMatchRule::Regex { pattern } => {
                        if let Ok(re) = Regex::new(pattern) {
                            rules.push(CompiledRule::Regex(re));
                        }
                    }
                    AutoMatchRule::SourceProcess { names } => {
                        let lower = names.iter().map(|n| n.to_ascii_lowercase()).collect();
                        rules.push(CompiledRule::SourceProcess(lower));
                    }
                    AutoMatchRule::Mime { pattern } => {
                        if let Some(prefix) = pattern.strip_suffix('*') {
                            rules.push(CompiledRule::MimePrefix(prefix.to_ascii_lowercase()));
                        } else {
                            rules.push(CompiledRule::MimeExact(pattern.to_ascii_lowercase()));
                        }
                    }
                }
            }
            buckets.push(CompiledBucket { idx, rules });
        }
        let ignore_processes = ignore_procs.iter().map(|n| n.to_ascii_lowercase()).collect();
        let ignore_regex = ignore_pats
            .iter()
            .filter_map(|p| Regex::new(p).ok())
            .collect();
        Self {
            buckets,
            ignore_processes,
            ignore_regex,
        }
    }

    /// Returns `true` if the clip matches `ignore_processes` or `ignore_regex` secret guardrails.
    pub fn should_ignore(&self, clip: &RawClip) -> bool {
        if let Some(ref src) = clip.source_app {
            let src_l = src.to_ascii_lowercase();
            if self.ignore_processes.iter().any(|n| n == &src_l) {
                return true;
            }
        }
        if let Some(ref text) = clip.text_fallback {
            if !text.is_empty() && self.ignore_regex.iter().any(|re| re.is_match(text)) {
                return true;
            }
        }
        false
    }

    /// Evaluates auto-match rules and returns the best matching bucket index (defaults to 0).
    pub fn classify(&self, clip: &RawClip) -> usize {
        let source_lower = clip.source_app.as_deref().map(|s| s.to_ascii_lowercase());
        let text = clip.text_fallback.as_deref().unwrap_or("");

        for bucket in &self.buckets {
            if bucket.rules.is_empty() {
                continue;
            }
            for rule in &bucket.rules {
                match rule {
                    CompiledRule::MimePrefix(prefix) => {
                        if clip
                            .representations
                            .iter()
                            .any(|r| r.mime_type.to_ascii_lowercase().starts_with(prefix))
                        {
                            return bucket.idx;
                        }
                    }
                    CompiledRule::MimeExact(exact) => {
                        if clip
                            .representations
                            .iter()
                            .any(|r| r.mime_type.eq_ignore_ascii_case(exact))
                        {
                            return bucket.idx;
                        }
                    }
                    CompiledRule::SourceProcess(names) => {
                        if let Some(ref src) = source_lower {
                            if names.iter().any(|n| n == src) {
                                return bucket.idx;
                            }
                        }
                    }
                    CompiledRule::Regex(re) => {
                        if !text.is_empty() && re.is_match(text) {
                            return bucket.idx;
                        }
                    }
                }
            }
        }
        0
    }
}
