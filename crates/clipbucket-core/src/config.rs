use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasteHotkeyMode {
    Hotkey,
    TapHold,
    Intercept,
}

impl Default for PasteHotkeyMode {
    fn default() -> Self {
        Self::Hotkey
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscapeBehavior {
    Discard,
    SilentGeneral,
}

impl Default for EscapeBehavior {
    fn default() -> Self {
        Self::Discard
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default)]
    pub paste_hotkey_mode: PasteHotkeyMode,
    #[serde(default = "default_hotkey")]
    pub default_hotkey: String,
    #[serde(default = "default_auto_commit_timeout_ms")]
    pub auto_commit_timeout_ms: u32,
    #[serde(default = "default_idle_cache_limit")]
    pub idle_cache_limit: usize,
    #[serde(default)]
    pub escape_behavior: EscapeBehavior,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub ignore_processes: Vec<String>,
    #[serde(default = "default_ignore_regex")]
    pub ignore_regex: Vec<String>,
}

fn default_ignore_regex() -> Vec<String> {
    vec![
        r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----".to_string(),
        r"\b(ghp_[A-Za-z0-9]{36}|AKIA[0-9A-Z]{16})\b".to_string(),
    ]
}

fn default_hotkey() -> String {
    "Ctrl+Shift+V".to_string()
}

fn default_auto_commit_timeout_ms() -> u32 {
    1500
}

fn default_idle_cache_limit() -> usize {
    256
}

fn default_language() -> String {
    "auto".to_string()
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            paste_hotkey_mode: PasteHotkeyMode::default(),
            default_hotkey: default_hotkey(),
            auto_commit_timeout_ms: default_auto_commit_timeout_ms(),
            idle_cache_limit: default_idle_cache_limit(),
            escape_behavior: EscapeBehavior::default(),
            theme: ThemeMode::default(),
            language: default_language(),
            ignore_processes: Vec::new(),
            ignore_regex: default_ignore_regex(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutoMatchRule {
    Regex { pattern: String },
    SourceProcess { names: Vec<String> },
    Mime { pattern: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BucketConfig {
    pub id: String,
    pub name: String,
    pub accent_color: String,
    #[serde(default = "default_max_items")]
    pub max_items: usize,
    #[serde(default)]
    pub auto_match_rules: Vec<AutoMatchRule>,
}

fn default_max_items() -> usize {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default = "default_buckets")]
    pub buckets: Vec<BucketConfig>,
}

fn default_buckets() -> Vec<BucketConfig> {
    vec![
        BucketConfig {
            id: "general".into(),
            name: "General".into(),
            accent_color: "#64748B".into(),
            max_items: 50,
            auto_match_rules: vec![],
        },
        BucketConfig {
            id: "dev".into(),
            name: "Dev".into(),
            accent_color: "#3B82F6".into(),
            max_items: 100,
            auto_match_rules: vec![AutoMatchRule::SourceProcess {
                names: vec![
                    "Code.exe".into(),
                    "devenv.exe".into(),
                    "WindowsTerminal.exe".into(),
                ],
            }],
        },
        BucketConfig {
            id: "images".into(),
            name: "Images".into(),
            accent_color: "#10B981".into(),
            max_items: 30,
            auto_match_rules: vec![AutoMatchRule::Mime {
                pattern: "image/*".into(),
            }],
        },
        BucketConfig {
            id: "links".into(),
            name: "Links".into(),
            accent_color: "#F59E0B".into(),
            max_items: 50,
            auto_match_rules: vec![],
        },
    ]
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            buckets: default_buckets(),
        }
    }
}

impl Config {
    pub fn load_or_create(path: &std::path::Path) -> Self {
        if path.exists() {
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(cfg) = toml::from_str::<Config>(&text) {
                    if !cfg.buckets.is_empty() {
                        return cfg;
                    }
                }
            }
        }
        let cfg = Self::default();
        if let Ok(serialized) = toml::to_string_pretty(&cfg) {
            let _ = std::fs::write(path, serialized);
        }
        cfg
    }
}
