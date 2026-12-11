use crate::storage::config::{ProxyMode, ProxySettings};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::Sender;

pub const GITHUB_REPO: &str = "sleekhan/velopad";
pub const CURRENT_VERSION: &str = env!("VELOPAD_APP_VERSION");

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub dmg_url: Option<String>,
    pub dmg_name: Option<String>,
    pub sha256_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Installing {
        info: ReleaseInfo,
        stage: String,
    },
    OpenedDmg(PathBuf),
    Error(String),
}

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    CheckDone {
        silent: bool,
        result: Result<Option<ReleaseInfo>, String>,
    },
    InstallStage(String),
    InstallReadyRelaunch {
        script_path: PathBuf,
        target_app: PathBuf,
    },
    InstallOpenedDmg(PathBuf),
    InstallError(String),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Normalize a version string like `"v1.2.3"` or `"1.2.3-beta.1"` into `(major, minor, patch)`.
pub fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let trimmed = s.trim().trim_start_matches('v').trim_start_matches('V');
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` if `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn preferred_arch_token() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    }
}

fn parse_release_json_for_arch(json: &str, arch_token: &str) -> Result<ReleaseInfo, String> {
    let rel: GhRelease =
        serde_json::from_str(json).map_err(|e| format!("Failed to parse GitHub release JSON: {}", e))?;

    let dmg_asset = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with(".dmg") && a.name.contains(arch_token))
        .or_else(|| rel.assets.iter().find(|a| a.name.ends_with(".dmg")));

    let sha256_asset = dmg_asset.and_then(|dmg| {
        let expected_sha = format!("{}.sha256", dmg.name);
        rel.assets
            .iter()
            .find(|a| a.name == expected_sha)
            .or_else(|| {
                rel.assets
                    .iter()
                    .find(|a| a.name.ends_with(".sha256") && a.name.contains(arch_token))
            })
    });

    let clean_ver = rel
        .tag_name
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();

    Ok(ReleaseInfo {
        tag_name: rel.tag_name.clone(),
        version: clean_ver,
        name: rel.name.filter(|s| !s.trim().is_empty()).unwrap_or(rel.tag_name),
        body: rel.body.unwrap_or_default(),
        html_url: rel.html_url,
        dmg_url: dmg_asset.map(|a| a.browser_download_url.clone()),
        dmg_name: dmg_asset.map(|a| a.name.clone()),
        sha256_url: sha256_asset.map(|a| a.browser_download_url.clone()),
    })
}

fn escape_curl_config_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => {}
            _ => out.push(ch),
        }
    }
    out
}

/// Parse macOS `scutil --proxy` output and return the preferred proxy URL for HTTPS requests.
pub fn parse_scutil_proxy_output(output: &str) -> Option<String> {
    let mut kv: HashMap<&str, &str> = HashMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                kv.insert(key, val);
            }
        }
    }

    let fmt_host_port = |scheme: &str, host: &str, port: Option<&str>| -> String {
        let host = host.trim();
        let has_scheme = host.contains("://");
        let base = if has_scheme {
            host.to_string()
        } else {
            format!("{}://{}", scheme, host)
        };
        match port.map(str::trim).filter(|p| !p.is_empty() && *p != "0") {
            Some(p) if !host.contains(':') => format!("{}:{}", base, p),
            _ => base,
        }
    };

    if kv.get("HTTPSEnable").copied() == Some("1") {
        if let Some(&host) = kv.get("HTTPSProxy") {
            return Some(fmt_host_port("http", host, kv.get("HTTPSPort").copied()));
        }
    }
    if kv.get("HTTPEnable").copied() == Some("1") {
        if let Some(&host) = kv.get("HTTPProxy") {
            return Some(fmt_host_port("http", host, kv.get("HTTPPort").copied()));
        }
    }
    if kv.get("SOCKSEnable").copied() == Some("1") {
        if let Some(&host) = kv.get("SOCKSProxy") {
            return Some(fmt_host_port("socks5h", host, kv.get("SOCKSPort").copied()));
        }
    }
    None
}

fn has_env_proxy() -> bool {
    for var in [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                return true;
            }
        }
    }
    false
}

fn detect_macos_system_proxy() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_scutil_proxy_output(&String::from_utf8_lossy(&out.stdout))
}

/// Build extra `curl` arguments and optional `-K -` stdin config (used for credentials so
/// passwords are never exposed in process arguments).
pub fn build_curl_proxy_invocation(
    proxy: &ProxySettings,
    env_has_proxy: bool,
    system_proxy: Option<&str>,
) -> (Vec<String>, Option<String>) {
    match proxy.mode {
        ProxyMode::None => (vec!["--noproxy".to_string(), "*".to_string()], None),
        ProxyMode::System => {
            if env_has_proxy {
                (Vec::new(), None)
            } else if let Some(sys) = system_proxy.map(str::trim).filter(|s| !s.is_empty()) {
                (vec!["--proxy".to_string(), sys.to_string()], None)
            } else {
                (Vec::new(), None)
            }
        }
        ProxyMode::Manual => {
            let mut args = Vec::new();
            let mut stdin_cfg: Option<String> = None;
            let url = proxy.url.trim();
            if !url.is_empty() {
                args.push("--proxy".to_string());
                args.push(url.to_string());
                if !proxy.no_proxy.trim().is_empty() {
                    args.push("--noproxy".to_string());
                    args.push(proxy.no_proxy.trim().to_string());
                }
                if !proxy.username.trim().is_empty() {
                    args.push("-K".to_string());
                    args.push("-".to_string());
                    let u = escape_curl_config_value(proxy.username.trim());
                    let p = escape_curl_config_value(&proxy.password);
                    stdin_cfg = Some(format!("proxy-user = \"{}:{}\"\n", u, p));
                }
            }
            (args, stdin_cfg)
        }
    }
}

fn run_curl(base_args: &[&str], proxy: &ProxySettings) -> std::io::Result<Output> {
    let env_proxy = matches!(proxy.mode, ProxyMode::System) && has_env_proxy();
    let sys_proxy = if matches!(proxy.mode, ProxyMode::System) && !env_proxy {
        detect_macos_system_proxy()
    } else {
        None
    };
    let (proxy_args, stdin_cfg) =
        build_curl_proxy_invocation(proxy, env_proxy, sys_proxy.as_deref());

    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args(base_args);
    cmd.args(&proxy_args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    if let Some(cfg) = stdin_cfg {
        cmd.stdin(Stdio::piped());
        let mut child = cmd.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(cfg.as_bytes());
        }
        child.wait_with_output()
    } else {
        cmd.stdin(Stdio::null());
        cmd.output()
    }
}

/// Check GitHub Releases (`latest`) synchronously using macOS system `curl`.
/// Uses tighter timeouts when `silent` is `true` so offline/firewalled startups fail fast.
pub fn check_latest_release_sync(
    silent: bool,
    proxy: &ProxySettings,
) -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO);
    let ua = format!("User-Agent: VeloPad/{}", CURRENT_VERSION);
    let connect_timeout = if silent { "4" } else { "8" };
    let max_time = if silent { "8" } else { "20" };
    let output = run_curl(
        &[
            "-fsSL",
            "--connect-timeout",
            connect_timeout,
            "--max-time",
            max_time,
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &ua,
            &url,
        ],
        proxy,
    )
    .map_err(|e| format!("Failed to invoke curl: {}", e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if err.contains("404") {
            return Ok(None);
        }
        return Err(if err.is_empty() {
            format!("GitHub API request failed ({})", output.status)
        } else {
            err
        });
    }

    let body = String::from_utf8(output.stdout)
        .map_err(|e| format!("Invalid UTF-8 response from GitHub: {}", e))?;
    let info = parse_release_json_for_arch(&body, preferred_arch_token())?;
    if is_newer_version(CURRENT_VERSION, &info.version) {
        Ok(Some(info))
    } else {
        Ok(None)
    }
}

/// Extract the 64-char hex digest from a `.sha256` file (`<hex>  <filename>`).
pub fn parse_sha256_hex(contents: &str) -> Option<String> {
    let token = contents.split_whitespace().next()?;
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

/// Locate the enclosing `.app` bundle path if the current executable is inside one.
pub fn find_running_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    for ancestor in exe.ancestors() {
        if ancestor.extension().and_then(|e| e.to_str()) == Some("app") {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".velopad_write_probe_{}", std::process::id()));
    match std::fs::write(&probe, b"ok") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Download the DMG, verify SHA-256 (when available), and prepare an atomic `.app`
/// replacement + relaunch script (or open the DMG in Finder if not running from a
/// writable `.app` bundle).
pub fn download_and_prepare_install(
    info: &ReleaseInfo,
    proxy: &ProxySettings,
    tx: &Sender<UpdateEvent>,
) {
    let Some(ref dmg_url) = info.dmg_url else {
        let _ = tx.send(UpdateEvent::InstallError(
            "No macOS .dmg asset found in this release.".to_string(),
        ));
        return;
    };
    let dmg_filename = info
        .dmg_name
        .clone()
        .unwrap_or_else(|| format!("VeloPad-{}.dmg", info.version));

    let work_dir = std::env::temp_dir().join(format!("velopad-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work_dir);
    if let Err(e) = std::fs::create_dir_all(&work_dir) {
        let _ = tx.send(UpdateEvent::InstallError(format!(
            "Failed to create temp directory: {}",
            e
        )));
        return;
    }

    let dmg_path = work_dir.join(&dmg_filename);
    let _ = tx.send(UpdateEvent::InstallStage(format!(
        "Downloading {}...",
        dmg_filename
    )));

    let ua = format!("User-Agent: VeloPad/{}", CURRENT_VERSION);
    let dmg_path_str = dmg_path.to_string_lossy().to_string();
    let dl = run_curl(
        &[
            "-fSL",
            "--connect-timeout",
            "15",
            "--max-time",
            "300",
            "-H",
            &ua,
            "-o",
            &dmg_path_str,
            dmg_url,
        ],
        proxy,
    );

    match dl {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            let _ = tx.send(UpdateEvent::InstallError(format!(
                "Download failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
            return;
        }
        Err(e) => {
            let _ = tx.send(UpdateEvent::InstallError(format!(
                "Failed to run curl: {}",
                e
            )));
            return;
        }
    }

    // Verify SHA-256 checksum if the release provides a .sha256 file
    if let Some(ref sha_url) = info.sha256_url {
        let _ = tx.send(UpdateEvent::InstallStage("Verifying SHA-256 checksum...".to_string()));
        if let Ok(sha_out) = run_curl(
            &[
                "-fsSL",
                "--connect-timeout",
                "10",
                "--max-time",
                "30",
                "-H",
                &ua,
                sha_url,
            ],
            proxy,
        ) {
            if sha_out.status.success() {
                if let Some(expected) = parse_sha256_hex(&String::from_utf8_lossy(&sha_out.stdout)) {
                    match std::fs::read(&dmg_path) {
                        Ok(bytes) => {
                            let actual = hex::encode(Sha256::digest(&bytes));
                            if actual != expected {
                                let _ = std::fs::remove_dir_all(&work_dir);
                                let _ = tx.send(UpdateEvent::InstallError(
                                    "SHA-256 checksum mismatch! Update aborted for safety.".to_string(),
                                ));
                                return;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(UpdateEvent::InstallError(format!(
                                "Failed to read downloaded DMG: {}",
                                e
                            )));
                            return;
                        }
                    }
                }
            }
        }
    }

    // If running inside a writable .app bundle (e.g. /Applications/VeloPad.app), mount & prepare
    // an atomic swap + relaunch script; otherwise open the DMG in Finder.
    let target_app = find_running_app_bundle().filter(|app| {
        app.parent().map(dir_is_writable).unwrap_or(false)
    });

    let Some(app_bundle) = target_app else {
        let _ = Command::new("/usr/bin/open").arg(&dmg_path).spawn();
        let _ = tx.send(UpdateEvent::InstallOpenedDmg(dmg_path));
        return;
    };

    let _ = tx.send(UpdateEvent::InstallStage("Mounting DMG image...".to_string()));
    let mount_dir = work_dir.join("mnt");
    let _ = std::fs::create_dir_all(&mount_dir);
    let attach = Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-readonly",
            "-mountpoint",
            &mount_dir.to_string_lossy(),
            &dmg_path.to_string_lossy(),
        ])
        .output();

    match attach {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            let _ = tx.send(UpdateEvent::InstallError(format!(
                "Failed to mount DMG: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
            return;
        }
        Err(e) => {
            let _ = tx.send(UpdateEvent::InstallError(format!(
                "Failed to run hdiutil: {}",
                e
            )));
            return;
        }
    }

    let src_app = mount_dir.join("VeloPad.app");
    if !src_app.exists() {
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet", &mount_dir.to_string_lossy()])
            .output();
        let _ = tx.send(UpdateEvent::InstallError(
            "VeloPad.app was not found inside the downloaded DMG.".to_string(),
        ));
        return;
    }

    let pid = std::process::id();
    let script_path = work_dir.join("apply_update.sh");
    let script = format!(
        "#!/bin/sh\n\
         set -e\n\
         PID={pid}\n\
         SRC_APP={src}\n\
         DST_APP={dst}\n\
         MNT_DIR={mnt}\n\
         WORK_DIR={work}\n\
         BACKUP=\"${{DST_APP}}.velopad_old\"\n\
         i=0\n\
         while kill -0 \"$PID\" 2>/dev/null && [ $i -lt 100 ]; do\n\
           sleep 0.1\n\
           i=$((i + 1))\n\
         done\n\
         rm -rf \"$BACKUP\"\n\
         mv \"$DST_APP\" \"$BACKUP\"\n\
         if /usr/bin/ditto \"$SRC_APP\" \"$DST_APP\"; then\n\
           rm -rf \"$BACKUP\"\n\
           /usr/bin/xattr -dr com.apple.quarantine \"$DST_APP\" 2>/dev/null || true\n\
         else\n\
           rm -rf \"$DST_APP\"\n\
           mv \"$BACKUP\" \"$DST_APP\"\n\
         fi\n\
         /usr/bin/hdiutil detach -quiet \"$MNT_DIR\" 2>/dev/null || /usr/bin/hdiutil detach -force -quiet \"$MNT_DIR\" 2>/dev/null || true\n\
         rm -rf \"$WORK_DIR\" 2>/dev/null || true\n\
         /usr/bin/open -a \"$DST_APP\"\n",
        pid = pid,
        src = shell_quote(&src_app.to_string_lossy()),
        dst = shell_quote(&app_bundle.to_string_lossy()),
        mnt = shell_quote(&mount_dir.to_string_lossy()),
        work = shell_quote(&work_dir.to_string_lossy()),
    );

    if let Err(e) = std::fs::write(&script_path, script) {
        let _ = tx.send(UpdateEvent::InstallError(format!(
            "Failed to write updater script: {}",
            e
        )));
        return;
    }

    let _ = tx.send(UpdateEvent::InstallReadyRelaunch {
        script_path,
        target_app: app_bundle,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("1.2.9", "2.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert!(!is_newer_version("2.0.0", "1.9.9"));
    }

    #[test]
    fn test_parse_release_json_matches_arch() {
        let sample = r#"{
            "tag_name": "v1.2.0",
            "name": "VeloPad v1.2.0",
            "body": "- Fixed Korean IME\n- Added auto-update",
            "html_url": "https://github.com/sleekhan/velopad/releases/tag/v1.2.0",
            "assets": [
                {
                    "name": "VeloPad-1.2.0-arm64.dmg",
                    "browser_download_url": "https://example.com/VeloPad-1.2.0-arm64.dmg"
                },
                {
                    "name": "VeloPad-1.2.0-arm64.dmg.sha256",
                    "browser_download_url": "https://example.com/VeloPad-1.2.0-arm64.dmg.sha256"
                },
                {
                    "name": "VeloPad-1.2.0-x86_64.dmg",
                    "browser_download_url": "https://example.com/VeloPad-1.2.0-x86_64.dmg"
                }
            ]
        }"#;

        let arm = parse_release_json_for_arch(sample, "arm64").unwrap();
        assert_eq!(arm.version, "1.2.0");
        assert_eq!(arm.dmg_name.as_deref(), Some("VeloPad-1.2.0-arm64.dmg"));
        assert!(arm.sha256_url.is_some());

        let x86 = parse_release_json_for_arch(sample, "x86_64").unwrap();
        assert_eq!(x86.dmg_name.as_deref(), Some("VeloPad-1.2.0-x86_64.dmg"));
        assert!(x86.sha256_url.is_none());
    }

    #[test]
    fn test_parse_sha256_hex() {
        let line = "0b3a3dfd5b9e4fe52073637589ed18532fc9d38f5298510b31181dd1af484d8e  VeloPad-1.0.0-arm64.dmg\n";
        assert_eq!(
            parse_sha256_hex(line).as_deref(),
            Some("0b3a3dfd5b9e4fe52073637589ed18532fc9d38f5298510b31181dd1af484d8e")
        );
        assert!(parse_sha256_hex("invalid").is_none());
    }

    #[test]
    fn test_parse_scutil_proxy_output() {
        let https_out = "<dictionary> {\n  HTTPEnable : 1\n  HTTPPort : 8080\n  HTTPProxy : http.corp\n  HTTPSEnable : 1\n  HTTPSPort : 8443\n  HTTPSProxy : https.corp\n}\n";
        assert_eq!(
            parse_scutil_proxy_output(https_out).as_deref(),
            Some("http://https.corp:8443")
        );

        let socks_out = "<dictionary> {\n  HTTPEnable : 0\n  HTTPSEnable : 0\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : 127.0.0.1\n}\n";
        assert_eq!(
            parse_scutil_proxy_output(socks_out).as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );

        let disabled_out = "<dictionary> {\n  HTTPEnable : 0\n  HTTPSEnable : 0\n  SOCKSEnable : 0\n}\n";
        assert!(parse_scutil_proxy_output(disabled_out).is_none());
    }

    #[test]
    fn test_build_curl_proxy_invocation() {
        let direct = ProxySettings {
            mode: ProxyMode::None,
            ..Default::default()
        };
        let (args, cfg) = build_curl_proxy_invocation(&direct, true, Some("http://sys:8080"));
        assert_eq!(args, vec!["--noproxy", "*"]);
        assert!(cfg.is_none());

        let system = ProxySettings::default();
        let (args, cfg) = build_curl_proxy_invocation(&system, false, Some("http://sys:8080"));
        assert_eq!(args, vec!["--proxy", "http://sys:8080"]);
        assert!(cfg.is_none());

        let manual = ProxySettings {
            mode: ProxyMode::Manual,
            url: "http://proxy.corp:8080".to_string(),
            username: "alice".to_string(),
            password: "p\"w\\1".to_string(),
            no_proxy: "localhost,127.0.0.1".to_string(),
        };
        let (args, cfg) = build_curl_proxy_invocation(&manual, false, None);
        assert_eq!(
            args,
            vec![
                "--proxy",
                "http://proxy.corp:8080",
                "--noproxy",
                "localhost,127.0.0.1",
                "-K",
                "-"
            ]
        );
        assert_eq!(cfg.as_deref(), Some("proxy-user = \"alice:p\\\"w\\\\1\"\n"));
    }
}
