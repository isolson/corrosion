use super::*;
use request_file::Source;
use std::collections::HashSet;

type Episodes = Vec<(u32, u32, u64)>;

pub(crate) struct Index {
    started: Instant,
    movie_roots: Vec<String>,
    show_roots: Vec<String>,
    movies: Option<HashSet<u64>>,
    shows: Option<Map<u64, Option<Episodes>>>,
}

impl Catalog {
    pub(crate) fn with_inventory(mut self, index: Option<Index>) -> Self {
        self.inventory = index;
        self
    }
}

impl Scan {
    pub(crate) fn inventory(&self, started: Instant) -> Option<Index> {
        if !self.complete || self.unreadable != 0 {
            return None;
        }
        let mut index = Index {
            started,
            movie_roots: Vec::new(),
            show_roots: Vec::new(),
            movies: Some(HashSet::new()),
            shows: Some(Map::new()),
        };
        let source = |path: &Path| self.nfos.get(path)?.source.as_deref();
        let mut parents = Map::new();
        for item in &self.items {
            match item.kind {
                Kind::CollectionFolder => {
                    let roots = match item.collection? {
                        CollectionType::Movies => &mut index.movie_roots,
                        CollectionType::TvShows => &mut index.show_roots,
                    };
                    if roots.len() >= 64 || roots.contains(&item.key) {
                        return None;
                    }
                    roots.push(item.key.clone());
                }
                Kind::Movie => {
                    let Some(movies) = &mut index.movies else {
                        continue;
                    };
                    let path = &item.path;
                    let folder = path.parent()?;
                    let own = source(&path.with_extension("nfo"));
                    let shared = || {
                        if folder != item.root && folder.file_name() == path.file_stem() {
                            source(&folder.join("movie.nfo"))
                        } else {
                            None
                        }
                    };
                    if let Some(Source::Movie(id)) = own.or_else(shared)
                        && *id > 0
                    {
                        movies.insert(*id);
                    } else {
                        index.movies = None;
                    }
                }
                Kind::Series => {
                    let Some(shows) = &mut index.shows else {
                        continue;
                    };
                    if let Some(Source::Series(id)) = source(&item.path.join("tvshow.nfo"))
                        && *id > 0
                    {
                        parents.insert(item.key.as_str(), *id);
                        shows.entry(*id).or_insert_with(|| Some(vec![]));
                    } else {
                        index.shows = None;
                    }
                }
                Kind::Episode => {
                    let Some(shows) = &mut index.shows else {
                        continue;
                    };
                    let parent = parents.get(item.series_id.as_deref()?)?;
                    let slot = shows.get_mut(parent)?;
                    let Some(episodes) = slot else { continue };
                    let single;
                    let entries: &[_] = match source(&item.path.with_extension("nfo")) {
                        Some(Source::Episode(s, n, id)) => {
                            single = [(*s, *n, *id)];
                            &single
                        }
                        Some(Source::Episodes(rows)) if rows.len() >= 2 => rows,
                        _ => {
                            *slot = None;
                            continue;
                        }
                    };
                    if entries.len() > 4096 - episodes.len()
                        || !entries.iter().enumerate().all(|(offset, &(s, n, id))| {
                            id > 0
                                && n > 0
                                && item.parent_index_number == Some(s)
                                && item
                                    .index_number
                                    .and_then(|first| first.checked_add(offset as u32))
                                    == Some(n)
                        })
                    {
                        *slot = None;
                    } else {
                        episodes.extend_from_slice(entries);
                    }
                }
                Kind::Season => {}
            }
        }
        if let Some(shows) = &mut index.shows {
            for slot in shows.values_mut() {
                let Some(episodes) = slot else { continue };
                episodes.sort_unstable();
                episodes.dedup();
                let mut ids = HashSet::new();
                if episodes.is_empty()
                    || episodes
                        .windows(2)
                        .any(|w| w[0].0 == w[1].0 && w[0].1 == w[1].1)
                    || episodes.iter().any(|e| !ids.insert(e.2))
                {
                    *slot = None;
                }
            }
        }
        Some(index)
    }
}

pub(super) fn lookup(a: &App, kind: &str, raw: &str) -> Result {
    let unavailable = Code::SERVICE_UNAVAILABLE;
    let id = raw.parse::<u64>().ok().filter(|id| *id > 0).ok_or(BAD)?;
    let catalog = {
        let _guard = a.refresh.try_lock().map_err(|_| unavailable)?;
        a.items.read().unwrap().clone()
    };
    let index = catalog
        .inventory
        .as_ref()
        .filter(|i| i.started.elapsed() < Duration::from_secs(1800))
        .ok_or(unavailable)?;
    let (roots, present, episodes): (_, _, &[_]) = match kind {
        "Movie" => (
            &index.movie_roots,
            index.movies.as_ref().ok_or(unavailable)?.contains(&id),
            &[],
        ),
        "Series" => {
            let shows = index.shows.as_ref().ok_or(unavailable)?;
            let episodes = match shows.get(&id) {
                None => &[][..],
                Some(Some(entries)) => entries.as_slice(),
                Some(None) => return Err(unavailable),
            };
            (&index.show_roots, !episodes.is_empty(), episodes)
        }
        _ => return Err(BAD),
    };
    if roots.is_empty() {
        return Err(unavailable);
    }
    ok(
        json!({"Kind":kind,"ProviderId":id,"Roots":roots,"Present":present,"Episodes":episodes,"Complete":true}),
    )
}
