//! Location and network lookups remembered per address.
//!
//! People switch between the same few addresses (home, a VPN server or two, the office, the
//! phone's hotspot). Each lookup is kept for a week in `cache/intel.json`, so going back to an
//! address costs no request to ip-api.com or ipwho.is. Threat-feed flags are not cached here: they
//! are worked out fresh from the locally cached feeds every time.

use super::intel::IpIntel;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;

/// How long a lookup stays good: an address rarely moves city or owner within a week.
pub const TTL_DAYS: i64 = 7;
/// Addresses kept; the oldest go first.
const CAP: usize = 256;

#[derive(Serialize, Deserialize, Clone)]
struct Cached {
    at: DateTime<Utc>,
    intel: IpIntel,
}

pub struct IntelCache {
    path: PathBuf,
    entries: HashMap<IpAddr, Cached>,
}

impl IntelCache {
    pub fn load(path: PathBuf) -> Self {
        let entries = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { path, entries }
    }

    /// The location part of an earlier lookup for `ip`, if it is younger than [`TTL_DAYS`].
    pub fn get(&self, ip: IpAddr) -> Option<IpIntel> {
        let c = self.entries.get(&ip)?;
        (Utc::now() - c.at < ChronoDuration::days(TTL_DAYS)).then(|| c.intel.clone())
    }

    /// Remember a lookup (without feed flags) and save the cache.
    pub fn put(&mut self, ip: IpAddr, intel: &IpIntel) {
        let intel = IpIntel { tor: None, attacker: None, abuser: None, ..intel.clone() };
        self.entries.insert(ip, Cached { at: Utc::now(), intel });
        if self.entries.len() > CAP {
            let cutoff = Utc::now() - ChronoDuration::days(TTL_DAYS);
            self.entries.retain(|_, c| c.at > cutoff);
            while self.entries.len() > CAP {
                let Some(oldest) = self.entries.iter().min_by_key(|(_, c)| c.at).map(|(ip, _)| *ip) else {
                    break;
                };
                self.entries.remove(&oldest);
            }
        }
        if let Ok(json) = serde_json::to_vec(&self.entries) {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = crate::history::write_private(&self.path, &json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_lookups_but_not_feed_flags() {
        let dir = std::env::temp_dir().join(format!("iptrail-intel-cache-{}", std::process::id()));
        let path = dir.join("intel.json");
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let intel = IpIntel { city: Some("Testville".into()), tor: Some(true), ..Default::default() };
        let mut c = IntelCache::load(path.clone());
        assert!(c.get(ip).is_none());
        c.put(ip, &intel);
        let back = IntelCache::load(path).get(ip).expect("saved and reloaded");
        assert_eq!(back.city.as_deref(), Some("Testville"));
        assert_eq!(back.tor, None, "feed flags are worked out fresh, not cached");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_lookups_expire() {
        let ip: IpAddr = "198.51.100.4".parse().unwrap();
        let mut c =
            IntelCache { path: std::env::temp_dir().join("iptrail-unused.json"), entries: HashMap::new() };
        c.entries.insert(
            ip,
            Cached { at: Utc::now() - ChronoDuration::days(TTL_DAYS + 1), intel: IpIntel::default() },
        );
        assert!(c.get(ip).is_none());
    }
}
