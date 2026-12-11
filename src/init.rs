use crate::config::{config_path, load_config, resolve_data_dir, save_config, Config, Profile};
use crate::doctor;
use crate::opencode;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const PLUGIN_JSON: &str = include_str!("../plugin/plugin.json");
const LOGO_SVG: &str = include_str!("../plugin/assets/logo.svg");
const RULES_AGENTS_MD: &str = include_str!("../plugin/rules/AGENTS.md");
const SKILL_ECOLLM_MD: &str = include_str!("../plugin/skills/ecollm/SKILL.md");
const SKILL_AUTO_CAPTURE_MD: &str = include_str!("../plugin/skills/auto-capture/SKILL.md");
const IDE_VSIX: &[u8] = include_bytes!("../ide-extension/ecollm-statusbar.vsix");

pub fn resolve_plugin_dir() -> Option<PathBuf> {
    if let Ok(custom) = env::var("ECOLLM_PLUGIN_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }

    #[cfg(windows)]
    let base = env::var("USERPROFILE").ok().map(PathBuf::from);
    #[cfg(not(windows))]
    let base = env::var("HOME").ok().map(PathBuf::from);

    base.map(|b| b.join(".gemini").join("config").join("plugins").join("ecollm"))
}

pub fn generate_hooks_json(windows: bool) -> String {
    let (pre_tool_cmd, pre_inv_cmd) = if windows {
        (
            r"bin\\ecollm.exe hook pre-tool",
            r"bin\\ecollm.exe hook pre-invocation",
        )
    } else {
        (
            "./bin/ecollm hook pre-tool",
            "./bin/ecollm hook pre-invocation",
        )
    };

    format!(
        r#"{{
  "ecollm-compressor": {{
    "PreToolUse": [
      {{
        "matcher": "run_command|write_file|edit_file",
        "hooks": [
          {{
            "type": "command",
            "command": "{pre_tool_cmd}",
            "timeout": 10
          }}
        ]
      }}
    ],
    "PreInvocation": [
      {{
        "type": "command",
        "command": "{pre_inv_cmd}",
        "timeout": 5
      }}
    ]
  }}
}}
"#
    )
}

pub fn generate_mcp_config_json(windows: bool) -> String {
    if windows {
        r#"{
  "mcpServers": {
    "ecollm-opencode": {
      "command": "cmd",
      "args": [
        "/c",
        "%USERPROFILE%\\.gemini\\config\\plugins\\ecollm\\bin\\ecollm.exe",
        "mcp"
      ]
    }
  }
}
"#
        .to_string()
    } else {
        r#"{
  "mcpServers": {
    "ecollm-opencode": {
      "command": "sh",
      "args": [
        "-c",
        "exec \"$HOME/.gemini/config/plugins/ecollm/bin/ecollm\" mcp"
      ]
    }
  }
}
"#
        .to_string()
    }
}

pub fn install_bundle_to(
    plugin_dir: &Path,
    data_dir: &Path,
    profile_override: Option<Profile>,
    copy_self_exe: bool,
) -> io::Result<PathBuf> {
    let assets_dir = plugin_dir.join("assets");
    let rules_dir = plugin_dir.join("rules");
    let skill_ecollm_dir = plugin_dir.join("skills").join("ecollm");
    let skill_auto_capture_dir = plugin_dir.join("skills").join("auto-capture");
    let bin_dir = plugin_dir.join("bin");
    let ide_dir = plugin_dir.join("ide");

    fs::create_dir_all(&assets_dir)?;
    fs::create_dir_all(&rules_dir)?;
    fs::create_dir_all(&skill_ecollm_dir)?;
    fs::create_dir_all(&skill_auto_capture_dir)?;
    fs::create_dir_all(&bin_dir)?;
    fs::create_dir_all(&ide_dir)?;

    fs::write(plugin_dir.join("plugin.json"), PLUGIN_JSON)?;
    fs::write(assets_dir.join("logo.svg"), LOGO_SVG)?;
    fs::write(rules_dir.join("AGENTS.md"), RULES_AGENTS_MD)?;
    fs::write(skill_ecollm_dir.join("SKILL.md"), SKILL_ECOLLM_MD)?;
    fs::write(skill_auto_capture_dir.join("SKILL.md"), SKILL_AUTO_CAPTURE_MD)?;
    fs::write(ide_dir.join("ecollm-statusbar.vsix"), IDE_VSIX)?;
    fs::write(
        plugin_dir.join("hooks.json"),
        generate_hooks_json(cfg!(windows)),
    )?;
    fs::write(
        plugin_dir.join("mcp_config.json"),
        generate_mcp_config_json(cfg!(windows)),
    )?;

    let exe_name = if cfg!(windows) { "ecollm.exe" } else { "ecollm" };
    let target_exe = bin_dir.join(exe_name);
    // Best-effort cleanup of any stale .old* binaries from prior upgrades
    if let Ok(entries) = fs::read_dir(&bin_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with(&format!("{exe_name}.old")) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }

    if copy_self_exe {
        if let Ok(current_exe) = env::current_exe() {
            let same_file = match (fs::canonicalize(&current_exe), fs::canonicalize(&target_exe)) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            if !same_file {
                if fs::copy(&current_exe, &target_exe).is_err() && target_exe.exists() {
                    // On Windows, an active ecollm.exe (MCP server / PreToolUse hook)
                    // cannot be overwritten in-place, but can be renamed to a unique .old.<pid> name.
                    let unique_old = bin_dir.join(format!("{exe_name}.old.{}", std::process::id()));
                    fs::rename(&target_exe, &unique_old)?;
                    fs::copy(&current_exe, &target_exe)?;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mut perms = fs::metadata(&target_exe)?.permissions();
                    perms.set_mode(0o755);
                    fs::set_permissions(&target_exe, perms)?;
                }
            }
        }
    }

    // Initialize or update config.json
    let cfg_file = config_path(data_dir);
    if !cfg_file.exists() {
        let cfg = Config {
            profile: profile_override.unwrap_or_default(),
            ..Default::default()
        };
        save_config(data_dir, &cfg)?;
    } else if let Some(p) = profile_override {
        let mut cfg = load_config(data_dir);
        cfg.profile = p;
        save_config(data_dir, &cfg)?;
    }

    Ok(bin_dir)
}

fn ensure_bin_in_path(bin_dir: &Path) -> io::Result<bool> {
    #[cfg(windows)]
    {
        let bin_str = bin_dir.to_string_lossy().to_string();
        let ps_script = format!(
            "$bin = '{}'; \
             $up = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             $parts = if ($up) {{ $up -split ';' | Where-Object {{ $_ -ne '' }} }} else {{ @() }}; \
             $norm = $bin.TrimEnd('\\'); \
             if ($parts | Where-Object {{ $_.TrimEnd('\\') -ieq $norm }}) {{ exit 10 }} \
             $newPath = if ($up) {{ \"$up;$bin\" }} else {{ $bin }}; \
             [Environment]::SetEnvironmentVariable('Path', $newPath, 'User'); \
             exit 0",
            bin_str.replace('\'', "''")
        );
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
            .status()?;
        match status.code() {
            Some(0) => Ok(true),
            Some(10) => Ok(false),
            code => Err(io::Error::other(format!(
                "powershell PATH update exited with {code:?}"
            ))),
        }
    }

    #[cfg(not(windows))]
    {
        let _ = bin_dir;
        let line = r#"export PATH="$HOME/.gemini/config/plugins/ecollm/bin:$PATH""#;
        let Some(home) = env::var("HOME").ok().map(PathBuf::from) else {
            return Ok(false);
        };
        let mut added_any = false;
        for rc in [".bashrc", ".zshrc"] {
            let rc_path = home.join(rc);
            if rc_path.exists() {
                let contents = fs::read_to_string(&rc_path).unwrap_or_default();
                if !contents.contains(".gemini/config/plugins/ecollm/bin") {
                    use std::io::Write;
                    let mut f = fs::OpenOptions::new().append(true).open(&rc_path)?;
                    writeln!(f, "\n# EcoLLM CLI\n{line}")?;
                    added_any = true;
                }
            }
        }
        Ok(added_any)
    }
}

fn find_on_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Locates the Antigravity IDE CLI without hardcoding usernames or machine paths.
fn resolve_ide_cli() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(found) = find_on_path(&[
            "antigravity-ide.cmd",
            "antigravity-ide.exe",
            "antigravity-ide.bat",
            "antigravity-ide",
        ]) {
            return Some(found);
        }
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            let trimmed = local_app_data.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed)
                    .join("Programs")
                    .join("Antigravity IDE")
                    .join("bin")
                    .join("antigravity-ide.cmd");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        let app_bin = PathBuf::from(
            "/Applications/Antigravity IDE.app/Contents/Resources/app/bin/antigravity-ide",
        );
        if app_bin.is_file() {
            return Some(app_bin);
        }
        find_on_path(&["antigravity-ide"])
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        find_on_path(&["antigravity-ide"])
    }
}

/// Installs the bundled EcoLLM Status Bar VSIX into Antigravity IDE / VS Code.
fn install_ide_extension(plugin_dir: &Path) -> Result<String, String> {
    let cli = resolve_ide_cli().ok_or_else(|| "antigravity-ide CLI not found".to_string())?;
    let vsix = plugin_dir.join("ide").join("ecollm-statusbar.vsix");
    if !vsix.is_file() {
        return Err(format!("bundled VSIX not found at {}", vsix.display()));
    }

    let is_script = cfg!(windows) && {
        let ext = cli
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        ext == "cmd" || ext == "bat"
    };

    let output = if is_script {
        Command::new("cmd.exe")
            .arg("/C")
            .arg(&cli)
            .arg("--install-extension")
            .arg(&vsix)
            .arg("--force")
            .output()
    } else {
        Command::new(&cli)
            .arg("--install-extension")
            .arg(&vsix)
            .arg("--force")
            .output()
    };

    match output {
        Ok(out) if out.status.success() => Ok("installed".to_string()),
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let detail = format!("{} {}", stdout.trim(), stderr.trim()).trim().to_string();
            if detail.is_empty() {
                Err(format!("antigravity-ide exited with {:?}", out.status.code()))
            } else {
                Err(detail)
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

pub fn run_init(profile: Option<Profile>, no_path: bool, uninstall: bool) -> i32 {
    let Some(plugin_dir) = resolve_plugin_dir() else {
        eprintln!("ecollm: could not resolve user home directory for plugin installation");
        return 1;
    };

    if uninstall {
        if plugin_dir.exists() {
            if let Err(e) = fs::remove_dir_all(&plugin_dir) {
                eprintln!("ecollm: failed to remove {}: {e}", plugin_dir.display());
                return 1;
            }
            println!("Removed EcoLLM plugin from {}", plugin_dir.display());
        } else {
            println!("EcoLLM plugin is not installed at {}", plugin_dir.display());
        }
        return 0;
    }

    let data_dir = resolve_data_dir();
    println!("Installing EcoLLM plugin to {}...", plugin_dir.display());

    let bin_dir = match install_bundle_to(&plugin_dir, &data_dir, profile, true) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("ecollm: installation failed: {e}");
            return 1;
        }
    };

    if !no_path {
        match ensure_bin_in_path(&bin_dir) {
            Ok(true) => println!("Added {} to User PATH.", bin_dir.display()),
            Ok(false) => println!("{} is already in User PATH.", bin_dir.display()),
            Err(e) => eprintln!("ecollm: warning: failed to update PATH: {e}"),
        }
    }

    // Best effort: the IDE extension must never fail the main installation.
    match install_ide_extension(&plugin_dir) {
        Ok(_) => println!("IDE status bar extension: installed"),
        Err(e) => println!("IDE status bar extension: skipped ({e})"),
    }

    let cfg = load_config(&data_dir);
    if cfg.opencode.enabled && opencode::has_opencode_binary(&cfg) {
        let _ = opencode::start_service_if_v2(&cfg);
    }

    println!();
    let doc_code = doctor::run_doctor();
    if doc_code == 0 {
        println!("EcoLLM plugin initialized successfully (includes auto-capture skill).");
    }
    doc_code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_complete_bundle_and_valid_hooks_json() {
        let base = env::temp_dir().join(format!("ecollm_init_test_{}", std::process::id()));
        let plugin_dir = base.join("plugin");
        let data_dir = base.join("data");
        let _ = fs::remove_dir_all(&base);

        install_bundle_to(&plugin_dir, &data_dir, Some(Profile::Balanced), false)
            .expect("install bundle");

        assert!(plugin_dir.join("plugin.json").exists());
        assert!(plugin_dir.join("assets").join("logo.svg").exists());
        assert!(plugin_dir.join("rules").join("AGENTS.md").exists());
        assert!(plugin_dir
            .join("skills")
            .join("ecollm")
            .join("SKILL.md")
            .exists());
        assert!(plugin_dir
            .join("skills")
            .join("auto-capture")
            .join("SKILL.md")
            .exists());
        let ide_vsix = plugin_dir.join("ide").join("ecollm-statusbar.vsix");
        assert!(ide_vsix.exists());
        assert!(fs::metadata(&ide_vsix).map(|m| m.len() > 0).unwrap_or(false));
        assert!(data_dir.join("config.json").exists());

        let hooks_raw = fs::read_to_string(plugin_dir.join("hooks.json")).unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&hooks_raw).expect("hooks.json must be valid JSON");
        assert!(parsed.get("ecollm-compressor").is_some());

        let mcp_raw = fs::read_to_string(plugin_dir.join("mcp_config.json")).unwrap();
        let mcp_parsed: serde_json::Value =
            serde_json::from_str(&mcp_raw).expect("mcp_config.json must be valid JSON");
        assert!(mcp_parsed["mcpServers"].get("ecollm-opencode").is_some());

        let _ = fs::remove_dir_all(&base);
    }
}
