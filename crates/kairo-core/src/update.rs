//! Signed updates (README §14, threat model T9), through the egress gateway.
//!
//! Kairo doesn't use Tauri's updater plugin: it has its own HTTP client, and ADR-0003 allows
//! exactly one way off the machine. It does use Tauri's **release format**, so the standard
//! `cargo tauri build` + `cargo tauri signer` tooling produces the files:
//! - `latest.json`: `{ "version", "notes", "platforms": { "windows-x86_64": { "url", "signature" } } }`;
//! - `signature` and the public key are base64-wrapped minisign texts.
//!
//! The public key and manifest URL are compiled in (`KAIRO_UPDATE_PUBKEY`, `KAIRO_UPDATE_URL`
//! at build time). Without them updates are simply off. An installer is only kept, and only
//! offered to run, if its signature verifies against the compiled-in key. Offline mode blocks
//! update checks like every other request.

use base64::Engine;
use kairo_egress::Gateway;
use std::path::{Path, PathBuf};

pub const PLATFORM: &str = "windows-x86_64";
/// Installers are a few tens of MB; refuse anything absurd.
const MAX_INSTALLER_BYTES: u64 = 300 << 20;

/// Compiled-in update settings, if this build has them.
pub fn config() -> Option<(&'static str, &'static str)> {
    match (
        option_env!("KAIRO_UPDATE_PUBKEY"),
        option_env!("KAIRO_UPDATE_URL"),
    ) {
        (Some(k), Some(u)) if !k.is_empty() && !u.is_empty() => Some((k, u)),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    url: String,
    signature: String,
}

/// "1.2.3" > "1.2" etc. Non-numeric parts (pre-release tags) compare as 0.
fn newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(candidate), parse(current));
    for i in 0..3 {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

/// Read a Tauri `latest.json`; `None` when it is not newer than `current`.
pub fn parse_manifest(v: &serde_json::Value, current: &str) -> Result<Option<UpdateInfo>, String> {
    let version = v["version"].as_str().ok_or("update manifest: no version")?;
    if !newer(version, current) {
        return Ok(None);
    }
    let p = &v["platforms"][PLATFORM];
    Ok(Some(UpdateInfo {
        version: version.trim_start_matches('v').to_string(),
        notes: v["notes"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(2000)
            .collect(),
        url: p["url"]
            .as_str()
            .ok_or("update manifest: no installer for Windows")?
            .to_string(),
        signature: p["signature"]
            .as_str()
            .ok_or("update manifest: no signature")?
            .to_string(),
    }))
}

fn unwrap_b64(s: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .map_err(|e| format!("not base64: {e}"))?;
    String::from_utf8(bytes).map_err(|_| "not text".to_string())
}

/// Verify `data` against a Tauri-format signature with a Tauri-format public key.
pub fn verify(pubkey_b64: &str, signature_b64: &str, data: &[u8]) -> Result<(), String> {
    let pk = minisign_verify::PublicKey::decode(&unwrap_b64(pubkey_b64)?)
        .map_err(|e| format!("update key: {e}"))?;
    let sig = minisign_verify::Signature::decode(&unwrap_b64(signature_b64)?)
        .map_err(|e| format!("update signature: {e}"))?;
    pk.verify(data, &sig, false)
        .map_err(|e| format!("the update's signature is not valid ({e})"))
}

/// Ask the release server whether a newer version exists.
pub fn check(gw: &Gateway, current: &str) -> Result<Option<UpdateInfo>, String> {
    let (_, url) = config().ok_or("updates are not configured in this build")?;
    let manifest = gw
        .get_json(url, "update", "update check")
        .map_err(|e| e.to_string())?;
    parse_manifest(&manifest, current)
}

/// Download the installer into `dir` and verify its signature. Returns the verified path;
/// an installer that fails verification is deleted.
pub fn download(
    gw: &Gateway,
    info: &UpdateInfo,
    dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let (pubkey, _) = config().ok_or("updates are not configured in this build")?;
    let dest = dir.join(format!(
        "Kairo-{}-setup.exe",
        info.version.replace(['/', '\\'], "_")
    ));
    gw.download(
        &info.url,
        &dest,
        None, // verified by signature below, before anything uses the file
        MAX_INSTALLER_BYTES,
        "update",
        &format!("update download: {}", info.version),
        on_progress,
    )
    .map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&dest).map_err(|e| e.to_string())?;
    if let Err(e) = verify(pubkey, &info.signature, &bytes) {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("{e}; the download was deleted"));
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn b64(s: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(s)
    }

    /// A key pair and signature in exactly the shape `cargo tauri signer` produces.
    fn signed(data: &[u8]) -> (String, String) {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let sig = minisign::sign(Some(&kp.pk), &kp.sk, Cursor::new(data), None, None).unwrap();
        (
            b64(&kp.pk.to_box().unwrap().to_string()),
            b64(&sig.to_string()),
        )
    }

    #[test]
    fn valid_signature_passes_and_tampering_fails() {
        let installer = b"MZ fake installer bytes";
        let (pk, sig) = signed(installer);
        verify(&pk, &sig, installer).unwrap();
        assert!(
            verify(&pk, &sig, b"MZ fake installer bytez").is_err(),
            "tampered file"
        );
        let (other_pk, _) = signed(b"x");
        assert!(verify(&other_pk, &sig, installer).is_err(), "wrong key");
        assert!(verify(&pk, "not base64!", installer).is_err());
    }

    #[test]
    fn manifest_offers_only_newer_versions() {
        let m = serde_json::json!({
            "version": "0.2.0",
            "notes": "Faster search",
            "platforms": { "windows-x86_64": { "url": "https://github.com/o/r/releases/download/v0.2.0/Kairo_0.2.0_x64-setup.exe", "signature": "c2ln" } }
        });
        let u = parse_manifest(&m, "0.1.9").unwrap().unwrap();
        assert_eq!(u.version, "0.2.0");
        assert_eq!(u.notes, "Faster search");
        assert!(parse_manifest(&m, "0.2.0").unwrap().is_none());
        assert!(parse_manifest(&m, "1.0.0").unwrap().is_none());
        let no_win = serde_json::json!({"version": "9.0.0", "platforms": {}});
        assert!(parse_manifest(&no_win, "0.0.1").is_err());
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(!newer("0.1.0-beta", "0.1.0"));
    }
}
