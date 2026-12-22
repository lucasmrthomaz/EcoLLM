use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    #[default]
    Balanced,
    Aggressive,
    Passthrough,
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Profile::Balanced => write!(f, "balanced"),
            Profile::Aggressive => write!(f, "aggressive"),
            Profile::Passthrough => write!(f, "passthrough"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenCodeConfig {
    pub enabled: bool,
    pub binary_path: Option<String>,
    pub server_url: Option<String>,
    pub model: Option<String>,
    pub model_fast: Option<String>,
    pub model_deep: Option<String>,
    pub fallback_models: Vec<String>,
    pub agent: Option<String>,
    pub auto_approve: bool,
    pub continue_session: bool,
    pub archived: bool,
    pub enforce_delegation: bool,
    pub direct_edit_limit: usize,
    pub direct_edit_max_lines: usize,
    pub max_summary_chars: usize,
    pub handoff_max_entries: usize,
    pub inject_handoff_context: bool,
}

impl Default for OpenCodeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            binary_path: None,
            server_url: None,
            model: None,
            model_fast: None,
            model_deep: None,
            fallback_models: Vec::new(),
            agent: None,
            auto_approve: true,
            continue_session: true,
            archived: false,
            enforce_delegation: true,
            direct_edit_limit: 0,
            direct_edit_max_lines: 15,
            max_summary_chars: 12_000,
            handoff_max_entries: 8,
            inject_handoff_context: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub profile: Profile,
    pub context_budget_tokens: usize,
    pub savings_notice_step_tokens: usize,
    pub daily_quota_tokens: usize,
    pub agy_quota_calibrated: bool,
    pub opencode_daily_quota_tokens: usize,
    pub agy_window_hours: u64,
    pub oc_window_hours: u64,
    pub max_cache_files: usize,
    pub max_cache_bytes: u64,
    pub bypass_commands: Vec<String>,
    pub opencode: OpenCodeConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profile: Profile::Balanced,
            context_budget_tokens: 128_000,
            savings_notice_step_tokens: 2_000,
            daily_quota_tokens: 0,
            agy_quota_calibrated: false,
            opencode_daily_quota_tokens: 0,
            agy_window_hours: 5,
            oc_window_hours: 5,
            max_cache_files: 100,
            max_cache_bytes: 20_971_520,
            bypass_commands: Vec::new(),
            opencode: OpenCodeConfig::default(),
        }
    }
}

impl Config {
    /// Applies a profile end-to-end across both terminal compression and
    /// OpenCode delegation enforcement so every profile has an immediate,
    /// verifiable behavioral effect.
    pub fn apply_profile(&mut self, profile: Profile) {
        self.profile = profile;
        match profile {
            Profile::Passthrough => {
                self.opencode.enforce_delegation = false;
            }
            Profile::Balanced => {
                self.opencode.enforce_delegation = true;
                self.opencode.direct_edit_limit = 0;
                self.opencode.direct_edit_max_lines = 15;
                self.opencode.max_summary_chars = 12_000;
            }
            Profile::Aggressive => {
                self.opencode.enforce_delegation = true;
                self.opencode.direct_edit_limit = 0;
                self.opencode.direct_edit_max_lines = 0;
                self.opencode.max_summary_chars = 6_000;
            }
        }
    }
}

pub fn resolve_data_dir() -> PathBuf {
    if let Ok(dir) = env::var("ECOLLM_DATA_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(dir) = env::var("PLUGIN_DATA") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    // Prefer the Antigravity plugin data directory when present so CLI, IDE
    // extension, hooks, and MCP server all share a single state directory.
    if let Some(plugin_dir) = resolve_antigravity_plugin_data_dir() {
        if plugin_dir.is_dir() {
            return plugin_dir;
        }
    }

    #[cfg(windows)]
    {
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            if !local_app_data.trim().is_empty() {
                return PathBuf::from(local_app_data).join("ecollm");
            }
        }
        if let Ok(user_profile) = env::var("USERPROFILE") {
            if !user_profile.trim().is_empty() {
                return PathBuf::from(user_profile).join(".ecollm");
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("ecollm");
            }
        }
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".local").join("share").join("ecollm");
            }
        }
    }

    PathBuf::from(".ecollm")
}

/// Returns the standard Antigravity plugin data directory for EcoLLM using
/// portable environment variables (`USERPROFILE` on Windows, `HOME` on POSIX).
pub fn resolve_antigravity_plugin_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(up) = env::var("USERPROFILE") {
            let trimmed = up.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join(".gemini")
                        .join("antigravity")
                        .join("plugin_data")
                        .join("ecollm"),
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join(".gemini")
                        .join("antigravity")
                        .join("plugin_data")
                        .join("ecollm"),
                );
            }
        }
    }
    None
}

pub fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.json")
}

pub fn load_config(data_dir: &Path) -> Config {
    let path = config_path(data_dir);
    match fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str::<Config>(&contents).unwrap_or_default(),
        Err(_) => Config::default(),
    }
}

pub fn save_config(data_dir: &Path, cfg: &Config) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let path = config_path(data_dir);
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(path, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let cfg = Config::default();
        assert_eq!(cfg.profile, Profile::Balanced);
        assert_eq!(cfg.context_budget_tokens, 128_000);
        assert_eq!(cfg.savings_notice_step_tokens, 2_000);
        assert_eq!(cfg.daily_quota_tokens, 0);
        assert!(!cfg.agy_quota_calibrated);
        assert_eq!(cfg.opencode_daily_quota_tokens, 0);
        assert_eq!(cfg.agy_window_hours, 5);
        assert_eq!(cfg.oc_window_hours, 5);
        assert_eq!(cfg.max_cache_files, 100);
        assert_eq!(cfg.max_cache_bytes, 20_971_520);
    }

    #[test]
    fn roundtrip_config_persistence() {
        let tmp = env::temp_dir().join(format!("ecollm_cfg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cfg = Config {
            profile: Profile::Aggressive,
            bypass_commands: vec!["docker logs".to_string()],
            ..Default::default()
        };
        save_config(&tmp, &cfg).expect("save config");
        let loaded = load_config(&tmp);
        assert_eq!(loaded.profile, Profile::Aggressive);
        assert_eq!(loaded.bypass_commands, vec!["docker logs".to_string()]);
        let _ = fs::remove_dir_all(&tmp);
    }
}
