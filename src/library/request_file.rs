use super::*;

pub(super) async fn lookup(a: &App, id: &str) -> Result {
    let catalog = a.items.read().unwrap().clone();
    let index = catalog.at(id).ok_or(MISS)?;
    let proof = tokio::task::spawn_blocking(move || verify(&catalog, &catalog[index]))
        .await
        .map_err(|_| MISS)??;
    ok(proof)
}

fn verify(catalog: &Catalog, item: &Item) -> Result<V> {
    let media = item.media.as_ref().ok_or(MISS)?;
    if media.size == 0
        || !media
            .streams
            .iter()
            .any(|s| matches!(s.kind, StreamKind::Video))
        || item.key != key(&item.path)
    {
        return Err(MISS);
    }
    let path = item.path.to_str().ok_or(MISS)?;
    let mut result = json!({"Id":item.key,"Type":item.kind.as_str(),"Path":path,"Size":media.size,
        "MediaSources":[{"Id":item.key,"Protocol":"File","Size":media.size,"SupportsDirectPlay":true}]});
    let own = item.path.with_extension("nfo");
    match item.kind {
        Kind::Movie => {
            let folder = item.path.parent().ok_or(MISS)?;
            let metadata = match fs::symlink_metadata(&own) {
                Ok(_) => own,
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        && folder != item.root
                        && folder.file_name() == item.path.file_stem() =>
                {
                    folder.join("movie.nfo")
                }
                _ => return Err(MISS),
            };
            let id = provider(&item.root, &metadata, "movie", "tmdb", None)?;
            result["ProviderIds"] = json!({"Tmdb":id.to_string()});
        }
        Kind::Episode => {
            let series = &catalog[catalog
                .at(item.series_id.as_deref().ok_or(MISS)?)
                .ok_or(MISS)?];
            if series.kind != Kind::Series
                || series.root != item.root
                || !item.path.starts_with(&series.path)
                || series.key != key(&series.path)
            {
                return Err(MISS);
            }
            let season = item.parent_index_number.ok_or(MISS)?;
            let number = item.index_number.filter(|n| *n > 0).ok_or(MISS)?;
            let episode = provider(
                &item.root,
                &own,
                "episodedetails",
                "tvdb",
                Some((season, number)),
            )?;
            let parent = provider(
                &item.root,
                &series.path.join("tvshow.nfo"),
                "tvshow",
                "tvdb",
                None,
            )?;
            result["ProviderIds"] = json!({"Tvdb":episode.to_string()});
            result["SeriesProviderIds"] = json!({"Tvdb":parent.to_string()});
            result["ParentIndexNumber"] = json!(season);
            result["IndexNumber"] = json!(number);
        }
        _ => return Err(MISS),
    }
    let meta = open(&item.root, &item.path)?.metadata().map_err(|_| MISS)?;
    if meta.len() != media.size
        || meta.modified().map_err(|_| MISS)? != item.modified.ok_or(MISS)?
    {
        return Err(MISS);
    }
    Ok(result)
}

fn provider(
    root: &Path,
    path: &Path,
    kind: &str,
    provider: &str,
    position: Option<(u32, u32)>,
) -> Result<u64> {
    use std::io::Read;
    const LIMIT: u64 = 512 * 1024;
    let mut xml = String::new();
    let count = open(root, path)?
        .take(LIMIT + 1)
        .read_to_string(&mut xml)
        .map_err(|_| MISS)?;
    if count > LIMIT as usize {
        return Err(MISS);
    }
    let doc = roxmltree::Document::parse_with_options(
        &xml,
        roxmltree::ParsingOptions {
            nodes_limit: 16384,
            ..Default::default()
        },
    )
    .map_err(|_| MISS)?;
    let source = identify(doc.root_element(), kind, provider)?;
    match (source, position) {
        (Source::Movie(id) | Source::Series(id), None) => Ok(id),
        (Source::Episode(s, n, id), Some(pos)) if pos == (s, n) => Ok(id),
        _ => Err(MISS),
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) enum Source {
    Movie(u64),
    Series(u64),
    Episode(u32, u32, u64),
    Episodes(Vec<(u32, u32, u64)>),
    Unknown,
}

pub(super) fn episodes(xml: &str, count: usize) -> Option<Source> {
    if !(2..=4096).contains(&count) {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    for part in xml.trim().split_inclusive("</episodedetails>") {
        let doc = roxmltree::Document::parse_with_options(
            part.trim(),
            roxmltree::ParsingOptions {
                nodes_limit: 16384,
                ..Default::default()
            },
        )
        .ok()?;
        let Source::Episode(s, n, id) =
            identify(doc.root_element(), "episodedetails", "tvdb").ok()?
        else {
            return None;
        };
        entries.push((s, n, id));
    }
    (entries.len() == count).then_some(Source::Episodes(entries))
}

pub(super) fn scanned(element: roxmltree::Node<'_, '_>) -> Source {
    let kind = element.tag_name().name();
    identify(element, kind, if kind == "movie" { "tmdb" } else { "tvdb" })
        .unwrap_or(Source::Unknown)
}

fn identify(element: roxmltree::Node<'_, '_>, kind: &str, provider: &str) -> Result<Source> {
    if !element.has_tag_name(kind) {
        return Err(MISS);
    }
    let mut id = None;
    let mut season = None;
    let mut episode = None;
    let tag = format!("{provider}id");
    for node in element.children().filter(|n| n.is_element()) {
        let dest = match node.tag_name().name() {
            "uniqueid"
                if node
                    .attribute("type")
                    .is_some_and(|t| t.eq_ignore_ascii_case(provider)) =>
            {
                &mut id
            }
            name if name.eq_ignore_ascii_case(&tag) => &mut id,
            "season" if kind == "episodedetails" => &mut season,
            "episode" if kind == "episodedetails" => &mut episode,
            _ => continue,
        };
        if node.children().count() != 1 {
            return Err(MISS);
        }
        let text = node.text().ok_or(MISS)?.trim();
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return Err(MISS);
        }
        let value = text.parse::<u64>().map_err(|_| MISS)?;
        if dest.replace(value).is_some_and(|old| old != value) {
            return Err(MISS);
        }
    }
    let id = id.filter(|v| *v > 0).ok_or(MISS)?;
    let as_number = |v: Option<u64>| v.and_then(|n| u32::try_from(n).ok()).ok_or(MISS);
    Ok(match kind {
        "movie" => Source::Movie(id),
        "tvshow" => Source::Series(id),
        "episodedetails" => Source::Episode(
            as_number(season)?,
            as_number(episode.filter(|v| *v > 0))?,
            id,
        ),
        _ => return Err(MISS),
    })
}
