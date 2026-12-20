use crate::cache::{Key, Store};
use crate::error::{Error, Result, index};
use crate::media::{self, Format, Frame};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const COMMANDS: &[(&str, &str)] = &[
    ("read", "NAME FILE [START STOP]"),
    ("cut", "DEST SOURCE START STOP"),
    ("join", "DEST SOURCE [SOURCE ...]"),
    ("pipe", "NAME PROGRAM [ARG ...]"),
    ("audio", "NAME FILE"),
    ("frame", "NAME INDEX OUTPUT.png"),
    ("replace", "NAME INDEX IMAGE"),
    ("write", "NAME OUTPUT.mp4"),
    ("drop", "NAME"),
    ("undo", ""),
    ("redo", ""),
    ("clear-history", ""),
    ("stats", ""),
    ("help", ""),
];

type Clip = Arc<[Frame]>;
type State = BTreeMap<String, Clip>;

pub struct Session {
    format: Format,
    timeout: Duration,
    crf: u32,
    cache: Store,
    clips: State,
    past: VecDeque<State>,
    future: VecDeque<State>,
    history: usize,
    history_limit: usize,
    history_bytes: usize,
    restricted_media: bool,
}
impl Session {
    pub fn new(
        size: &str,
        fps: u32,
        ram_mib: usize,
        history: (usize, usize),
        temp_dir: Option<PathBuf>,
        seconds: f64,
        crf: u32,
    ) -> Result<Self> {
        let size = size.to_ascii_lowercase();
        let parse = || Error::value("dimensions must be positive even integers");
        let (w, h) = size.split_once('x').ok_or_else(parse)?;
        let width: u32 = w.trim().parse().map_err(|_| parse())?;
        let height: u32 = h.trim().parse().map_err(|_| parse())?;
        if width < 2 || height < 2 || (width | height) & 1 != 0 {
            return Err(parse());
        }
        let rgb_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|x| x.checked_mul(3))
            .filter(|n| *n <= 256 * 1024 * 1024)
            .ok_or_else(|| Error::value("RGB frame exceeds the 256 MiB working-frame limit"))?;
        if !(1..=240).contains(&fps) || 48_000 % fps != 0 {
            return Err(Error::value("fps must divide 48000 and be in [1, 240]"));
        }
        let timeout = Duration::try_from_secs_f64(seconds)
            .map_err(|_| Error::value("invalid CRF or timeout"))?;
        if crf > 51 || timeout.is_zero() {
            return Err(Error::value("invalid CRF or timeout"));
        }
        let limit = ram_mib
            .checked_mul(1024 * 1024)
            .ok_or_else(|| Error::value("cache limit is too large"))?;
        let history_limit = history
            .1
            .checked_mul(1024 * 1024)
            .ok_or_else(|| Error::value("history budget is too large"))?;
        Ok(Self {
            format: Format {
                width,
                height,
                fps,
                rgb_bytes,
            },
            timeout,
            crf,
            cache: Store::new(limit, temp_dir),
            clips: State::new(),
            past: VecDeque::new(),
            future: VecDeque::new(),
            history: if history_limit == 0 { 0 } else { history.0 },
            history_limit,
            history_bytes: 0,
            restricted_media: false,
        })
    }
    pub fn restrict_media(&mut self) {
        self.restricted_media = true;
    }
    fn keys<'a>(states: impl Iterator<Item = &'a State>) -> HashSet<Key> {
        let mut seen = HashSet::new();
        let mut live = HashSet::<Key>::new();
        for state in states {
            for clip in state.values() {
                if seen.insert(Arc::as_ptr(clip).cast::<Frame>()) {
                    for (picture, audio) in clip.iter() {
                        live.insert(*picture);
                        live.extend(audio);
                    }
                }
            }
        }
        live
    }
    fn collect(&mut self) -> Result<()> {
        let current = Self::keys(std::iter::once(&self.clips));
        loop {
            let mut history = Self::keys(self.past.iter().chain(&self.future));
            history.retain(|key| !current.contains(key));
            let bytes = self.cache.bytes_for(&history)?;
            if bytes <= self.history_limit {
                self.history_bytes = bytes;
                history.extend(current);
                return self.cache.collect(&history);
            }
            // Discard the furthest undo/redo states; preserve the current clips.
            if self.past.pop_front().is_none() {
                self.future.pop_front();
            }
        }
    }
    pub fn stats(&self) -> Result<Value> {
        let mut value = self.cache.stats()?;
        let sizes: BTreeMap<_, _> = self.clips.iter().map(|(k, v)| (k, v.len())).collect();
        value["size"] = json!([self.format.width, self.format.height]);
        value["fps"] = json!(self.format.fps);
        value["clips"] = json!(sizes);
        value["undo"] = json!(self.past.len());
        value["redo"] = json!(self.future.len());
        value["history_bytes"] = json!(self.history_bytes);
        value["history_limit_bytes"] = json!(self.history_limit);
        Ok(value)
    }
    fn get(&self, name: &str) -> Result<&Clip> {
        self.clips
            .get(name)
            .ok_or_else(|| Error::new("KeyError", format!("unknown clip: {name}")))
    }
    fn save(history: usize, stack: &mut VecDeque<State>, state: State) {
        if history != 0 {
            if stack.len() == history {
                stack.pop_front();
            }
            stack.push_back(state);
        }
    }
    fn commit(&mut self, name: &str, clip: Option<Clip>) -> Result<()> {
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return Err(Error::value("clip name must be one word"));
        }
        if clip.as_ref().is_some_and(|c| c.is_empty()) {
            return Err(Error::value("empty clip"));
        }
        let mut state = self.clips.clone();
        if let Some(clip) = clip {
            state.insert(name.into(), clip);
        } else if state.remove(name).is_none() {
            return Err(Error::new("KeyError", format!("unknown clip: {name}")));
        }
        Self::save(
            self.history,
            &mut self.past,
            std::mem::replace(&mut self.clips, state),
        );
        self.future.clear();
        Ok(())
    }
    pub fn run(&mut self, words: &[String]) -> Result<Option<Value>> {
        let Some((op, args)) = words.split_first() else {
            return Ok(None);
        };
        let op = op.as_str();
        let description = COMMANDS
            .iter()
            .find_map(|(k, v)| (op == *k).then_some(*v))
            .ok_or_else(|| Error::value(format!("unknown command {op:?}, try help")))?;
        let valid = match op {
            "read" => matches!(args.len(), 2 | 4),
            "join" | "pipe" => args.len() >= 2,
            _ => args.len() == description.split_whitespace().count(),
        };
        if !valid {
            return Err(Error::value(format!("usage: {op} {description}")));
        }
        if op == "help" {
            return Ok(Some(json!(
                COMMANDS.iter().copied().collect::<BTreeMap<_, _>>()
            )));
        }
        let result = match op {
            "undo" | "redo" => {
                let (src, dst) = if op == "undo" {
                    (&mut self.past, &mut self.future)
                } else {
                    (&mut self.future, &mut self.past)
                };
                if let Some(state) = src.pop_back() {
                    Self::save(self.history, dst, std::mem::replace(&mut self.clips, state));
                    Ok(())
                } else {
                    Err(Error::value(format!("nothing to {op}")))
                }
            }
            "clear-history" => {
                self.past.clear();
                self.future.clear();
                Ok(())
            }
            "stats" => Ok(()),
            _ => self.execute(op, &args[0], &args[1..]),
        };
        let gc = self.collect();
        result?;
        gc?;
        Ok(Some(self.stats()?))
    }
    fn execute(&mut self, op: &str, name: &str, args: &[String]) -> Result<()> {
        let fmt = self.format;
        let next: Clip = match op {
            "read" => {
                let (start, count) = if args.len() == 3 {
                    let message = "expected 0 <= start < stop";
                    let start = index(&args[1], message)?;
                    let stop = index(&args[2], message)?;
                    if stop <= start {
                        return Err(Error::value(message));
                    }
                    (start, Some(stop - start))
                } else {
                    (0, None)
                };
                let source = media::probe(Path::new(&args[0]), self.restricted_media)?;
                if !source.video {
                    return Err(Error::value("no video stream"));
                }
                let frames = media::pictures(&source, fmt, start, count, &self.cache, false)?;
                if frames.is_empty() || count.is_some_and(|n| n != frames.len()) {
                    return Err(Error::value("requested range exceeds source"));
                }
                if source.audio {
                    let audio = media::soundtrack(&source, fmt, start, frames.len(), &self.cache)?;
                    frames
                        .into_iter()
                        .zip(audio.into_iter().map(Some))
                        .collect()
                } else {
                    frames.into_iter().map(|v| (v, None)).collect()
                }
            }
            "cut" => {
                let clip = self.get(&args[0])?;
                let message = "expected 0 <= start < stop <= clip length";
                let a = index(&args[1], message)?;
                let b = index(&args[2], message)?;
                if a >= b || b > clip.len() {
                    return Err(Error::value(message));
                }
                Arc::from(&clip[a..b])
            }
            "join" => {
                let mut joined = Vec::new();
                for name in args {
                    joined.extend_from_slice(self.get(name)?);
                }
                joined.into()
            }
            "drop" => return self.commit(name, None),
            _ => {
                let clip = self.get(name)?;
                match op {
                    "pipe" => media::filtered(&self.cache, clip, fmt, args, self.timeout)?.into(),
                    "audio" => {
                        let source = media::probe(Path::new(&args[0]), self.restricted_media)?;
                        if !source.audio {
                            return Err(Error::value("no audio stream"));
                        }
                        let track = media::soundtrack(&source, fmt, 0, clip.len(), &self.cache)?;
                        clip.iter()
                            .zip(track)
                            .map(|(&(v, _), a)| (v, Some(a)))
                            .collect()
                    }
                    "frame" | "replace" => {
                        let i = args[0]
                            .parse::<usize>()
                            .ok()
                            .filter(|i| *i < clip.len())
                            .ok_or_else(|| Error::new("IndexError", "frame out of range"))?;
                        let path = Path::new(&args[1]);
                        if op == "frame" {
                            return media::snapshot(&self.cache, clip[i].0, fmt, path);
                        }
                        let source = media::probe(path, self.restricted_media)?;
                        if !source.video {
                            return Err(Error::value("no image stream"));
                        }
                        let key = *media::pictures(&source, fmt, 0, Some(1), &self.cache, true)?
                            .first()
                            .ok_or_else(|| Error::value("no image decoded"))?;
                        let mut frames = clip.to_vec();
                        frames[i].0 = key;
                        frames.into()
                    }
                    "write" => {
                        return media::encode(
                            &self.cache,
                            clip,
                            fmt,
                            Path::new(&args[0]),
                            self.crf,
                        );
                    }
                    _ => unreachable!("commands validated"),
                }
            }
        };
        self.commit(name, Some(next))
    }
}

pub fn parse_words(line: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some('"') if ch == '\\' => {
                let next = chars
                    .next()
                    .ok_or_else(|| Error::value("No escaped character"))?;
                if !matches!(next, '"' | '\\') {
                    word.push('\\');
                }
                word.push(next);
            }
            Some(_) => word.push(ch),
            None if ch == '#' => break,
            None if matches!(ch, ' ' | '\t' | '\r' | '\n') => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            None if matches!(ch, '\'' | '"') => {
                started = true;
                quote = Some(ch);
            }
            None => {
                started = true;
                word.push(if ch == '\\' {
                    chars
                        .next()
                        .ok_or_else(|| Error::value("No escaped character"))?
                } else {
                    ch
                });
            }
        }
    }
    if quote.is_some() {
        return Err(Error::value("No closing quotation"));
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_budget_counts_only_unique_noncurrent_payload() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::new("4x4", 30, 0, (12, 1), Some(dir.path().into()), 10.0, 17).unwrap();
        // Deterministic incompressible synthetic payload larger than the history budget.
        let mut seed = 1u32;
        let data: Vec<u8> = (0..2 * 1024 * 1024)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        let big = s.cache.add(&data).unwrap();
        s.commit("a", Some(vec![(big, None)].into())).unwrap();
        s.collect().unwrap();
        assert_eq!(s.history_bytes, 0);
        assert!(s.cache.stats().unwrap()["backed_bytes"].as_u64().unwrap() > 1024 * 1024);
        s.commit("b", Some(s.get("a").unwrap().clone())).unwrap();
        s.collect().unwrap();
        assert_eq!(s.past.len(), 2); // shared payload shouldn't consume history budget
        assert_eq!(s.history_bytes, 0);
        s.commit("b", None).unwrap();
        s.commit("a", None).unwrap();
        s.collect().unwrap();
        assert_eq!(s.history_bytes, 0);
        assert_eq!(s.cache.stats().unwrap()["backed_bytes"], 0);
        assert!(s.clips.is_empty());
        assert!(s.past.is_empty());
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}
