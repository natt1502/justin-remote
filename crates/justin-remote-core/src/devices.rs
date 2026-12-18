use crate::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_remote_port")]
    pub remote_port: u16,
    #[serde(default = "default_pair_port")]
    pub pair_port: u16,
    #[serde(default = "default_companion_port")]
    pub companion_port: u16,
    #[serde(default)]
    pub paired: bool,
    #[serde(default)]
    pub last_seen_ms: i64,
}

fn default_remote_port() -> u16 {
    6466
}
fn default_pair_port() -> u16 {
    6467
}
fn default_companion_port() -> u16 {
    8788
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct DeviceStore {
    path: PathBuf,
    devices: Arc<RwLock<Vec<DeviceRecord>>>,
}

impl DeviceStore {
    pub fn load_or_init(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join("devices.json");
        let list: Vec<DeviceRecord> = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(Self {
            path,
            devices: Arc::new(RwLock::new(list)),
        })
    }

    pub fn list(&self) -> Vec<DeviceRecord> {
        self.devices.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn get(&self, id: &str) -> Option<DeviceRecord> {
        self.devices
            .read()
            .ok()
            .and_then(|g| g.iter().find(|d| d.id == id).cloned())
    }

    pub fn upsert(&self, mut record: DeviceRecord) -> Result<DeviceRecord> {
        record.last_seen_ms = now_ms();
        if let Ok(mut guard) = self.devices.write() {
            if let Some(existing) = guard.iter_mut().find(|d| d.id == record.id) {
                existing.name = record.name.clone();
                existing.host = record.host.clone();
                existing.remote_port = record.remote_port;
                existing.pair_port = record.pair_port;
                existing.companion_port = record.companion_port;
                existing.paired = existing.paired || record.paired;
                existing.last_seen_ms = record.last_seen_ms;
                record = existing.clone();
            } else {
                guard.push(record.clone());
            }
            self.persist_locked(&guard)?;
        }
        Ok(record)
    }

    pub fn upsert_discovered(
        &self,
        id: &str,
        name: &str,
        host: &str,
        remote_port: u16,
    ) -> Result<()> {
        if let Ok(mut guard) = self.devices.write() {
            if let Some(existing) = guard
                .iter_mut()
                .find(|d| d.id == id || d.host == host || (!name.is_empty() && d.name == name))
            {
                existing.host = host.to_string();
                if !name.is_empty() {
                    existing.name = name.to_string();
                }
                existing.remote_port = remote_port;
                existing.last_seen_ms = now_ms();
            } else {
                guard.push(DeviceRecord {
                    id: id.to_string(),
                    name: if name.is_empty() {
                        host.to_string()
                    } else {
                        name.to_string()
                    },
                    host: host.to_string(),
                    remote_port,
                    pair_port: 6467,
                    companion_port: 8788,
                    paired: false,
                    last_seen_ms: now_ms(),
                });
            }
            self.persist_locked(&guard)?;
        }
        Ok(())
    }

    pub fn set_paired(&self, id: &str, paired: bool) -> Result<()> {
        if let Ok(mut guard) = self.devices.write() {
            if let Some(existing) = guard.iter_mut().find(|d| d.id == id) {
                existing.paired = paired;
                existing.last_seen_ms = now_ms();
            }
            self.persist_locked(&guard)?;
        }
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let mut removed = false;
        if let Ok(mut guard) = self.devices.write() {
            let before = guard.len();
            guard.retain(|d| d.id != id);
            removed = guard.len() < before;
            if removed {
                self.persist_locked(&guard)?;
            }
        }
        Ok(removed)
    }

    fn persist_locked(&self, devices: &[DeviceRecord]) -> Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(devices)?;
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}
