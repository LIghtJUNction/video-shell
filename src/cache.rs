use crate::error::{Error, Result};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

pub type Key = u64;
type Payload = Arc<[u8]>;

pub struct Store {
    inner: Mutex<Cache>,
}
struct Cache {
    limit: usize,
    directory: Option<PathBuf>,
    workspace: Option<TempDir>,
    hot: HashMap<Key, (Payload, u64)>,
    lru: BTreeSet<(u64, Key)>,
    cold: HashSet<Key>,
    used: usize,
    peak: usize,
    spills: u64,
    sequence: Key,
    tick: u64,
}
impl Store {
    pub fn new(limit: usize, directory: Option<PathBuf>) -> Self {
        Self {
            inner: Mutex::new(Cache {
                limit,
                directory,
                workspace: None,
                hot: HashMap::new(),
                lru: BTreeSet::new(),
                cold: HashSet::new(),
                used: 0,
                peak: 0,
                spills: 0,
                sequence: 0,
                tick: 0,
            }),
        }
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Cache>> {
        self.inner
            .lock()
            .map_err(|_| Error::new("RuntimeError", "cache lock poisoned"))
    }
    pub fn add(&self, data: &[u8]) -> Result<Key> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(data)?;
        let payload = encoder.finish()?.into();
        let mut c = self.lock()?;
        c.sequence += 1;
        let key = c.sequence;
        c.admit(key, payload)?;
        Ok(key)
    }
    pub fn get(&self, key: Key) -> Result<Vec<u8>> {
        let payload = {
            let mut c = self.lock()?;
            c.tick += 1;
            let tick = c.tick;
            if let Some((data, time)) = c.hot.get_mut(&key) {
                let old = *time;
                *time = tick;
                let payload = data.clone();
                c.lru.remove(&(old, key));
                c.lru.insert((tick, key));
                payload
            } else {
                let path = c
                    .workspace
                    .as_ref()
                    .ok_or_else(|| Error::new("RuntimeError", "cache block is missing"))?
                    .path()
                    .join(key.to_string());
                let payload: Payload = fs::read(path)?.into();
                if payload.len() <= c.limit {
                    c.admit(key, payload.clone())?;
                }
                payload
            }
        };
        let mut out = Vec::new();
        ZlibDecoder::new(payload.as_ref()).read_to_end(&mut out)?;
        Ok(out)
    }
    pub fn collect(&self, live: &HashSet<Key>) -> Result<()> {
        let mut c = self.lock()?;
        let dead: Vec<Key> = c
            .hot
            .keys()
            .filter(|k| !live.contains(k))
            .copied()
            .collect();
        for key in dead {
            if let Some((payload, tick)) = c.hot.remove(&key) {
                c.lru.remove(&(tick, key));
                c.used -= payload.len();
            }
        }
        let dead: Vec<Key> = c.cold.difference(live).copied().collect();
        for key in dead {
            let dir = c
                .workspace
                .as_ref()
                .map(TempDir::path)
                .unwrap_or(Path::new("."));
            match fs::remove_file(dir.join(key.to_string())) {
                Ok(()) => (),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
                Err(err) => return Err(err.into()),
            }
            c.cold.remove(&key);
        }
        Ok(())
    }
    pub fn stats(&self) -> Result<Value> {
        let c = self.lock()?;
        Ok(json!({
            "limit_bytes": c.limit, "resident_bytes": c.used, "peak_bytes": c.peak,
            "resident_blocks": c.hot.len(), "backed_blocks": c.cold.len(), "spill_writes": c.spills,
        }))
    }
}
impl Cache {
    fn admit(&mut self, key: Key, payload: Payload) -> Result<()> {
        while let Some(&(tick, old)) = self.lru.first() {
            if payload.len() <= self.limit.saturating_sub(self.used) {
                break;
            }
            {
                let data = &self.hot[&old].0;
                Self::spill(
                    &mut self.workspace,
                    self.directory.as_deref(),
                    &mut self.cold,
                    &mut self.spills,
                    old,
                    data,
                )?;
            }
            self.lru.remove(&(tick, old));
            self.used -= self.hot.remove(&old).expect("matching LRU key").0.len();
        }
        if payload.len() > self.limit {
            Self::spill(
                &mut self.workspace,
                self.directory.as_deref(),
                &mut self.cold,
                &mut self.spills,
                key,
                &payload,
            )
        } else {
            self.tick += 1;
            self.lru.insert((self.tick, key));
            self.used += payload.len();
            self.peak = self.peak.max(self.used);
            self.hot.insert(key, (payload, self.tick));
            Ok(())
        }
    }
    fn spill(
        workspace: &mut Option<TempDir>,
        directory: Option<&Path>,
        cold: &mut HashSet<Key>,
        spills: &mut u64,
        key: Key,
        payload: &[u8],
    ) -> Result<()> {
        if cold.contains(&key) {
            return Ok(());
        }
        if workspace.is_none() {
            let mut builder = tempfile::Builder::new();
            builder.prefix("video-shell-");
            *workspace = Some(match directory {
                Some(dir) => builder.tempdir_in(dir)?,
                None => builder.tempdir()?,
            });
        }
        let path = workspace
            .as_ref()
            .expect("workspace initialized")
            .path()
            .join(key.to_string());
        if let Err(err) = fs::write(&path, payload) {
            let _ = fs::remove_file(path);
            return Err(err.into());
        }
        cold.insert(key);
        *spills += 1;
        Ok(())
    }
}
