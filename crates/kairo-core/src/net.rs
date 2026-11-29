//! Network policy (README §13.2, ADR-0003). Every outbound request in the core goes through
//! an egress gateway built by [`gateway`], which reads **Offline mode** from the database at
//! that moment: a cloud answer, model download or update check started before the switch was
//! flipped is still refused. If the setting can't be read, no gateway is built (fail closed).

use crate::app::App;
use kairo_egress::{Gateway, Ledger};
use kairo_store::{EgressRecord, Store};
use std::path::Path;

pub const OFFLINE_KEY: &str = "offline";

/// Is Offline mode on? (Missing setting = off.)
pub fn is_offline(store: &Store) -> Result<bool, String> {
    Ok(store
        .setting(OFFLINE_KEY)
        .map_err(|e| format!("settings: {e}"))?
        .as_deref()
        == Some("1"))
}

/// A gateway for `allow`, with Offline mode applied and every request written to the privacy
/// ledger (a fresh connection per write, so it works from any thread).
pub fn gateway(data_dir: &Path, master_key: &[u8; 32], allow: &[&str]) -> Result<Gateway, String> {
    let db = data_dir.join("kairo.db");
    let offline = is_offline(&Store::open(&db, master_key).map_err(|e| e.to_string())?)?;
    let master = *master_key;
    let ledger: Ledger = Box::new(move |e| {
        let store = Store::open(&db, &master).map_err(|e| e.to_string())?;
        store
            .record_egress(&EgressRecord {
                channel: e.channel.clone(),
                destination: e.destination.clone(),
                bytes: e.bytes,
                redactions: e.redactions,
                purpose: e.purpose.clone(),
                chunk_ids: e.chunk_ids.clone(),
            })
            .map_err(|e| e.to_string())
    });
    let scanner = kairo_secrets::Scanner::builtin().map_err(|e| e.to_string())?;
    let mut gw = Gateway::new(allow, scanner, ledger);
    gw.set_offline(offline);
    Ok(gw)
}

impl App {
    pub fn offline(&self) -> Result<bool, String> {
        is_offline(&self.store)
    }

    pub fn set_offline(&self, on: bool) -> Result<(), String> {
        self.store
            .set_setting(OFFLINE_KEY, if on { "1" } else { "0" })
            .map_err(|e| e.to_string())
    }

    /// A gateway for this data folder (see [`gateway`]).
    pub fn gateway(&self, allow: &[&str]) -> Result<Gateway, String> {
        gateway(&self.data_dir, &self.master_key, allow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_setting_reaches_every_new_gateway() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();
        assert!(!app.offline().unwrap());
        assert!(
            !app.gateway(kairo_egress::MODEL_ALLOWLIST)
                .unwrap()
                .is_offline()
        );
        app.set_offline(true).unwrap();
        assert!(app.offline().unwrap());
        let gw = app.gateway(kairo_egress::DEFAULT_ALLOWLIST).unwrap();
        assert!(gw.is_offline());
        let r = gw.get_json("https://integrate.api.nvidia.com/x", "test", "test");
        assert!(matches!(r, Err(kairo_egress::Error::Offline)), "{r:?}");
        assert!(
            app.store.egress_log(10).unwrap().is_empty(),
            "a refused request leaves no ledger row"
        );
        app.set_offline(false).unwrap();
        assert!(
            !app.gateway(kairo_egress::DEFAULT_ALLOWLIST)
                .unwrap()
                .is_offline()
        );
    }
}
