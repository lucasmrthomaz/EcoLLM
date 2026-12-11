use crate::cache;
use crate::config::{load_config, resolve_data_dir, Config};
use crate::hooks;
use crate::opencode;
use std::env;
use std::path::Path;

pub fn run_doctor() -> i32 {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);

    println!("EcoLLM Doctor");
    println!("=============");
    println!("Data dir      : {}", data_dir.display());
    println!("Profile       : {}", cfg.profile);
    println!("Context budget: {} tokens", cfg.context_budget_tokens);
    println!(
        "Notice step   : {} tokens",
        cfg.savings_notice_step_tokens
    );
    println!(
        "Cache limits  : {} files / {} MB",
        cfg.max_cache_files,
        cfg.max_cache_bytes / (1024 * 1024)
    );

    if let Ok(recent) = cache::list_recent(&data_dir, 5) {
        println!("Cached outputs: {} recent entries", recent.len());
    }

    let oc_status = opencode::get_status(None);
    println!(
        "OpenCode      : installed={} (version={}, path={}), overlay_enabled={}, service_running={}",
        oc_status.installed,
        oc_status.version.as_deref().unwrap_or("n/a"),
        oc_status.binary_path.as_deref().unwrap_or("none"),
        oc_status.enabled,
        oc_status.service_running
    );

    // Check global plugin installation dynamically without hardcoded user paths
    if let Some(plugin_dir) = resolve_global_plugin_dir() {
        let manifest_ok = plugin_dir.join("plugin.json").exists();
        let hooks_ok = plugin_dir.join("hooks.json").exists();
        let mcp_ok = plugin_dir.join("mcp_config.json").exists();
        let rules_ok = plugin_dir.join("rules").join("AGENTS.md").exists();
        let skill_ok = plugin_dir.join("skills").join("ecollm").join("SKILL.md").exists();
        let auto_capture_ok = plugin_dir
            .join("skills")
            .join("auto-capture")
            .join("SKILL.md")
            .exists();
        let ide_vsix_ok = plugin_dir
            .join("ide")
            .join("ecollm-statusbar.vsix")
            .exists();
        println!(
            "Plugin bundle : {} (manifest={}, hooks={}, mcp={}, rules={}, skill={}, auto_capture={}, ide_vsix={})",
            plugin_dir.display(),
            manifest_ok,
            hooks_ok,
            mcp_ok,
            rules_ok,
            skill_ok,
            auto_capture_ok,
            ide_vsix_ok
        );
    }

    // In-process hook serialization self-check
    let sample_hook = r#"{"conversationId":"doctor","toolCall":{"name":"run_command","args":{"CommandLine":"git status"}}}"#;
    let exe = env::current_exe().unwrap_or_else(|_| Path::new("ecollm").to_path_buf());
    let out = hooks::handle_pre_tool_payload(sample_hook, &Config::default(), &exe, &data_dir);
    let hook_ok = out.decision == "allow" && out.overwrite.is_some();
    println!("Hook self-test: {}", if hook_ok { "PASS" } else { "FAIL" });

    if hook_ok { 0 } else { 1 }
}

fn resolve_global_plugin_dir() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let base = env::var("USERPROFILE").ok().map(std::path::PathBuf::from);
    #[cfg(not(windows))]
    let base = env::var("HOME").ok().map(std::path::PathBuf::from);

    base.map(|b| b.join(".gemini").join("config").join("plugins").join("ecollm"))
}
