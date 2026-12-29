//! The local copy of mod.io's SnowRunner catalogue, so that browsing is instant and works offline.

use crate::error::{Context, Result};
use crate::model::{CatalogMod, CatalogPage, CatalogQuery, CatalogSort, CatalogStatus, TagCount};
use crate::modio::{self, Credentials};
use crate::published_catalog;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

const FILE: &str = "snowman-catalog.db";
/// A complete refresh also removes mods that were deleted from mod.io.
const FULL_SYNC_SECONDS: i64 = 7 * 24 * 3600;
const COLUMNS: &str = "modio_id, name, summary, author, profile_url, thumbnail_url, modfile_id, \
    modfile_version, file_size, tags_json, date_updated, downloads_total, subscribers_total, download_url, \
    has_dependencies";

pub struct Catalog {
    db: Mutex<Connection>,
}

impl Catalog {
    pub fn open(data: &Path) -> Result<Self> {
        let db = Connection::open(data.join(FILE)).context(|| "Cannot open the catalogue")?;
        Self::with(db)
    }

    fn with(db: Connection) -> Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS modio_mods (
                modio_id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                summary TEXT NOT NULL,
                profile_url TEXT NOT NULL,
                thumbnail_url TEXT NOT NULL,
                download_url TEXT NOT NULL,
                modfile_id INTEGER NOT NULL,
                modfile_version TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                date_updated INTEGER NOT NULL,
                downloads_total INTEGER NOT NULL,
                subscribers_total INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS modio_mods_fts
                USING fts5(modio_id UNINDEXED, name, summary, tags, tokenize='unicode61');
            CREATE TABLE IF NOT EXISTS catalog_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);",
        )
        .context(|| "Cannot prepare the catalogue")?;
        // Older versions did not store these.
        for (column, kind) in [
            ("author", "TEXT NOT NULL DEFAULT ''"),
            ("file_size", "INTEGER NOT NULL DEFAULT 0"),
            // Not known, so better look it up than say nothing.
            ("has_dependencies", "INTEGER NOT NULL DEFAULT 1"),
        ] {
            let exists = db
                .prepare("SELECT 1 FROM pragma_table_info('modio_mods') WHERE name = ?1")
                .and_then(|mut s| s.exists([column]))
                .context(|| "Cannot read the catalogue")?;
            if !exists {
                db.execute_batch(&format!(
                    "ALTER TABLE modio_mods ADD COLUMN {column} {kind}"
                ))
                .context(|| "Cannot upgrade the catalogue")?;
            }
        }
        Ok(Self { db: Mutex::new(db) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn save(&self, mods: &[CatalogMod]) -> Result<()> {
        let mut db = self.db();
        let run = |db: &mut Connection| -> rusqlite::Result<()> {
            let tx = db.transaction()?;
            for m in mods {
                let tags = serde_json::to_string(&m.tags).unwrap_or_else(|_| "[]".into());
                tx.prepare_cached(
                    "INSERT OR REPLACE INTO modio_mods (modio_id, name, summary, author, profile_url,
                        thumbnail_url, modfile_id, modfile_version, file_size, tags_json, date_updated,
                        downloads_total, subscribers_total, download_url, has_dependencies, updated_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
                )?
                .execute(params![
                    m.modio_id, m.name, m.summary, m.author, m.profile_url, m.thumbnail_url,
                    m.file_id, m.version, m.file_size as i64, tags, m.date_updated, m.downloads,
                    m.subscribers, m.download_url, m.has_dependencies, now()
                ])?;
                tx.prepare_cached("DELETE FROM modio_mods_fts WHERE modio_id = ?1")?
                    .execute([m.modio_id])?;
                tx.prepare_cached(
                    "INSERT INTO modio_mods_fts (modio_id, name, summary, tags) VALUES (?1,?2,?3,?4)",
                )?
                .execute(params![
                    m.modio_id,
                    format!("{} {}", m.name, m.author),
                    m.summary,
                    m.tags.join(" ")
                ])?;
            }
            tx.commit()
        };
        run(&mut db).context(|| "Cannot save the catalogue")
    }

    fn keep_only(&self, ids: &HashSet<i64>) -> Result<()> {
        let mut db = self.db();
        let run = |db: &mut Connection| -> rusqlite::Result<()> {
            let known: Vec<i64> = db
                .prepare("SELECT modio_id FROM modio_mods")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let tx = db.transaction()?;
            for id in known.iter().filter(|id| !ids.contains(id)) {
                tx.execute("DELETE FROM modio_mods WHERE modio_id = ?1", [id])?;
                tx.execute("DELETE FROM modio_mods_fts WHERE modio_id = ?1", [id])?;
            }
            tx.commit()
        };
        run(&mut db).context(|| "Cannot tidy the catalogue")
    }

    pub fn get(&self, id: i64) -> Option<CatalogMod> {
        self.db()
            .query_row(
                &format!("SELECT {COLUMNS} FROM modio_mods WHERE modio_id = ?1"),
                [id],
                read_row,
            )
            .optional()
            .ok()?
    }

    pub fn search(&self, query: &CatalogQuery) -> Result<CatalogPage> {
        let mut filter = String::from("1");
        let mut values: Vec<Sql> = Vec::new();
        let words = match_expression(&query.text);
        if !words.is_empty() {
            filter.push_str(
                " AND modio_id IN (SELECT modio_id FROM modio_mods_fts WHERE modio_mods_fts MATCH ?)",
            );
            values.push(words.into());
        }
        for tag in &query.tags {
            filter.push_str(" AND EXISTS (SELECT 1 FROM json_each(tags_json) WHERE value = ?)");
            values.push(tag.clone().into());
        }
        let order = match query.sort {
            CatalogSort::Downloads => "downloads_total DESC",
            CatalogSort::Updated => "date_updated DESC",
            CatalogSort::Subscribers => "subscribers_total DESC",
            CatalogSort::Name => "name COLLATE NOCASE",
        };
        let db = self.db();
        let run = || -> rusqlite::Result<CatalogPage> {
            let total = db.query_row(
                &format!("SELECT COUNT(*) FROM modio_mods WHERE {filter}"),
                params_from_iter(&values),
                |r| r.get(0),
            )?;
            let limit = query.limit.clamp(1, 200);
            let items = db
                .prepare(&format!(
                    "SELECT {COLUMNS} FROM modio_mods WHERE {filter}
                     ORDER BY {order}, modio_id LIMIT {limit} OFFSET {}",
                    query.offset
                ))?
                .query_map(params_from_iter(&values), read_row)?
                .collect::<rusqlite::Result<_>>()?;
            Ok(CatalogPage { items, total })
        };
        run().context(|| "Cannot search the catalogue")
    }

    pub fn status(&self) -> Result<CatalogStatus> {
        let synced_at = self.meta("synced_at");
        let db = self.db();
        let run = || -> rusqlite::Result<CatalogStatus> {
            let (count, newest): (u32, i64) = db.query_row(
                "SELECT COUNT(*), COALESCE(MAX(updated_at), 0) FROM modio_mods",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let tags = db
                .prepare(
                    "SELECT value, COUNT(*) AS n FROM modio_mods, json_each(tags_json)
                     GROUP BY value ORDER BY n DESC, value",
                )?
                .query_map([], |r| {
                    Ok(TagCount {
                        name: r.get(0)?,
                        count: r.get(1)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(CatalogStatus {
                count,
                synced_at: if synced_at > 0 { synced_at } else { newest },
                tags,
            })
        };
        run().context(|| "Cannot read the catalogue")
    }

    fn meta(&self, key: &str) -> i64 {
        self.db()
            .query_row(
                "SELECT value FROM catalog_meta WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    fn set_meta(&self, key: &str, value: i64) -> Result<()> {
        self.db()
            .execute(
                "INSERT OR REPLACE INTO catalog_meta VALUES (?1, ?2)",
                params![key, value],
            )
            .map(|_| ())
            .context(|| "Cannot save the catalogue")
    }

    /// Fetches what changed since last time, or everything once a week.
    pub fn sync(
        &self,
        credentials: &Credentials,
        mut progress: impl FnMut(u32, u32),
    ) -> Result<()> {
        if !credentials.can_ask_modio() {
            return self.read_published();
        }
        let started = now();
        let synced_at = self.meta("synced_at");
        let full = synced_at == 0 || started - self.meta("full_sync_at") > FULL_SYNC_SECONDS;
        // Overlap a little, in case the clocks differ.
        let since = (!full).then_some(synced_at - 3600);
        let mut ids = HashSet::new();
        let mut offset = 0;
        loop {
            let page = modio::list_mods(offset, since, credentials, modio::MOST_WAITS)?;
            self.save(&page.mods)?;
            ids.extend(page.mods.iter().map(|m| m.modio_id));
            offset += page.received;
            progress(offset, page.total);
            if page.received == 0 || offset >= page.total {
                break;
            }
        }
        if full && !ids.is_empty() {
            self.keep_only(&ids)?;
            self.set_meta("full_sync_at", started)?;
        }
        self.set_meta("synced_at", started)
    }

    /// Replaces everything by what SnowMan's service has published, unless that is older.
    fn read_published(&self) -> Result<()> {
        let published = published_catalog::fetch_catalog()?;
        if published.generated_at < self.meta("synced_at") {
            return Ok(());
        }
        let mods: Vec<CatalogMod> = published.mods.iter().filter_map(modio::parse_mod).collect();
        self.save(&mods)?;
        self.keep_only(&mods.iter().map(|m| m.modio_id).collect())?;
        // The service lists only what it has looked up, so the first refresh with an own key gets all.
        self.set_meta("full_sync_at", 0)?;
        self.set_meta("synced_at", published.generated_at.min(now()))
    }
}

fn read_row(row: &Row) -> rusqlite::Result<CatalogMod> {
    let tags: Vec<String> = serde_json::from_str(&row.get::<_, String>(9)?).unwrap_or_default();
    let download_url: String = row.get(13)?;
    Ok(CatalogMod {
        modio_id: row.get(0)?,
        name: row.get(1)?,
        summary: row.get(2)?,
        author: row.get(3)?,
        profile_url: row.get(4)?,
        thumbnail_url: row.get(5)?,
        file_id: row.get(6)?,
        version: row.get(7)?,
        file_size: row.get::<_, i64>(8)?.max(0) as u64,
        manual: modio::is_manual(&tags),
        tags,
        date_updated: row.get(10)?,
        downloads: row.get(11)?,
        subscribers: row.get(12)?,
        installable: !download_url.is_empty(),
        download_url,
        has_dependencies: row.get(14)?,
    })
}

/// Every word must match the start of a word in the mod. Quoting keeps FTS operators out.
fn match_expression(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Catalog {
        let c = Catalog::with(Connection::open_in_memory().unwrap()).unwrap();
        let entry = |id, name: &str, author: &str, downloads, tags: &[&str]| CatalogMod {
            modio_id: id,
            name: name.into(),
            author: author.into(),
            downloads,
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            download_url: "https://x".into(),
            installable: true,
            ..CatalogMod::default()
        };
        c.save(&[
            entry(1, "Heavy Winch", "Olga", 5, &["Tweak", "Manual Install"]),
            entry(2, "Scout 800", "Ivan", 50, &["Vehicle"]),
            entry(3, "Winch \"AND\" more", "Ivan", 20, &["Tweak"]),
        ])
        .unwrap();
        c
    }

    fn find(c: &Catalog, text: &str, tags: &[&str], sort: CatalogSort) -> Vec<i64> {
        let page = c
            .search(&CatalogQuery {
                text: text.into(),
                tags: tags.iter().map(|t| (*t).to_string()).collect(),
                sort,
                offset: 0,
                limit: 10,
            })
            .unwrap();
        assert_eq!(page.total as usize, page.items.len());
        page.items.iter().map(|m| m.modio_id).collect()
    }

    #[test]
    fn searches_filters_and_sorts() {
        let c = catalogue();
        assert_eq!(find(&c, "", &[], CatalogSort::Downloads), [2, 3, 1]);
        assert_eq!(find(&c, "", &[], CatalogSort::Name), [1, 2, 3]);
        assert_eq!(find(&c, "winc", &[], CatalogSort::Downloads), [3, 1]);
        assert_eq!(find(&c, "winch ivan", &[], CatalogSort::Downloads), [3]);
        assert_eq!(
            find(&c, "", &["Tweak", "Manual Install"], CatalogSort::Downloads),
            [1]
        );
        assert_eq!(
            find(&c, "\" OR * (", &[], CatalogSort::Downloads),
            Vec::<i64>::new()
        );
        assert!(c.get(1).unwrap().manual);
    }

    #[test]
    fn saving_again_replaces_and_tidying_removes() {
        let c = catalogue();
        let mut m = c.get(1).unwrap();
        m.name = "Renamed".into();
        c.save(&[m]).unwrap();
        assert_eq!(find(&c, "heavy", &[], CatalogSort::Name), Vec::<i64>::new());
        assert_eq!(find(&c, "renamed", &[], CatalogSort::Name), [1]);
        c.keep_only(&HashSet::from([2])).unwrap();
        assert_eq!(find(&c, "", &[], CatalogSort::Name), [2]);
        let status = c.status().unwrap();
        assert_eq!(status.count, 1);
        assert_eq!(
            status.tags,
            [TagCount {
                name: "Vehicle".into(),
                count: 1
            }]
        );
        assert!(status.synced_at > 0);
    }

    #[test]
    fn a_first_refresh_with_an_own_key_is_complete() {
        use crate::published_catalog::tests::{pack, serve};
        let c = Catalog::with(Connection::open_in_memory().unwrap()).unwrap();
        let list = serde_json::json!({ "format": 1, "generated_at": 1000, "mods": [{ "id": 1 }] });
        serve(vec![("catalogue", pack(&list))]);
        c.sync(&Credentials::default(), |_, _| {}).unwrap();
        // The published list can be a part, while the service is new.
        assert_eq!((c.meta("synced_at"), c.meta("full_sync_at")), (1000, 0));
    }

    #[test]
    fn upgrades_a_catalogue_from_an_older_version() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE modio_mods (modio_id INTEGER PRIMARY KEY, name TEXT NOT NULL, summary TEXT NOT NULL,
             profile_url TEXT NOT NULL, thumbnail_url TEXT NOT NULL, download_url TEXT NOT NULL,
             modfile_id INTEGER NOT NULL, modfile_version TEXT NOT NULL, tags_json TEXT NOT NULL,
             date_updated INTEGER NOT NULL, downloads_total INTEGER NOT NULL,
             subscribers_total INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO modio_mods VALUES (9,'Old','','','','',1,'','[]',0,0,0,1700000000);",
        )
        .unwrap();
        let c = Catalog::with(db).unwrap();
        assert_eq!(c.get(9).unwrap().author, "");
        // Not known, so it is looked up.
        assert!(c.get(9).unwrap().has_dependencies);
        assert_eq!(c.status().unwrap().synced_at, 1_700_000_000);
    }
}
