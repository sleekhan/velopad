use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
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

/// Check GitHub Releases (`latest`) synchronously using macOS system `curl`.
pub fn check_latest_release_sync() -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO);
    let ua = format!("VeloPad/{}", CURRENT_VERSION);
    let output = Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "8",
            "--max-time",
            "20",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {}", ua),
            &url,
        ])
        .output()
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
pub fn download_and_prepare_install(info: &ReleaseInfo, tx: &Sender<UpdateEvent>) {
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

    let ua = format!("VeloPad/{}", CURRENT_VERSION);
    let dl = Command::new("/usr/bin/curl")
        .args([
            "-fSL",
            "--connect-timeout",
            "15",
            "--max-time",
            "300",
            "-H",
            &format!("User-Agent: {}", ua),
            "-o",
            &dmg_path.to_string_lossy(),
            dmg_url,
        ])
        .output();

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
        if let Ok(sha_out) = Command::new("/usr/bin/curl")
            .args([
                "-fsSL",
                "--connect-timeout",
                "10",
                "--max-time",
                "30",
                "-H",
                &format!("User-Agent: {}", ua),
                sha_url,
            ])
            .output()
        {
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
}
