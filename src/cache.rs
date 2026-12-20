use crate::error::{Error, Result};
use crate::workspace::{self, CACHE_PREFIX, Workspace};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub type Key = u64;
type Payload = Arc<[u8]>;

pub struct Store {
    inner: Mutex<Cache>,
}
struct Cache {
    limit: usize,
    directory: PathBuf,
    workspace: Option<Workspace>,
    hot: HashMap<Key, (Payload, u64)>,
    lru: BTreeSet<(u64, Key)>,
    cold: HashMap<Key, usize>,
    used: usize,
    peak: usize,
    spills: u64,
    sequence: Key,
    tick: u64,
}
impl Store {
    pub fn new(limit: usize, directory: Option<PathBuf>) -> Self {
        let directory = directory.unwrap_or_else(std::env::temp_dir);
        workspace::sweep(&directory, CACHE_PREFIX);
        Self {
            inner: Mutex::new(Cache {
                limit,
                directory,
                workspace: None,
                hot: HashMap::new(),
                lru: BTreeSet::new(),
                cold: HashMap::new(),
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
        let dead: Vec<Key> = c
            .cold
            .keys()
            .filter(|key| !live.contains(key))
            .copied()
            .collect();
        for key in dead {
            let dir = c
                .workspace
                .as_ref()
                .map(Workspace::path)
                .ok_or_else(|| Error::new("RuntimeError", "cache workspace is missing"))?;
            match fs::remove_file(dir.join(key.to_string())) {
                Ok(()) => (),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
                Err(err) => return Err(err.into()),
            }
            c.cold.remove(&key);
        }
        if c.cold.is_empty() {
            c.workspace.take();
        }
        Ok(())
    }
    pub fn bytes_for(&self, keys: &HashSet<Key>) -> Result<usize> {
        let c = self.lock()?;
        Ok(keys.iter().fold(0usize, |total, key| {
            let size = c
                .cold
                .get(key)
                .copied()
                .or_else(|| c.hot.get(key).map(|(payload, _)| payload.len()))
                .unwrap_or(0);
            total.saturating_add(size)
        }))
    }
    pub fn stats(&self) -> Result<Value> {
        let c = self.lock()?;
        Ok(json!({
            "limit_bytes": c.limit, "resident_bytes": c.used, "peak_bytes": c.peak,
            "resident_blocks": c.hot.len(), "backed_blocks": c.cold.len(), "spill_writes": c.spills,
            "backed_bytes": c.cold.values().fold(0usize, |total, size| total.saturating_add(*size)),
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
                    &self.directory,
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
                &self.directory,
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
        workspace: &mut Option<Workspace>,
        directory: &Path,
        cold: &mut HashMap<Key, usize>,
        spills: &mut u64,
        key: Key,
        payload: &[u8],
    ) -> Result<()> {
        if cold.contains_key(&key) {
            return Ok(());
        }
        if workspace.is_none() {
            *workspace = Some(Workspace::new(directory, CACHE_PREFIX)?);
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
        cold.insert(key, payload.len());
        *spills += 1;
        Ok(())
    }
}
