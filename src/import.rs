use super::*;
use library::Meta;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Report {
    pub users: usize,
    pub matched: usize,
    pub skipped: usize,
    pub skipped_disabled: usize,
    pub live_tv_restricted: usize,
    pub folder_restricted: usize,
    pub preference_restricted: usize,
    // Items with imported metadata, and artwork files in the artwork directory.
    pub meta_items: usize,
    pub artwork_copied: usize,
    // Referenced artwork that could not be opened: missing, unreadable, a
    // symlink, or outside the metadata folder and library roots.
    pub artwork_missing: usize,
}
// Jellyfin PermissionKind and PreferenceKind values (Jellyfin.Data enums, 10.9 and later).
const IS_DISABLED: i64 = 2;
const ENABLE_LIVE_TV_ACCESS: i64 = 6;
const ENABLE_ALL_CHANNELS: i64 = 15;
const ENABLE_ALL_FOLDERS: i64 = 16;
const RESTRICTING_PREFERENCES: &str = "0, 10, 12"; // BlockedTags, BlockUnratedItems, AllowedTags
#[derive(Default)]
struct Limits {
    disabled: bool,
    live: bool,
    folders: bool,
    preferences: bool,
}
// Older or minimal databases have no Permissions or Preferences tables.
fn limits(conn: &Connection) -> Result<Map<String, Limits>> {
    let mut out: Map<String, Limits> = Map::new();
    if let Ok(mut q) = conn.prepare("SELECT hex(UserId), Kind, Value FROM Permissions") {
        let rows = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })
            .map_err(|_| BAD)?;
        for row in rows {
            let (Some(user), kind, value) = row.map_err(|_| BAD)? else {
                continue;
            };
            let l = out.entry(user).or_default();
            match (kind, value) {
                (IS_DISABLED, true) => l.disabled = true,
                (ENABLE_LIVE_TV_ACCESS | ENABLE_ALL_CHANNELS, false) => l.live = true,
                (ENABLE_ALL_FOLDERS, false) => l.folders = true,
                _ => {}
            }
        }
    }
    let sql = format!(
        "SELECT hex(UserId) FROM Preferences
         WHERE Kind IN ({RESTRICTING_PREFERENCES}) AND trim(coalesce(Value,'')) NOT IN ('','false','False')"
    );
    if let Ok(mut q) = conn.prepare(&sql) {
        let rows = q
            .query_map([], |r| r.get::<_, Option<String>>(0))
            .map_err(|_| BAD)?;
        for user in rows {
            if let Some(user) = user.map_err(|_| BAD)? {
                out.entry(user).or_default().preferences = true;
            }
        }
    }
    Ok(out)
}
// A WAL-mode database needs a writable folder for its `-shm` file. A snapshot
// in a read-only folder opens as immutable instead. Immutable mode ignores a
// `-wal` file, so a snapshot with uncheckpointed rows is refused, never read
// without them.
fn snapshot(path: &str) -> Result<Connection> {
    let readable =
        |c: &Connection| c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()));
    let conn =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| BAD)?;
    if readable(&conn).is_ok() {
        return Ok(conn);
    }
    if fs::metadata(format!("{path}-wal")).is_ok_and(|m| m.len() > 0) {
        return Err(BAD);
    }
    let mut uri = String::from("file:");
    for b in path.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(b as char)
            }
            _ => uri.push_str(&format!("%{b:02X}")),
        }
    }
    uri.push_str("?immutable=1");
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(uri, flags).map_err(|_| BAD)?;
    readable(&conn).map_err(|_| BAD)?;
    Ok(conn)
}
// Match files by their exact local path. Never copy authentication data;
// `passwords` and `devices` do that on request.
pub fn run(a: &App, path: &str, metadata_dir: Option<&Path>) -> Result<Report> {
    let conn = snapshot(path)?;
    let limits = limits(&conn)?;
    let mut users = conn
        .prepare("SELECT hex(Id), Username, MaxParentalRatingScore FROM Users")
        .map_err(|_| BAD)?;
    // Fold all CustomDataKey variants, retaining positive flags and furthest resume.
    // Keep unmatched entities in the result so the summary includes them.
    let last_played = if conn.prepare("SELECT LastPlayedDate FROM UserData").is_ok() {
        "max(u.LastPlayedDate)"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT hex(u.UserId), b.Path, max(u.Played), max(u.PlaybackPositionTicks),
                max(u.IsFavorite), {last_played}, b.Type
         FROM UserData u LEFT JOIN BaseItems b ON u.ItemId=b.Id
         GROUP BY u.UserId,u.ItemId"
    );
    let mut states = conn.prepare(&sql).map_err(|_| BAD)?;
    let items = a.items.read().unwrap();
    let paths = items
        .iter()
        .map(|it| ((it.kind(), it.path.as_path()), &it.key))
        .collect::<Map<_, _>>();
    auth::change(a, |db| {
        if db.imported {
            return Err(Code::CONFLICT);
        }
        let mut mapping = Map::new();
        let mut report = Report::default();
        let rows = users
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<u32>>(2)?,
                ))
            })
            .map_err(|_| BAD)?;
        for row in rows {
            let (src, mut name, cap) = row.map_err(|_| BAD)?;
            let limit = limits.get(&src);
            if limit.is_some_and(|l| l.disabled) {
                report.skipped_disabled += 1;
                continue;
            }
            let dest = id();
            mapping.insert(src, dest.clone());
            while db
                .users
                .values()
                .any(|u| u.name.eq_ignore_ascii_case(&name))
            {
                name += " (imported)"
            }
            let mut user = auth::User::named(&name);
            user.cap = cap;
            // Corrosion has no per-channel, per-folder or tag rules. Block Live TV and
            // report each restriction it cannot carry over.
            if let Some(l) = limit {
                user.deny_live_tv = l.live || l.folders;
                report.live_tv_restricted += usize::from(l.live);
                report.folder_restricted += usize::from(l.folders);
                report.preference_restricted += usize::from(l.preferences);
            }
            db.users.insert(dest, user);
        }
        let rows = states
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, bool>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(|_| BAD)?;
        for row in rows {
            let (src, path, played, ticks, favorite, last, kind) = row.map_err(|_| BAD)?;
            let ticks = u64::try_from(ticks).map_err(|_| BAD)?;
            let kind = kind
                .as_deref()
                .and_then(|s| s.rsplit('.').next())
                .unwrap_or("");
            if matches!(kind, "Movie" | "Episode" | "Series" | "Season")
                && let Some(u) = mapping.get(&src).and_then(|k| db.users.get_mut(k))
                && let Some(path) = path.as_deref()
                && let Some(key) = paths.get(&(kind, std::path::Path::new(path)))
            {
                let state = u.watch.entry((*key).clone()).or_insert_with(|| json!({}));
                state["Played"] = json!(played || state["Played"] == true);
                state["IsFavorite"] = json!(favorite || state["IsFavorite"] == true);
                state["PlaybackPositionTicks"] =
                    json!(ticks.max(state["PlaybackPositionTicks"].as_u64().unwrap_or_default()));
                if let Some(last) = last
                    && state["LastPlayedDate"]
                        .as_str()
                        .is_none_or(|date| date < last.as_str())
                {
                    state["LastPlayedDate"] = json!(last)
                }
                report.matched += 1;
            } else {
                report.skipped += 1;
            }
        }
        db.imported = true;
        report.users = mapping.len();
        Ok(report)
    })
    .map(|mut report| {
        let meta = import_metadata(a, &conn, path, metadata_dir);
        report.meta_items = meta.meta_items;
        report.artwork_copied = meta.artwork_copied;
        report.artwork_missing = meta.artwork_missing;
        report
    })
}
#[derive(Serialize, Debug, PartialEq, Default)]
pub struct PasswordReport {
    pub imported: usize,
    pub skipped_disabled: usize,
    // Jellyfin users with no Corrosion user of the same name.
    pub no_user: usize,
    // Jellyfin allows an empty password. Corrosion does not.
    pub no_password: usize,
    pub unsupported: usize,
}
// Repeatable. Give each Corrosion user the password of the Jellyfin user with the same
// name, as an app password. Run it with the server stopped, which never rereads state.
pub fn passwords(a: &App, path: &str) -> Result<PasswordReport> {
    let conn = snapshot(path)?;
    let limits = limits(&conn)?;
    let mut users = conn
        .prepare("SELECT hex(Id), Username, Password FROM Users")
        .map_err(|_| BAD)?;
    let rows = users
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|_| BAD)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| BAD)?;
    auth::change(a, |db| {
        let mut report = PasswordReport::default();
        for (src, name, password) in rows {
            if limits.get(&src).is_some_and(|l| l.disabled) {
                report.skipped_disabled += 1;
                continue;
            }
            let Some(uid) = db
                .users
                .iter()
                .find(|(_, u)| u.name.eq_ignore_ascii_case(&name))
                .map(|(k, _)| k.clone())
            else {
                report.no_user += 1;
                continue;
            };
            match password.filter(|p| !p.is_empty()) {
                None => report.no_password += 1,
                Some(p) if auth::JellyfinHash::parse(&p).is_none() => report.unsupported += 1,
                Some(p) => {
                    db.set_jellyfin_password(&uid, p);
                    report.imported += 1;
                }
            }
        }
        Ok(report)
    })
}
#[derive(Serialize, Debug, PartialEq, Default)]
pub struct DeviceReport {
    pub imported: usize,
    pub skipped_disabled: usize,
    // The browser app is replaced and needs a passkey.
    pub skipped_web: usize,
    // No Corrosion user of the same name, or that user has no imported password.
    pub no_user: usize,
}
// Keep apps that are signed in to Jellyfin signed in. Run it after `passwords`, with the
// server stopped. A repeat is refused: it would restore sessions revoked since. Only a digest of
// each token is stored.
pub fn devices(a: &App, path: &str) -> Result<DeviceReport> {
    let conn = snapshot(path)?;
    let limits = limits(&conn)?;
    let mut devices = conn
        .prepare(
            "SELECT hex(u.Id), u.Id, u.Username, d.AccessToken, d.AppName, d.DeviceName, d.AppVersion
             FROM Devices d JOIN Users u ON u.Id = d.UserId WHERE length(d.AccessToken) >= 32",
        )
        .map_err(|_| BAD)?;
    let rows = devices
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                [r.get::<_, String>(1)?, r.get(2)?, r.get(3)?],
                [r.get::<_, String>(4)?, r.get(5)?, r.get(6)?],
            ))
        })
        .map_err(|_| BAD)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| BAD)?;
    auth::change(a, |db| {
        if db.devices_imported {
            return Err(Code::CONFLICT);
        }
        db.devices_imported = true;
        let mut report = DeviceReport::default();
        for (src, [jellyfin_uid, name, token], client) in rows {
            if limits.get(&src).is_some_and(|l| l.disabled) {
                report.skipped_disabled += 1;
                continue;
            }
            if client[0] == "Jellyfin Web" {
                report.skipped_web += 1;
                continue;
            }
            let uid = db
                .users
                .iter()
                .find(|(_, u)| u.name.eq_ignore_ascii_case(&name))
                .map(|(k, _)| k.clone());
            match uid {
                Some(uid) if db.add_jellyfin_session(&uid, &jellyfin_uid, &token, client) => {
                    report.imported += 1
                }
                _ => report.no_user += 1,
            }
        }
        Ok(report)
    })
}
// Repeatable metadata and artwork import. Never touches users, devices or watch state.
pub fn metadata(a: &App, path: &str, metadata_dir: Option<&Path>) -> Result<Report> {
    let conn = snapshot(path)?;
    Ok(import_metadata(a, &conn, path, metadata_dir))
}
// Largest artwork file copied.
const ART_LIMIT: u64 = 25 << 20;
// Jellyfin MediaBrowser.Model.Entities.ImageType. Other types fall back to the file name.
fn image_label(kind: i64, file: &Path) -> Option<&'static str> {
    match kind {
        0 => Some("Primary"),
        2 => Some("Backdrop"),
        4 => Some("Logo"),
        5 => Some("Thumb"),
        _ => match file.file_stem()?.to_str()?.to_ascii_lowercase().as_str() {
            "poster" | "folder" | "cover" => Some("Primary"),
            "backdrop" | "fanart" => Some("Backdrop"),
            "logo" | "clearlogo" => Some("Logo"),
            "thumb" | "landscape" => Some("Thumb"),
            _ => None,
        },
    }
}
// Jellyfin stores some paths relative to its data and metadata directories.
// `data` holds jellyfin.db; `metadata` is the Jellyfin metadata folder.
fn expand(raw: &str, data: &Path, metadata: &Path) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("%AppDataPath%") {
        return data.join(rest.trim_start_matches('/'));
    }
    if let Some(rest) = raw.strip_prefix("%MetadataPath%") {
        return metadata.join(rest.trim_start_matches('/'));
    }
    PathBuf::from(raw)
}
// Open artwork only under an allowed root (as written, canonical), with no `..`
// and no symlink in any component.
fn open_art(src: &Path, roots: &[(PathBuf, PathBuf)]) -> Option<fs::File> {
    use std::path::Component::{CurDir, ParentDir};
    if !src.is_absolute() || src.components().any(|c| matches!(c, ParentDir | CurDir)) {
        return None;
    }
    roots.iter().find_map(|(raw, canonical)| {
        let rel = src
            .strip_prefix(raw)
            .or_else(|_| src.strip_prefix(canonical))
            .ok()?;
        library::open(canonical, &canonical.join(rel)).ok()
    })
}
// Copy one regular image file into `art` as <sha256 prefix>.<ext>.
// Content-named files make copies idempotent.
fn copy_art(file: fs::File, art: &Path) -> Option<String> {
    use std::io::Read;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > ART_LIMIT {
        return None;
    }
    let mut data = vec![];
    file.take(ART_LIMIT + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > ART_LIMIT {
        return None;
    }
    let ext = match image::guess_format(&data).ok()? {
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::Png => "png",
        image::ImageFormat::WebP => "webp",
        _ => return None,
    };
    let name = format!("{}.{ext}", &hash_bytes(&data)[..32]);
    let dest = art.join(&name);
    if !dest.symlink_metadata().is_ok_and(|m| m.is_file()) {
        library::write_private(&dest, &data).ok()?;
    }
    Some(name)
}
// BlurHash text: base 83 digits, short enough for any component count.
fn blurhash_valid(h: &str) -> bool {
    (6..=128).contains(&h.len())
        && h.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"#$%*+,-.:;=?@[]^_{|}~".contains(&b))
}
// Private artwork directory. A symlink or file in its place is never used.
fn art_dir(state: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = library::art_dir(state);
    let _ = fs::DirBuilder::new().mode(0o700).create(&dir);
    dir.symlink_metadata()
        .is_ok_and(|m| m.is_dir())
        .then_some(dir)
}
// Databases without BaseItems metadata columns import nothing and leave any
// earlier import in place.
fn import_metadata(a: &App, conn: &Connection, db: &str, metadata_dir: Option<&Path>) -> Report {
    let mut report = Report::default();
    let Ok(mut q) = conn.prepare(
        "SELECT Path, Type, Name, OfficialRating, Overview, ProductionYear, Genres,
                IndexNumber, ParentIndexNumber
         FROM BaseItems WHERE Path IS NOT NULL",
    ) else {
        return report;
    };
    // Only items under a configured library root, as written or canonical.
    let roots = a
        .cfg
        .movies
        .iter()
        .chain(&a.cfg.shows)
        .flat_map(|r| [Some(r.clone()), r.canonicalize().ok()])
        .flatten()
        .collect::<Vec<_>>();
    let under = |p: &str| p.starts_with('/') && roots.iter().any(|r| Path::new(p).starts_with(r));
    let text = |r: &rusqlite::Row, i| r.get::<_, Option<String>>(i).ok().flatten();
    let int = |r: &rusqlite::Row, i| {
        r.get::<_, Option<i64>>(i)
            .ok()
            .flatten()
            .and_then(|n| u32::try_from(n).ok())
    };
    let Ok(rows) = q.query_map([], |r| {
        Ok((
            text(r, 0).unwrap_or_default(),
            Meta {
                kind: text(r, 1)
                    .as_deref()
                    .and_then(|t| t.rsplit('.').next())
                    .unwrap_or("")
                    .to_owned(),
                name: text(r, 2),
                rating: text(r, 3),
                overview: text(r, 4),
                year: int(r, 5),
                genres: text(r, 6)
                    .unwrap_or_default()
                    .split('|')
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .map(str::to_owned)
                    .collect(),
                index: int(r, 7),
                parent_index: int(r, 8),
                images: Map::new(),
                blurhashes: Map::new(),
            },
        ))
    }) else {
        return report;
    };
    let mut items = rows
        .flatten()
        .filter(|(p, m)| {
            under(p) && matches!(m.kind.as_str(), "Movie" | "Series" | "Season" | "Episode")
        })
        .map(|(p, m)| (p.trim_end_matches('/').to_owned(), m))
        .collect::<Map<_, _>>();
    // jellyfin.db lives in the data folder, beside the metadata folder, unless
    // the caller names the metadata folder (as for a database snapshot).
    let data = Path::new(db).parent().unwrap_or(Path::new("/"));
    let metadata = metadata_dir.map_or_else(
        || data.parent().unwrap_or(data).join("metadata"),
        Path::to_path_buf,
    );
    let art_roots = std::iter::once(&metadata)
        .chain(&a.cfg.movies)
        .chain(&a.cfg.shows)
        .filter_map(|r| Some((r.clone(), r.canonicalize().ok()?)))
        .collect::<Vec<_>>();
    let mut missing = 0;
    // Older and minimal databases have no Blurhash column.
    let blurhash = if conn
        .prepare("SELECT Blurhash FROM BaseItemImageInfos")
        .is_ok()
    {
        "i.Blurhash"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT b.Path, i.ImageType, i.Path, {blurhash} FROM BaseItemImageInfos i
         JOIN BaseItems b ON i.ItemId=b.Id WHERE b.Path IS NOT NULL AND i.Path IS NOT NULL"
    );
    if let Some(art) = art_dir(&a.cfg.state)
        && let Ok(mut q) = conn.prepare(&sql)
        && let Ok(rows) = q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                // Jellyfin stores BlurHash text as a UTF-8 BLOB.
                match r.get_ref(3)? {
                    rusqlite::types::ValueRef::Text(b) | rusqlite::types::ValueRef::Blob(b) => {
                        std::str::from_utf8(b).ok().map(str::to_owned)
                    }
                    _ => None,
                },
            ))
        })
    {
        let mut copied = Map::new();
        for (item, kind, file, hash) in rows.flatten() {
            let file = expand(&file, data, &metadata);
            let Some(meta) = items.get_mut(item.trim_end_matches('/')) else {
                continue;
            };
            let Some(label) = image_label(kind, &file) else {
                continue;
            };
            if meta.images.contains_key(label) {
                continue;
            }
            let name = copied
                .entry(file.clone())
                .or_insert_with(|| match open_art(&file, &art_roots) {
                    Some(f) => copy_art(f, &art),
                    None => {
                        missing += 1;
                        None
                    }
                })
                .clone();
            if let Some(name) = name {
                meta.images.insert(label.into(), name);
                if let Some(hash) = hash.filter(|h| blurhash_valid(h)) {
                    meta.blurhashes.insert(label.into(), hash);
                }
            }
        }
        report.artwork_copied = copied
            .into_values()
            .flatten()
            .collect::<std::collections::HashSet<_>>()
            .len();
    }
    report.artwork_missing = missing;
    // A database that matches nothing never replaces an earlier import.
    let path = library::meta_path(&a.cfg.state);
    if items.is_empty() && path.exists() {
        return report;
    }
    let saved = serde_json::to_vec(&items)
        .ok()
        .is_some_and(|b| library::write_private(&path, &b).is_ok());
    if saved {
        report.meta_items = items.len();
    }
    report
}
