use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::UNIX_EPOCH;

pub const CACHE_SIZE: usize = 512;
pub const BATCH_SIZE: usize = 64;

/// Whether a row's modification date is worth asking for: files and folders, never apps, Store
/// apps or `shell:` paths.
pub fn wants_meta(path: &str, is_app: bool) -> bool {
    !is_app && !path.is_empty() && !path.to_ascii_lowercase().starts_with("shell:")
}

/// Modification times by path, plus the requests still in flight. Each popup opening starts a new
/// generation, and answers of an older one are dropped. A path that failed stays known (as `None`)
/// and is not asked for again until the next opening.
pub struct MetaCache {
    capacity: usize,
    generation: u64,
    entries: HashMap<String, Option<i64>>,
    order: VecDeque<String>,
    pending: HashSet<String>,
}

impl MetaCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            generation: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Forgets everything and starts a new generation.
    pub fn clear(&mut self) {
        self.generation += 1;
        self.entries.clear();
        self.order.clear();
        self.pending.clear();
    }

    /// The paths with neither an answer nor a pending request, each once. They become pending.
    pub fn wanted<'a>(&mut self, paths: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut out = Vec::new();
        for path in paths {
            if !self.entries.contains_key(path) && self.pending.insert(path.to_owned()) {
                out.push(path.to_owned());
            }
        }
        out
    }

    /// The saved answer: `Some(None)` for a path that failed.
    pub fn get(&self, path: &str) -> Option<Option<i64>> {
        self.entries.get(path).copied()
    }

    /// Keeps an answer of `generation`. Answers of any other generation are ignored; returns
    /// whether it was kept.
    pub fn insert(&mut self, generation: u64, path: String, modified: Option<i64>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.pending.remove(&path);
        if self.entries.insert(path.clone(), modified).is_none() {
            self.order.push_back(path);
            if self.order.len() > self.capacity
                && let Some(oldest) = self.order.pop_front()
            {
                self.entries.remove(&oldest);
            }
        }
        true
    }
}

struct Request {
    generation: u64,
    paths: Vec<String>,
}

/// Reads modification times on its own thread. `on_loaded` runs on that thread.
#[derive(Clone)]
pub struct MetaLoader {
    requests: Sender<Request>,
}

impl MetaLoader {
    pub fn start(on_loaded: impl Fn(u64, Vec<(String, Option<i64>)>) + Send + 'static) -> Self {
        let (requests, receiver) = mpsc::channel::<Request>();
        thread::spawn(move || {
            while let Ok(request) = receiver.recv() {
                let answers = request
                    .paths
                    .into_iter()
                    .map(|path| {
                        let modified = modified_ms(&path);
                        (path, modified)
                    })
                    .collect();
                on_loaded(request.generation, answers);
            }
        });
        Self { requests }
    }

    /// Sends the paths in batches of at most `BATCH_SIZE`.
    pub fn request(&self, generation: u64, paths: Vec<String>) {
        for batch in paths.chunks(BATCH_SIZE) {
            let _ = self.requests.send(Request {
                generation,
                paths: batch.to_vec(),
            });
        }
    }
}

fn modified_ms(path: &str) -> Option<i64> {
    let modified = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()?;
    match modified.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).ok(),
        Err(before) => i64::try_from(before.duration().as_millis())
            .ok()
            .map(|millis| -millis),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_and_folders_want_a_date() {
        assert!(wants_meta(r"C:\Users\ana\nota.txt", false));
        assert!(!wants_meta(r"C:\ProgramData\Start Menu\App.lnk", true));
        assert!(!wants_meta(r"shell:AppsFolder\Contoso.App_x!App", false));
        assert!(!wants_meta(r"SHELL:AppsFolder\x", false));
        assert!(!wants_meta("", false));
    }

    #[test]
    fn asks_once_per_path() {
        let mut cache = MetaCache::new(8);
        assert_eq!(cache.wanted(["a", "b", "a"]), vec!["a", "b"]);
        assert!(cache.wanted(["a", "b"]).is_empty());
        assert_eq!(cache.wanted(["b", "c"]), vec!["c"]);
    }

    #[test]
    fn answered_paths_are_not_asked_again() {
        let mut cache = MetaCache::new(8);
        let generation = cache.generation();
        cache.wanted(["a"]);
        assert!(cache.insert(generation, "a".into(), Some(5)));
        assert_eq!(cache.get("a"), Some(Some(5)));
        assert!(cache.wanted(["a"]).is_empty());
    }

    #[test]
    fn a_failure_is_kept_until_the_next_opening() {
        let mut cache = MetaCache::new(8);
        let generation = cache.generation();
        cache.wanted(["gone"]);
        cache.insert(generation, "gone".into(), None);
        assert_eq!(cache.get("gone"), Some(None));
        assert!(cache.wanted(["gone"]).is_empty());
        cache.clear();
        assert_eq!(cache.get("gone"), None);
        assert_eq!(cache.wanted(["gone"]), vec!["gone"]);
    }

    #[test]
    fn clearing_starts_a_new_generation_and_drops_old_answers() {
        let mut cache = MetaCache::new(8);
        let old = cache.generation();
        cache.wanted(["a"]);
        cache.clear();
        assert_eq!(cache.generation(), old + 1);
        assert!(!cache.insert(old, "a".into(), Some(1)));
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.wanted(["a"]), vec!["a"]);
        assert!(cache.insert(cache.generation(), "a".into(), Some(2)));
        assert_eq!(cache.get("a"), Some(Some(2)));
    }

    #[test]
    fn an_answer_for_an_unrequested_path_still_enters_the_cache() {
        let mut cache = MetaCache::new(8);
        let generation = cache.generation();
        assert!(cache.insert(generation, "x".into(), Some(9)));
        assert_eq!(cache.get("x"), Some(Some(9)));
    }

    #[test]
    fn drops_the_oldest_beyond_capacity() {
        let mut cache = MetaCache::new(2);
        let generation = cache.generation();
        cache.insert(generation, "a".into(), Some(1));
        cache.insert(generation, "b".into(), Some(2));
        cache.insert(generation, "c".into(), Some(3));
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.get("b"), Some(Some(2)));
        assert_eq!(cache.get("c"), Some(Some(3)));
        assert_eq!(cache.wanted(["a"]), vec!["a"]);
    }

    #[test]
    fn reads_the_modification_time_of_a_real_file() {
        let path = std::env::temp_dir().join("tex-meta-client-test.txt");
        std::fs::write(&path, b"x").unwrap();
        let modified = modified_ms(path.to_str().unwrap()).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        assert!((now - modified).abs() < 60_000);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(modified_ms(path.to_str().unwrap()), None);
    }
}
