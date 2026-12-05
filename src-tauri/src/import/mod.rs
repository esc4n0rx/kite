//! Importação de favoritos e histórico de Chrome, Edge, Brave e Firefox, lidos dos arquivos do
//! perfil. Senhas **não** são lidas daqui: o caminho é o CSV exportado pelo próprio navegador
//! (ver [`crate::vault`]). Cookies também não.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{Db, bookmarks, history, now_ms};

/// Teto de endereços de histórico (os mais recentes).
const HISTORY_LIMIT: usize = 20_000;
/// Milissegundos entre 1601 (época do Chromium) e 1970.
const CHROMIUM_EPOCH_MS: i64 = 11_644_473_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Chromium,
    Firefox,
}

struct Profile {
    id: String,
    browser: &'static str,
    name: String,
    family: Family,
    dir: PathBuf,
}

#[derive(Serialize)]
pub struct Source {
    id: String,
    browser: &'static str,
    profile: String,
}

fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort();
    out
}

fn profiles() -> Vec<Profile> {
    let mut out = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for (browser, key, relative) in [
            ("Google Chrome", "chrome", r"Google\Chrome\User Data"),
            ("Microsoft Edge", "edge", r"Microsoft\Edge\User Data"),
            ("Brave", "brave", r"BraveSoftware\Brave-Browser\User Data"),
        ] {
            for (name, dir) in subdirs(&local.join(relative)) {
                let is_profile = name == "Default" || name.starts_with("Profile ");
                if is_profile && (dir.join("Bookmarks").exists() || dir.join("History").exists()) {
                    out.push(Profile {
                        id: format!("{key}:{name}"),
                        browser,
                        name,
                        family: Family::Chromium,
                        dir,
                    });
                }
            }
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        for (name, dir) in subdirs(&roaming.join(r"Mozilla\Firefox\Profiles")) {
            if dir.join("places.sqlite").exists() {
                out.push(Profile {
                    id: format!("firefox:{name}"),
                    browser: "Firefox",
                    name,
                    family: Family::Firefox,
                    dir,
                });
            }
        }
    }
    out
}

/// Pasta de favoritos lida do outro navegador.
#[derive(Debug, Default, PartialEq)]
struct Folder {
    name: String,
    folders: Vec<Folder>,
    links: Vec<(String, String)>,
}

fn chromium_folder(node: &Value, name: String) -> Folder {
    let mut folder = Folder {
        name,
        ..Folder::default()
    };
    let children = node["children"].as_array().map(Vec::as_slice);
    for child in children.unwrap_or_default() {
        let title = child["name"].as_str().unwrap_or_default().to_owned();
        match child["type"].as_str() {
            Some("folder") => folder.folders.push(chromium_folder(child, title)),
            Some("url") => {
                if let Some(url) = child["url"].as_str().filter(|u| history::is_recordable(u)) {
                    folder.links.push((url.to_owned(), title));
                }
            }
            _ => {}
        }
    }
    folder
}

/// Arquivo `Bookmarks` (JSON) do Chromium: a barra vira a raiz; os outros viram subpastas.
fn chromium_bookmarks(json: &str) -> Result<Folder, String> {
    let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let roots = &value["roots"];
    let mut root = chromium_folder(&roots["bookmark_bar"], String::new());
    for (key, label) in [("other", "Outros"), ("synced", "Celular")] {
        let folder = chromium_folder(&roots[key], label.to_owned());
        if !folder.links.is_empty() || !folder.folders.is_empty() {
            root.folders.push(folder);
        }
    }
    Ok(root)
}

fn firefox_folder(conn: &Connection, id: i64, name: String, depth: u8) -> rusqlite::Result<Folder> {
    let mut folder = Folder {
        name,
        ..Folder::default()
    };
    let mut stmt = conn.prepare(
        "SELECT b.id, b.type, COALESCE(b.title, ''), p.url FROM moz_bookmarks b
         LEFT JOIN moz_places p ON p.id = b.fk WHERE b.parent = ?1 ORDER BY b.position",
    )?;
    let children = stmt
        .query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (child, kind, title, url) in children {
        match (kind, url) {
            (1, Some(url)) if history::is_recordable(&url) => folder.links.push((url, title)),
            // O limite de profundidade protege de um banco corrompido com ciclo.
            (2, _) if depth < 20 => {
                folder
                    .folders
                    .push(firefox_folder(conn, child, title, depth + 1)?);
            }
            _ => {}
        }
    }
    Ok(folder)
}

fn firefox_bookmarks(conn: &Connection) -> rusqlite::Result<Folder> {
    let mut root = Folder::default();
    for (guid, label) in [
        ("toolbar_____", "Barra"),
        ("menu________", "Menu"),
        ("unfiled_____", "Outros"),
    ] {
        let id: rusqlite::Result<i64> = conn.query_row(
            "SELECT id FROM moz_bookmarks WHERE guid = ?1",
            [guid],
            |r| r.get(0),
        );
        if let Ok(id) = id {
            let folder = firefox_folder(conn, id, label.to_owned(), 0)?;
            if !folder.links.is_empty() || !folder.folders.is_empty() {
                root.folders.push(folder);
            }
        }
    }
    Ok(root)
}

/// Grava a árvore em `parent`; devolve quantos favoritos novos entraram.
fn store_folder(
    conn: &Connection,
    folder: &Folder,
    parent: i64,
    now: i64,
) -> crate::storage::Result<usize> {
    let mut added = 0;
    for (url, title) in &folder.links {
        if !bookmarks::is_bookmarked(conn, url)? {
            bookmarks::add(conn, url, title, Some(parent), now)?;
            added += 1;
        }
    }
    for sub in &folder.folders {
        let id = bookmarks::create_folder(conn, &sub.name, Some(parent))?.id;
        added += store_folder(conn, sub, id, now)?;
    }
    Ok(added)
}

fn count_new(conn: &Connection, folder: &Folder) -> crate::storage::Result<usize> {
    let mut total = 0;
    for (url, _) in &folder.links {
        total += usize::from(!bookmarks::is_bookmarked(conn, url)?);
    }
    for sub in &folder.folders {
        total += count_new(conn, sub)?;
    }
    Ok(total)
}

/// Tudo numa pasta "Importado do X" (só criada se houver algo novo).
fn store_bookmarks(
    conn: &Connection,
    tree: &Folder,
    browser: &str,
) -> crate::storage::Result<usize> {
    let tx = conn.unchecked_transaction()?;
    if count_new(&tx, tree)? == 0 {
        return Ok(0);
    }
    let name = format!("Importado do {browser}");
    let root = bookmarks::create_folder(&tx, &name, None)?.id;
    let added = store_folder(&tx, tree, root, now_ms())?;
    tx.commit()?;
    Ok(added)
}

struct Visit {
    url: String,
    title: String,
    count: i64,
    at_ms: i64,
}

fn read_history(conn: &Connection, family: Family) -> rusqlite::Result<Vec<Visit>> {
    let sql = match family {
        Family::Chromium => {
            "SELECT url, COALESCE(title, ''), visit_count, last_visit_time FROM urls
             WHERE hidden = 0 AND last_visit_time > 0 ORDER BY last_visit_time DESC LIMIT ?1"
        }
        Family::Firefox => {
            "SELECT url, COALESCE(title, ''), visit_count, last_visit_date FROM moz_places
             WHERE hidden = 0 AND last_visit_date IS NOT NULL ORDER BY last_visit_date DESC
             LIMIT ?1"
        }
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([HISTORY_LIMIT as i64], |r| {
        let microseconds: i64 = r.get(3)?;
        Ok(Visit {
            url: r.get(0)?,
            title: r.get(1)?,
            count: r.get(2)?,
            at_ms: match family {
                Family::Chromium => microseconds / 1000 - CHROMIUM_EPOCH_MS,
                Family::Firefox => microseconds / 1000,
            },
        })
    })?;
    rows.collect()
}

/// Junta ao histórico sem somar duas vezes numa segunda importação.
fn store_history(conn: &Connection, visits: &[Visit]) -> crate::storage::Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut stored = 0;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO history (url, host, title, visit_count, last_visit)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (url) DO UPDATE SET
                visit_count = MAX(visit_count, excluded.visit_count),
                last_visit  = MAX(last_visit, excluded.last_visit),
                title       = CASE WHEN title = '' THEN excluded.title ELSE title END",
        )?;
        for visit in visits {
            let Some(host) =
                history::host_key(&visit.url).filter(|_| history::is_recordable(&visit.url))
            else {
                continue;
            };
            stmt.execute(params![
                visit.url,
                host,
                visit.title,
                visit.count.max(1),
                visit.at_ms
            ])?;
            stored += 1;
        }
    }
    tx.commit()?;
    Ok(stored)
}

/// Cópia temporária do banco (o navegador de origem pode estar aberto e travando o arquivo).
struct Copy(PathBuf);

impl Copy {
    fn of(file: &Path) -> Result<(Self, Connection), String> {
        let dir =
            std::env::temp_dir().join(format!("kite-import-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let guard = Self(dir);
        let name = file.file_name().ok_or("arquivo inválido")?;
        let target = guard.0.join(name);
        std::fs::copy(file, &target)
            .map_err(|e| format!("feche o outro navegador e tente de novo ({e})"))?;
        let wal = |p: &Path| PathBuf::from(format!("{}-wal", p.display()));
        if wal(file).exists() {
            let _ = std::fs::copy(wal(file), wal(&target));
        }
        let conn = Connection::open_with_flags(&target, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| e.to_string())?;
        Ok((guard, conn))
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Serialize, Default)]
pub struct Report {
    bookmarks: usize,
    history: usize,
}

fn run<R: Runtime>(
    app: &AppHandle<R>,
    profile: &Profile,
    want_bookmarks: bool,
    want_history: bool,
) -> Result<Report, String> {
    let db = app.state::<Db>();
    let mut report = Report::default();
    let storage = |e: crate::storage::StorageError| e.to_string();
    // O banco do Firefox guarda favoritos e histórico; o do Chromium, só o histórico.
    let database = match profile.family {
        Family::Firefox => Some(profile.dir.join("places.sqlite")),
        Family::Chromium => want_history.then(|| profile.dir.join("History")),
    };
    let copy = match database.filter(|f| f.exists()) {
        Some(file) => Some(Copy::of(&file)?),
        None => None,
    };
    if want_bookmarks {
        let tree = match (profile.family, &copy) {
            (Family::Firefox, Some((_, conn))) => {
                Some(firefox_bookmarks(conn).map_err(|e| e.to_string())?)
            }
            (Family::Chromium, _) => match std::fs::read_to_string(profile.dir.join("Bookmarks")) {
                Ok(json) => Some(chromium_bookmarks(&json)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.to_string()),
            },
            _ => None,
        };
        if let Some(tree) = tree {
            report.bookmarks = db
                .with(|c| store_bookmarks(c, &tree, profile.browser))
                .map_err(storage)?;
            crate::favorites::notify(app);
        }
    }
    if want_history && let Some((_, conn)) = &copy {
        let visits = read_history(conn, profile.family).map_err(|e| e.to_string())?;
        report.history = db.with(|c| store_history(c, &visits)).map_err(storage)?;
    }
    Ok(report)
}

#[tauri::command]
pub async fn import_sources() -> Vec<Source> {
    profiles()
        .into_iter()
        .map(|p| Source {
            id: p.id,
            browser: p.browser,
            profile: p.name,
        })
        .collect()
}

/// Importa do perfil `id` (um dos listados por [`import_sources`]; caminhos não vêm da UI).
#[tauri::command]
pub async fn import_browser<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    bookmarks: bool,
    history: bool,
) -> Result<Report, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let profile = profiles()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or("perfil não encontrado")?;
        run(&app, &profile, bookmarks, history)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"roots":{
      "bookmark_bar":{"type":"folder","children":[
        {"type":"url","name":"A","url":"https://a.com/"},
        {"type":"url","name":"js","url":"javascript:alert(1)"},
        {"type":"folder","name":"P","children":[{"type":"url","name":"B","url":"https://b.com/"}]}]},
      "other":{"type":"folder","children":[]},
      "synced":{"type":"folder","children":[]}}}"#;

    #[test]
    fn chromium_tree_skips_non_web_links_and_empty_roots() {
        let tree = chromium_bookmarks(JSON).unwrap();
        assert_eq!(tree.links.len(), 1);
        assert_eq!(tree.folders.len(), 1);
        assert_eq!(tree.folders[0].name, "P");
    }

    #[test]
    fn importing_twice_adds_nothing_new() {
        let db = Db::open_in_memory().unwrap();
        let tree = chromium_bookmarks(JSON).unwrap();
        let first = db.with(|c| store_bookmarks(c, &tree, "X")).unwrap();
        let second = db.with(|c| store_bookmarks(c, &tree, "X")).unwrap();
        assert_eq!((first, second), (2, 0));
    }

    #[test]
    fn history_keeps_the_largest_values() {
        let db = Db::open_in_memory().unwrap();
        let visit = |count, at_ms| Visit {
            url: "https://a.com/".into(),
            title: "A".into(),
            count,
            at_ms,
        };
        db.with(|c| store_history(c, &[visit(5, 100)])).unwrap();
        db.with(|c| store_history(c, &[visit(2, 50)])).unwrap();
        let found = db.with(|c| history::search(c, "a.com", 5)).unwrap();
        assert_eq!((found[0].visit_count, found[0].last_visit), (5, 100));
    }
}
