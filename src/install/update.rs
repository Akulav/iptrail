//! Update check against this app's GitHub releases.
//!
//! Every release carries `iptrail-X.Y.Z-windows-x64-setup.exe`,
//! `iptrail-X.Y.Z-linux-x64` and `iptrail-X.Y.Z-SHA256SUMS.txt`. An update is only offered
//! when the release has a checksum for this OS's file; downloading and applying is done by
//! [`super::download_update`] / [`super::apply_update`].

use serde::Deserialize;

pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/Akulav/iptrail/releases/latest";
/// The setup's name on disk (as built, and as the updater saves it).
pub const SETUP_NAME: &str = "IPTrail-setup.exe";

/// Release file names are `<repo>-<version><suffix>`. Installed copies look for them: never change them.
const ASSET_PREFIX: &str = "iptrail";
const WINDOWS_SUFFIX: &str = "-windows-x64-setup.exe";
const LINUX_SUFFIX: &str = "-linux-x64";
const SUMS_SUFFIX: &str = "-SHA256SUMS.txt";

/// `iptrail-4.2.0-linux-x64` for ("4.2.0", "-linux-x64").
fn asset_name(version: &str, suffix: &str) -> String {
    format!("{ASSET_PREFIX}-{version}{suffix}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        // Release metadata and downloads never leave HTTPS, redirects included.
        .https_only(true)
        .user_agent(format!("{}/{}", super::APP_ID, super::CURRENT_VERSION))
        .build()
        .into()
}

/// The ending of this OS's release file, or `None` where no build is published.
pub fn this_os_suffix() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some(WINDOWS_SUFFIX)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(LINUX_SUFFIX)
    } else {
        None
    }
}

/// Compare dotted versions numerically ("10.0.0" > "9.0.0"). Non-numeric parts compare as 0.
pub fn is_newer(remote: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches(['v', 'V']).split(['.', '-', '+']).map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parse(remote), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Find `name` in a checksum list (`<hex>  <name>` or `<hex> *<name>`).
pub fn find_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let hash = it.next()?;
        let file = it.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// A usable release: its version, and this OS's file with its checksum list.
struct Picked {
    version: String,
    asset: String,
    file_url: String,
    sums_url: String,
}

/// The file ending in `suffix` of `release`, or `None` when the release isn't usable.
fn pick(release: &GhRelease, suffix: &str) -> Option<Picked> {
    if release.draft || release.prerelease {
        return None;
    }
    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    let asset = asset_name(&version, suffix);
    // Only ever download over TLS.
    let mut usable = release.assets.iter().filter(|a| a.browser_download_url.starts_with("https://"));
    let file_url = usable.clone().find(|a| a.name == asset)?.browser_download_url.clone();
    let sums_name = asset_name(&version, SUMS_SUFFIX);
    let sums_url = usable.find(|a| a.name == sums_name)?.browser_download_url.clone();
    Some(Picked { version, asset, file_url, sums_url })
}

/// Newer release for this OS, if any. Blocking: call it off the UI thread.
pub fn check() -> Result<Option<UpdateInfo>, String> {
    let Some(suffix) = this_os_suffix() else { return Ok(None) };
    let agent = agent();
    let text = match agent.get(LATEST_RELEASE_API).header("Accept", "application/vnd.github+json").call() {
        Ok(r) => r.into_body().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())?,
        // No release published yet.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(format!("could not reach GitHub: {e}")),
    };
    let release: GhRelease =
        serde_json::from_str(&text).map_err(|e| format!("unexpected reply from GitHub: {e}"))?;
    let Some(Picked { version, asset, file_url: url, sums_url }) = pick(&release, suffix) else {
        return Ok(None);
    };
    if !is_newer(&version, super::CURRENT_VERSION) {
        return Ok(None);
    }
    let sums = agent
        .get(&sums_url)
        .call()
        .map_err(|e| format!("could not download the checksums: {e}"))?
        .into_body()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let sha256 = find_sum(&sums, &asset).ok_or(format!("release {version} has no checksum for {asset}"))?;
    Ok(Some(UpdateInfo { version, url, sha256 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_ordering() {
        assert!(is_newer("3.0.1", "3.0.0"));
        assert!(is_newer("3.1", "3.0.9"));
        assert!(!is_newer("2.5.1", "3.0.0"));
        assert!(!is_newer("3.0.0", "3.0.0"));
        assert!(is_newer("v4", "3.5.5"));
    }

    #[test]
    fn sums_and_assets() {
        let a = "a".repeat(64);
        let (win, linux) = (asset_name("4.2.0", WINDOWS_SUFFIX), asset_name("4.2.0", LINUX_SUFFIX));
        let s = format!("{a}  {win}\n{} *{linux}\n", "B".repeat(64));
        assert_eq!(find_sum(&s, &win), Some(a));
        assert_eq!(find_sum(&s, &linux), Some("b".repeat(64)));
        assert_eq!(find_sum(&s, "iptrail-other"), None);
        // written out in full: these names are what release.yml publishes
        let json = r#"{"tag_name":"v4.2.0","assets":[
            {"name":"IPTrail-setup.exe","browser_download_url":"https://x/old"},
            {"name":"SHA256SUMS.txt","browser_download_url":"https://x/oldsums"},
            {"name":"iptrail-4.2.0-windows-x64-setup.exe","browser_download_url":"https://x/setup.exe"},
            {"name":"iptrail-4.2.0-SHA256SUMS.txt","browser_download_url":"https://x/sums"}]}"#;
        let r: GhRelease = serde_json::from_str(json).unwrap();
        let p = pick(&r, WINDOWS_SUFFIX).unwrap();
        assert_eq!(
            (p.version.as_str(), p.file_url.as_str(), p.sums_url.as_str()),
            ("4.2.0", "https://x/setup.exe", "https://x/sums")
        );
        assert_eq!(p.asset, "iptrail-4.2.0-windows-x64-setup.exe");
        let other: GhRelease = serde_json::from_str(&json.replace("v4.2.0", "v99.0.0")).unwrap();
        assert!(pick(&other, WINDOWS_SUFFIX).is_none(), "files of another version are not this release's");
        assert!(pick(&r, LINUX_SUFFIX).is_none());
        let plain: GhRelease =
            serde_json::from_str(&json.replace("https://x/setup.exe", "http://x/setup.exe")).unwrap();
        assert!(pick(&plain, WINDOWS_SUFFIX).is_none(), "no plain-HTTP downloads");
    }
}
