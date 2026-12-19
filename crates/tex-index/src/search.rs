use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use crate::entry::{ROOT, Record};
use crate::matcher::{MatchKind, Query};
use crate::normalize::{fold, fold_into};
use crate::volume::{FolderMask, VolumeIndex};

const CHUNK: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Apps,
    Files,
    Folders,
}

pub struct SearchRequest<'a> {
    pub query: &'a Query,
    pub filter: Filter,
    pub limit: usize,
    pub home: Option<&'a str>,
    pub include_hidden: bool,
    pub include_system: bool,
    pub excluded_folders: &'a [&'a str],
    pub categories: Categories,
    pub app_roots: &'a [&'a str],
}

/// Which kinds of results a search may return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Categories {
    pub apps: bool,
    pub files: bool,
    pub folders: bool,
}

impl Categories {
    pub const ALL: Self = Self {
        apps: true,
        files: true,
        folders: true,
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    pub is_dir: bool,
    pub is_app: bool,
}

/// How many results each category has after every filter, before the limit and the tab filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub apps: u32,
    pub folders: u32,
    pub files: u32,
}

impl Counts {
    fn add(&mut self, other: Counts) {
        self.apps += other.apps;
        self.folders += other.folders;
        self.files += other.files;
    }
}

/// `hits` are the best ones of the request's filter, `total` how many results that filter has and
/// `counts` how many each category has, whatever the filter is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchOutcome {
    pub hits: Vec<Hit>,
    pub total: u32,
    pub counts: Counts,
}

type Key = (bool, Reverse<MatchKind>, Reverse<MatchKind>, bool, u16, u16);

struct Prepared<'a> {
    volume: &'a VolumeIndex,
    home: Option<Record>,
    app_roots: Vec<Record>,
    excluded: Vec<Record>,
    folders: Vec<u8>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Candidate {
    key: Key,
    name: String,
    volume: usize,
    record: Record,
    is_dir: bool,
    is_app: bool,
}

/// Searches all volumes in parallel and returns the best `limit` hits, best first.
/// Returns `None` if `cancelled` became true before the search finished.
pub fn search(
    volumes: &[&VolumeIndex],
    request: &SearchRequest,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<SearchOutcome> {
    let query = request.query;
    let volumes: Vec<&VolumeIndex> = volumes
        .iter()
        .copied()
        .filter(|volume| query.drive().is_none_or(|drive| drive == volume.letter()))
        .collect();
    let parallelism = thread::available_parallelism().map_or(1, |n| n.get());
    let masks = folder_masks(&volumes, query, parallelism, cancelled)?;
    let prepared: Vec<Prepared> = volumes
        .into_iter()
        .zip(masks)
        .filter(|(_, folders)| covers(folders, query.folder_count()))
        .map(|(volume, folders)| Prepared {
            volume,
            home: request.home.and_then(|home| volume.cached_lookup(home)),
            app_roots: request
                .app_roots
                .iter()
                .filter_map(|root| volume.cached_lookup(root))
                .collect(),
            excluded: request
                .excluded_folders
                .iter()
                .filter_map(|folder| volume.cached_lookup(folder))
                .collect(),
            folders,
        })
        .collect();
    let chunks: Vec<(usize, usize)> = prepared
        .iter()
        .enumerate()
        .flat_map(|(v, target)| {
            (0..target.volume.entries().len())
                .step_by(CHUNK)
                .map(move |start| (v, start))
        })
        .collect();
    let next = AtomicUsize::new(0);
    let threads = parallelism.min(chunks.len().max(1));

    let results: Vec<Option<Worker>> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut worker = Worker::new(request);
                    loop {
                        if cancelled() {
                            return None;
                        }
                        let Some(&(v, start)) = chunks.get(next.fetch_add(1, Ordering::Relaxed))
                        else {
                            return Some(worker);
                        };
                        worker.scan(&prepared[v], v, start);
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().expect("search worker panicked"))
            .collect()
    });

    let mut counts = Counts::default();
    let mut candidates = Vec::new();
    for worker in results {
        let worker = worker?;
        counts.add(worker.counts);
        candidates.extend(worker.heap.into_vec());
    }
    let total = match request.filter {
        Filter::All => counts.apps + counts.folders + counts.files,
        Filter::Apps => counts.apps,
        Filter::Files => counts.files,
        Filter::Folders => counts.folders,
    };
    candidates.sort();
    candidates.truncate(request.limit);
    let hits = candidates
        .into_iter()
        .filter_map(|c| {
            Some(Hit {
                path: prepared[c.volume].volume.path(c.record)?,
                is_dir: c.is_dir,
                is_app: c.is_app,
            })
        })
        .collect();
    Some(SearchOutcome {
        hits,
        total,
        counts,
    })
}

/// For each volume, one byte per entry with bit `i` set on directories matching folder `i` of
/// the query, filled in parallel. Empty vectors when the query has no folders. `None` if
/// cancelled.
fn folder_masks(
    volumes: &[&VolumeIndex],
    query: &Query,
    parallelism: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<Vec<u8>>> {
    let mut masks: Vec<Vec<u8>> = vec![Vec::new(); volumes.len()];
    if query.folder_count() == 0 {
        return Some(masks);
    }
    for (mask, volume) in masks.iter_mut().zip(volumes) {
        mask.resize(volume.entries().len(), 0);
    }
    let jobs: Vec<(usize, usize, &mut [u8])> = masks
        .iter_mut()
        .enumerate()
        .flat_map(|(v, mask)| {
            mask.chunks_mut(CHUNK)
                .enumerate()
                .map(move |(i, bits)| (v, i * CHUNK, bits))
        })
        .collect();
    let threads = parallelism.min(jobs.len().max(1));
    let jobs = Mutex::new(jobs);
    let stopped = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut scratch = String::new();
                loop {
                    if cancelled() {
                        stopped.store(true, Ordering::Relaxed);
                        return;
                    }
                    let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).pop();
                    let Some((v, start, bits)) = job else {
                        return;
                    };
                    mark_folders(volumes[v], query, start, bits, &mut scratch);
                }
            });
        }
    });
    drop(jobs);
    (!stopped.into_inner()).then_some(masks)
}

fn mark_folders(
    volume: &VolumeIndex,
    query: &Query,
    start: usize,
    mask: &mut [u8],
    scratch: &mut String,
) {
    let entries = &volume.entries()[start..start + mask.len()];
    for (bits, entry) in mask.iter_mut().zip(entries) {
        if !entry.in_use() || !entry.is_dir() {
            continue;
        }
        let name = volume.entry_name(entry);
        for folder in 0..query.folder_count() {
            if query.folder_kind(folder, name, scratch).is_some() {
                *bits |= 1 << folder;
            }
        }
    }
}

fn covers(mask: &[u8], count: usize) -> bool {
    count == 0 || mask.iter().fold(0, |all, bits| all | bits) == u8::MAX >> (8 - count)
}

struct Worker<'a> {
    request: &'a SearchRequest<'a>,
    heap: BinaryHeap<Candidate>,
    counts: Counts,
    scratch: String,
}

impl<'a> Worker<'a> {
    fn new(request: &'a SearchRequest<'a>) -> Self {
        Self {
            request,
            heap: BinaryHeap::new(),
            counts: Counts::default(),
            scratch: String::new(),
        }
    }

    fn scan(&mut self, target: &Prepared, volume_index: usize, start: usize) {
        let volume = target.volume;
        let query = self.request.query;
        let count = query.folder_count();
        let folders = (count > 0).then(|| FolderMask {
            bits: &target.folders,
            count: count as u8,
        });
        let entries = volume.entries();
        let end = (start + CHUNK).min(entries.len());
        for (offset, entry) in entries[start..end].iter().enumerate() {
            let record = (start + offset) as Record;
            if !entry.in_use() || record == ROOT {
                continue;
            }
            let name = volume.entry_name(entry);
            let Some(kind) = query.matches(name, &mut self.scratch) else {
                continue;
            };
            let Some(lineage) = volume.lineage(
                record,
                target.home,
                &target.app_roots,
                &target.excluded,
                folders,
            ) else {
                continue;
            };
            if (lineage.hidden && !self.request.include_hidden)
                || (lineage.system && !self.request.include_system)
                || lineage.excluded
                || lineage.in_store_package
                || !lineage.in_folders
            {
                continue;
            }
            let is_app = is_app(entry.is_dir(), name, lineage.in_app_root);
            let categories = self.request.categories;
            let (shown, counter, wanted) = if is_app {
                (categories.apps, &mut self.counts.apps, Filter::Apps)
            } else if entry.is_dir() {
                (
                    categories.folders,
                    &mut self.counts.folders,
                    Filter::Folders,
                )
            } else {
                (categories.files, &mut self.counts.files, Filter::Files)
            };
            if !shown {
                continue;
            }
            *counter += 1;
            if self.request.filter != Filter::All && self.request.filter != wanted {
                continue;
            }
            let folder = lineage
                .nearest
                .and_then(|nearest| volume.entry(nearest))
                .and_then(|nearest| {
                    query.folder_kind(count - 1, volume.entry_name(nearest), &mut self.scratch)
                })
                .unwrap_or(MatchKind::Exact);
            let key = (
                !is_app,
                Reverse(kind),
                Reverse(folder),
                !lineage.in_home,
                name.len() as u16,
                lineage.depth,
            );
            self.offer(key, name, volume_index, record, entry.is_dir(), is_app);
        }
    }

    fn offer(
        &mut self,
        key: Key,
        name: &[u8],
        volume: usize,
        record: Record,
        is_dir: bool,
        is_app: bool,
    ) {
        let limit = self.request.limit;
        if limit == 0 {
            return;
        }
        if self.heap.len() >= limit && self.heap.peek().is_some_and(|worst| key > worst.key) {
            return;
        }
        let mut folded = String::new();
        fold_into(std::str::from_utf8(name).unwrap_or_default(), &mut folded);
        self.heap.push(Candidate {
            key,
            name: folded,
            volume,
            record,
            is_dir,
            is_app,
        });
        if self.heap.len() > limit {
            self.heap.pop();
        }
    }
}

/// A shortcut (.lnk or .url) inside a Start Menu folder, unless it uninstalls something.
fn is_app(is_dir: bool, name: &[u8], in_app_root: bool) -> bool {
    !is_dir
        && in_app_root
        && (has_extension(name, b".lnk") || has_extension(name, b".url"))
        && !is_uninstaller(name)
}

fn is_uninstaller(name: &[u8]) -> bool {
    fold(std::str::from_utf8(name).unwrap_or_default())
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "uninstall" || word == "desinstalar")
}

fn has_extension(name: &[u8], extension: &[u8]) -> bool {
    name.len() > extension.len()
        && name[name.len() - extension.len()..].eq_ignore_ascii_case(extension)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{Attributes, ROOT};

    const FILE: Attributes = Attributes {
        dir: false,
        hidden: false,
        system: false,
    };
    const DIR: Attributes = Attributes {
        dir: true,
        hidden: false,
        system: false,
    };

    fn drive_c() -> VolumeIndex {
        let mut c = VolumeIndex::new('C');
        c.upsert(20, ROOT, "Users", DIR);
        c.upsert(21, 20, "luis", DIR);
        c.upsert(22, 21, "Documents", DIR);
        c.upsert(23, 22, "Relatório final.pdf", FILE);
        c.upsert(
            24,
            21,
            "AppData",
            Attributes {
                hidden: true,
                ..DIR
            },
        );
        c.upsert(25, 24, "relatorio.tmp", FILE);
        c.upsert(26, 22, "notes.txt", FILE);
        c.upsert(30, ROOT, "Windows", DIR);
        c.upsert(31, 30, "relatorio.log", FILE);
        c.set_windows_dir(Some(30));
        c.upsert(
            32,
            ROOT,
            "$Recycle.Bin",
            Attributes {
                dir: true,
                hidden: true,
                system: true,
            },
        );
        c.upsert(33, 32, "relatorio.bak", FILE);
        c.upsert(40, ROOT, "Projetos", DIR);
        c.upsert(41, 40, "relatorio", DIR);
        c.upsert(42, 40, "old_relatorio.pdf", FILE);
        c.upsert(43, 40, "notes.txt", FILE);
        c
    }

    fn run(
        volumes: &[&VolumeIndex],
        text: &str,
        filter: Filter,
        limit: usize,
        home: Option<&str>,
        include_hidden: bool,
    ) -> SearchOutcome {
        let query = Query::parse(text).unwrap();
        let request = SearchRequest {
            filter,
            limit,
            home,
            include_hidden,
            ..base(&query)
        };
        search(volumes, &request, &|| false).unwrap()
    }

    fn base(query: &Query) -> SearchRequest<'_> {
        SearchRequest {
            query,
            filter: Filter::All,
            limit: 10,
            home: None,
            include_hidden: false,
            include_system: false,
            excluded_folders: &[],
            categories: Categories::ALL,
            app_roots: &[],
        }
    }

    fn found(volume: &VolumeIndex, request: &SearchRequest) -> Vec<String> {
        search(&[volume], request, &|| false)
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.path)
            .collect()
    }

    fn paths(outcome: &SearchOutcome) -> Vec<&str> {
        outcome.hits.iter().map(|hit| hit.path.as_str()).collect()
    }

    #[test]
    fn ranks_exact_then_prefix_then_word_start() {
        let c = drive_c();
        let outcome = run(
            &[&c],
            "relatorio",
            Filter::All,
            10,
            Some(r"C:\Users\luis"),
            false,
        );
        assert_eq!(
            paths(&outcome),
            [
                r"C:\Projetos\relatorio",
                r"C:\Users\luis\Documents\Relatório final.pdf",
                r"C:\Projetos\old_relatorio.pdf",
            ]
        );
        assert_eq!(outcome.total, 3);
        assert!(outcome.hits[0].is_dir);
        assert!(!outcome.hits[1].is_dir);
    }

    #[test]
    fn hidden_and_system_are_separate() {
        let c = drive_c();
        let query = Query::parse("relatorio").unwrap();
        let with = |include_hidden, include_system| {
            found(
                &c,
                &SearchRequest {
                    include_hidden,
                    include_system,
                    ..base(&query)
                },
            )
        };
        let tmp = r"C:\Users\luis\AppData\relatorio.tmp".to_string();
        let log = r"C:\Windows\relatorio.log".to_string();
        let bak = r"C:\$Recycle.Bin\relatorio.bak".to_string();
        assert_eq!(with(false, false).len(), 3);
        let hidden = with(true, false);
        assert!(hidden.contains(&tmp) && !hidden.contains(&log) && !hidden.contains(&bak));
        let system = with(false, true);
        assert!(!system.contains(&tmp) && system.contains(&log) && !system.contains(&bak));
        let both = with(true, true);
        assert!(both.contains(&tmp) && both.contains(&log) && both.contains(&bak));
    }

    #[test]
    fn excluded_folder_hides_descendants() {
        let c = drive_c();
        let query = Query::parse("relatorio").unwrap();
        let request = SearchRequest {
            excluded_folders: &[r"C:\Projetos"],
            ..base(&query)
        };
        assert_eq!(
            found(&c, &request),
            [r"C:\Users\luis\Documents\Relatório final.pdf"]
        );
    }

    #[test]
    fn excluded_folder_itself_is_hidden() {
        let c = drive_c();
        let query = Query::parse("projetos").unwrap();
        let request = SearchRequest {
            excluded_folders: &[r"c:\projetos\"],
            ..base(&query)
        };
        assert!(found(&c, &request).is_empty());
    }

    #[test]
    fn disabled_categories_do_not_use_the_limit() {
        let c = drive_c();
        let query = Query::parse("relatorio").unwrap();
        let request = SearchRequest {
            limit: 1,
            categories: Categories {
                folders: false,
                ..Categories::ALL
            },
            ..base(&query)
        };
        let outcome = search(&[&c], &request, &|| false).unwrap();
        assert_eq!(
            paths(&outcome),
            [r"C:\Users\luis\Documents\Relatório final.pdf"]
        );
        assert_eq!(outcome.total, 2);
    }

    #[test]
    fn home_breaks_ties_before_depth() {
        let c = drive_c();
        let with_home = run(
            &[&c],
            "notes",
            Filter::All,
            10,
            Some(r"C:\Users\luis"),
            false,
        );
        assert_eq!(
            paths(&with_home),
            [
                r"C:\Users\luis\Documents\notes.txt",
                r"C:\Projetos\notes.txt"
            ]
        );
        let without_home = run(&[&c], "notes", Filter::All, 10, None, false);
        assert_eq!(
            paths(&without_home),
            [
                r"C:\Projetos\notes.txt",
                r"C:\Users\luis\Documents\notes.txt"
            ]
        );
    }

    #[test]
    fn filters_files_and_folders() {
        let c = drive_c();
        assert_eq!(
            paths(&run(&[&c], "relatorio", Filter::Folders, 10, None, false)),
            [r"C:\Projetos\relatorio"]
        );
        assert_eq!(
            paths(&run(&[&c], "relatorio", Filter::Files, 10, None, false)),
            [
                r"C:\Users\luis\Documents\Relatório final.pdf",
                r"C:\Projetos\old_relatorio.pdf"
            ]
        );
    }

    #[test]
    fn limit_cuts_hits_but_not_total() {
        let c = drive_c();
        let outcome = run(&[&c], "relatorio", Filter::All, 1, None, false);
        assert_eq!(paths(&outcome), [r"C:\Projetos\relatorio"]);
        assert_eq!(outcome.total, 3);
        assert!(
            run(&[&c], "relatorio", Filter::All, 0, None, false)
                .hits
                .is_empty()
        );
    }

    #[test]
    fn searches_every_volume() {
        let c = drive_c();
        let mut d = VolumeIndex::new('D');
        d.upsert(20, ROOT, "relatorio.txt", FILE);
        let outcome = run(&[&c, &d], "relatorio", Filter::All, 10, None, false);
        assert_eq!(
            paths(&outcome),
            [
                r"C:\Projetos\relatorio",
                r"D:\relatorio.txt",
                r"C:\Users\luis\Documents\Relatório final.pdf",
                r"C:\Projetos\old_relatorio.pdf",
            ]
        );
    }

    #[test]
    fn cancelled_search_returns_none() {
        let c = drive_c();
        let query = Query::parse("relatorio").unwrap();
        assert!(search(&[&c], &base(&query), &|| true).is_none());
    }

    fn with_apps() -> VolumeIndex {
        let mut c = drive_c();
        c.upsert(
            50,
            ROOT,
            "ProgramData",
            Attributes {
                hidden: true,
                ..DIR
            },
        );
        c.upsert(51, 50, "Programs", DIR);
        c.upsert(52, 51, "Relatorio Studio.lnk", FILE);
        c.upsert(53, 40, "relatorio.exe", FILE);
        c.upsert(54, 24, "relatorio-helper.exe", FILE);
        c
    }

    fn run_apps(volume: &VolumeIndex, filter: Filter, app_roots: &[&str]) -> SearchOutcome {
        let query = Query::parse("relatorio").unwrap();
        let request = SearchRequest {
            filter,
            app_roots,
            ..base(&query)
        };
        search(&[volume], &request, &|| false).unwrap()
    }

    #[test]
    fn executables_inside_windows_apps_are_ignored() {
        let mut c = with_apps();
        c.upsert(60, ROOT, "WindowsApps", DIR);
        c.upsert(61, 60, "relatorio_store.exe", FILE);
        let outcome = run_apps(&c, Filter::All, &[r"C:\ProgramData\Programs"]);
        assert!(
            !paths(&outcome)
                .iter()
                .any(|path| path.contains("WindowsApps"))
        );
        assert_eq!(outcome.total, 5);
    }

    #[test]
    fn apps_come_first_even_with_weaker_matches() {
        let c = with_apps();
        let outcome = run_apps(&c, Filter::All, &[r"C:\ProgramData\Programs"]);
        assert_eq!(
            paths(&outcome),
            [
                r"C:\ProgramData\Programs\Relatorio Studio.lnk",
                r"C:\Projetos\relatorio",
                r"C:\Projetos\relatorio.exe",
                r"C:\Users\luis\Documents\Relatório final.pdf",
                r"C:\Projetos\old_relatorio.pdf",
            ]
        );
        let apps: Vec<bool> = outcome.hits.iter().map(|hit| hit.is_app).collect();
        assert_eq!(apps, [true, false, false, false, false]);
        assert_eq!(outcome.total, 5);
    }

    #[test]
    fn filters_apps_files_and_folders() {
        let c = with_apps();
        let roots = [r"C:\ProgramData\Programs"];
        assert_eq!(
            paths(&run_apps(&c, Filter::Apps, &roots)),
            [r"C:\ProgramData\Programs\Relatorio Studio.lnk"]
        );
        assert_eq!(
            paths(&run_apps(&c, Filter::Files, &roots)),
            [
                r"C:\Projetos\relatorio.exe",
                r"C:\Users\luis\Documents\Relatório final.pdf",
                r"C:\Projetos\old_relatorio.pdf"
            ]
        );
        assert_eq!(
            paths(&run_apps(&c, Filter::Folders, &roots)),
            [r"C:\Projetos\relatorio"]
        );
    }

    #[test]
    fn counts_every_category_whatever_the_filter_is() {
        let c = with_apps();
        let roots = [r"C:\ProgramData\Programs"];
        let expected = Counts {
            apps: 1,
            folders: 1,
            files: 3,
        };
        for filter in [Filter::All, Filter::Apps, Filter::Files, Filter::Folders] {
            assert_eq!(run_apps(&c, filter, &roots).counts, expected);
        }
        let totals: Vec<u32> = [Filter::All, Filter::Apps, Filter::Files, Filter::Folders]
            .into_iter()
            .map(|filter| run_apps(&c, filter, &roots).total)
            .collect();
        assert_eq!(totals, [5, 1, 3, 1]);
    }

    #[test]
    fn counts_go_past_the_limit() {
        let c = with_apps();
        let query = Query::parse("relatorio").unwrap();
        let request = SearchRequest {
            limit: 2,
            app_roots: &[r"C:\ProgramData\Programs"],
            ..base(&query)
        };
        let outcome = search(&[&c], &request, &|| false).unwrap();
        assert_eq!(outcome.hits.len(), 2);
        assert_eq!(
            outcome.counts,
            Counts {
                apps: 1,
                folders: 1,
                files: 3,
            }
        );
    }

    #[test]
    fn counts_follow_the_hidden_system_excluded_and_category_rules() {
        let c = with_apps();
        let query = Query::parse("relatorio").unwrap();
        let roots = [r"C:\ProgramData\Programs"];
        let counts = |request: SearchRequest| search(&[&c], &request, &|| false).unwrap().counts;

        let hidden = counts(SearchRequest {
            include_hidden: true,
            app_roots: &roots,
            ..base(&query)
        });
        assert_eq!(
            hidden,
            Counts {
                apps: 1,
                folders: 1,
                files: 5,
            }
        );

        let system = counts(SearchRequest {
            include_hidden: true,
            include_system: true,
            app_roots: &roots,
            ..base(&query)
        });
        assert_eq!(system.files, 7);

        let excluded = counts(SearchRequest {
            excluded_folders: &[r"C:\Projetos"],
            app_roots: &roots,
            ..base(&query)
        });
        assert_eq!(
            excluded,
            Counts {
                apps: 1,
                folders: 0,
                files: 1,
            }
        );

        let no_apps = counts(SearchRequest {
            categories: Categories {
                apps: false,
                ..Categories::ALL
            },
            app_roots: &roots,
            ..base(&query)
        });
        assert_eq!(
            no_apps,
            Counts {
                apps: 0,
                folders: 1,
                files: 3,
            }
        );

        let only_files = counts(SearchRequest {
            filter: Filter::Folders,
            categories: Categories {
                apps: false,
                folders: false,
                files: true,
            },
            app_roots: &roots,
            ..base(&query)
        });
        assert_eq!(
            only_files,
            Counts {
                apps: 0,
                folders: 0,
                files: 3,
            }
        );
    }

    #[test]
    fn uninstallers_are_told_by_a_whole_word() {
        for name in [
            "Uninstall Go.lnk",
            "Uninstall.lnk",
            "Desinstalar o Free Download Manager.lnk",
            "Foo - Uninstall.lnk",
            "UNINSTALL NEOVIM.LNK",
        ] {
            assert!(is_uninstaller(name.as_bytes()), "{name}");
        }
        for name in [
            "Revo Uninstaller.lnk",
            "Visual Studio Installer.lnk",
            "Microsoft Edge.lnk",
        ] {
            assert!(!is_uninstaller(name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn start_menu_uninstallers_are_listed_as_files() {
        let mut c = with_apps();
        c.upsert(55, 51, "Uninstall Relatorio.lnk", FILE);
        c.upsert(56, 51, "Relatorio Uninstaller.lnk", FILE);
        let roots = [r"C:\ProgramData\Programs"];
        assert_eq!(
            paths(&run_apps(&c, Filter::Apps, &roots)),
            [
                r"C:\ProgramData\Programs\Relatorio Studio.lnk",
                r"C:\ProgramData\Programs\Relatorio Uninstaller.lnk"
            ]
        );
        assert!(
            paths(&run_apps(&c, Filter::Files, &roots))
                .contains(&r"C:\ProgramData\Programs\Uninstall Relatorio.lnk")
        );
    }

    #[test]
    fn only_start_menu_shortcuts_are_apps() {
        assert!(is_app(false, b"Code.lnk", true));
        assert!(is_app(false, b"Jogo.URL", true));
        assert!(!is_app(false, b"Code.lnk", false));
        assert!(!is_app(false, b"Code.exe", true));
        assert!(!is_app(false, b"Code.exe", false));
        assert!(!is_app(true, b"Code.lnk", true));
        assert!(!is_app(false, b"Uninstall Code.lnk", true));
    }

    #[test]
    fn shortcuts_outside_app_roots_stay_hidden() {
        let c = with_apps();
        let outcome = run_apps(&c, Filter::All, &[]);
        assert_eq!(outcome.total, 4);
        assert!(!paths(&outcome).contains(&r"C:\ProgramData\Programs\Relatorio Studio.lnk"));
    }

    #[test]
    fn folder_finds_items_at_any_depth() {
        let c = drive_c();
        let query = Query::parse("users/.pdf").unwrap();
        assert_eq!(
            found(&c, &base(&query)),
            [r"C:\Users\luis\Documents\Relatório final.pdf"]
        );
    }

    #[test]
    fn folders_must_appear_in_order() {
        let c = drive_c();
        let query = Query::parse(r"users\documents\notes").unwrap();
        assert_eq!(
            found(&c, &base(&query)),
            [r"C:\Users\luis\Documents\notes.txt"]
        );
        let reversed = Query::parse("documents/users/notes").unwrap();
        assert!(found(&c, &base(&reversed)).is_empty());
    }

    #[test]
    fn empty_name_lists_the_folder_contents() {
        let c = drive_c();
        let query = Query::parse("projetos/").unwrap();
        let mut paths = found(&c, &base(&query));
        paths.sort();
        assert_eq!(
            paths,
            [
                r"C:\Projetos\notes.txt",
                r"C:\Projetos\old_relatorio.pdf",
                r"C:\Projetos\relatorio",
            ]
        );
    }

    #[test]
    fn exact_folder_name_ranks_first() {
        let mut c = VolumeIndex::new('C');
        c.upsert(20, ROOT, "TexLive", DIR);
        c.upsert(21, 20, "a.exe", FILE);
        c.upsert(22, ROOT, "Tex", DIR);
        c.upsert(23, 22, "b.exe", FILE);
        c.upsert(24, 22, "b.exe.config", FILE);
        let query = Query::parse("tex/.exe").unwrap();
        assert_eq!(
            found(&c, &base(&query)),
            [r"C:\Tex\b.exe", r"C:\TexLive\a.exe"]
        );
    }

    #[test]
    fn folders_keep_hidden_and_excluded_rules() {
        let c = drive_c();
        let query = Query::parse("luis/.tmp").unwrap();
        assert!(found(&c, &base(&query)).is_empty());
        let hidden = SearchRequest {
            include_hidden: true,
            ..base(&query)
        };
        assert_eq!(found(&c, &hidden), [r"C:\Users\luis\AppData\relatorio.tmp"]);
        let projetos = Query::parse("projetos/").unwrap();
        let excluded = SearchRequest {
            excluded_folders: &[r"C:\Projetos"],
            ..base(&projetos)
        };
        assert!(found(&c, &excluded).is_empty());
    }

    #[test]
    fn drive_and_folders_pick_the_volumes() {
        let c = drive_c();
        let mut d = VolumeIndex::new('D');
        d.upsert(20, ROOT, "relatorio.txt", FILE);
        d.upsert(21, ROOT, "notes.txt", FILE);
        let on = |text: &str| -> Vec<String> {
            let query = Query::parse(text).unwrap();
            search(&[&c, &d], &base(&query), &|| false)
                .unwrap()
                .hits
                .into_iter()
                .map(|hit| hit.path)
                .collect()
        };
        assert_eq!(on("d:/relatorio"), [r"D:\relatorio.txt"]);
        assert_eq!(on(r"C:\relatorio").len(), 3);
        assert_eq!(
            on("documents/notes"),
            [r"C:\Users\luis\Documents\notes.txt"]
        );
    }

    #[test]
    fn cancelled_folder_search_returns_none() {
        let c = drive_c();
        let query = Query::parse("projetos/").unwrap();
        assert!(search(&[&c], &base(&query), &|| true).is_none());
    }
}
