//! Favoritos e pastas. A URL é única: adicionar de novo não duplica (`Ctrl+D` alterna).

// A UI de favoritos (T09: pastas, renomear, mover) ainda não usa toda esta API; ela já é testada.
#![allow(dead_code)]

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{Result, escape_like};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bookmark {
    pub id: i64,
    pub folder_id: Option<i64>,
    pub url: String,
    pub title: String,
    pub position: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Folder {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub position: i64,
}

fn bookmark(r: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: r.get(0)?,
        folder_id: r.get(1)?,
        url: r.get(2)?,
        title: r.get(3)?,
        position: r.get(4)?,
        created_at: r.get(5)?,
    })
}

const BOOKMARK_COLUMNS: &str = "id, folder_id, url, title, position, created_at";

/// Adiciona no fim de `folder_id` (`None` = raiz). Se a URL já é favorita, devolve a existente.
pub fn add(
    conn: &Connection,
    url: &str,
    title: &str,
    folder_id: Option<i64>,
    now_ms: i64,
) -> Result<Bookmark> {
    if let Some(existing) = by_url(conn, url)? {
        return Ok(existing);
    }
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM bookmarks WHERE folder_id IS ?1",
        [folder_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO bookmarks (folder_id, url, title, position, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![folder_id, url, title, position, now_ms],
    )?;
    Ok(Bookmark {
        id: conn.last_insert_rowid(),
        folder_id,
        url: url.to_owned(),
        title: title.to_owned(),
        position,
        created_at: now_ms,
    })
}

pub fn by_url(conn: &Connection, url: &str) -> Result<Option<Bookmark>> {
    Ok(conn
        .query_row(
            &format!("SELECT {BOOKMARK_COLUMNS} FROM bookmarks WHERE url = ?1"),
            [url],
            bookmark,
        )
        .optional()?)
}

pub fn by_id(conn: &Connection, id: i64) -> Result<Option<Bookmark>> {
    Ok(conn
        .query_row(
            &format!("SELECT {BOOKMARK_COLUMNS} FROM bookmarks WHERE id = ?1"),
            [id],
            bookmark,
        )
        .optional()?)
}

pub fn is_bookmarked(conn: &Connection, url: &str) -> Result<bool> {
    Ok(by_url(conn, url)?.is_some())
}

/// Quantas entradas da raiz cabem na barra de favoritos (pastas e favoritos juntos).
pub const BAR_LIMIT: usize = 10;
/// Pasta que recebe os favoritos novos quando a barra já está cheia.
pub const OTHER_FOLDER: &str = "Outros favoritos";

/// Onde um favorito novo foi parar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Placement {
    /// Na raiz, dentro do limite da barra.
    Bar,
    /// Na pasta [`OTHER_FOLDER`] (a barra estava cheia).
    Other,
}

/// Entradas da raiz (pastas + favoritos): é o que a barra mostra, até [`BAR_LIMIT`].
pub fn root_entry_count(conn: &Connection) -> Result<usize> {
    let count: i64 = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM bookmark_folders WHERE parent_id IS NULL)
              + (SELECT COUNT(*) FROM bookmarks WHERE folder_id IS NULL)",
        [],
        |r| r.get(0),
    )?;
    Ok(count as usize)
}

/// Adiciona na raiz se a barra tem lugar; senão em "Outros favoritos" (criada se preciso).
/// Se a URL já é favorita, devolve a existente sem mexer.
pub fn add_smart(
    conn: &Connection,
    url: &str,
    title: &str,
    now_ms: i64,
) -> Result<(Bookmark, Placement)> {
    if let Some(existing) = by_url(conn, url)? {
        let placement = if existing.folder_id.is_none() {
            Placement::Bar
        } else {
            Placement::Other
        };
        return Ok((existing, placement));
    }
    if root_entry_count(conn)? < BAR_LIMIT {
        return Ok((add(conn, url, title, None, now_ms)?, Placement::Bar));
    }
    let existing_folder: Option<i64> = conn
        .query_row(
            "SELECT id FROM bookmark_folders WHERE parent_id IS NULL AND name = ?1
             ORDER BY id LIMIT 1",
            [OTHER_FOLDER],
            |r| r.get(0),
        )
        .optional()?;
    let folder_id = match existing_folder {
        Some(id) => id,
        None => create_folder(conn, OTHER_FOLDER, None)?.id,
    };
    Ok((
        add(conn, url, title, Some(folder_id), now_ms)?,
        Placement::Other,
    ))
}

/// `Ctrl+D`: remove se já é favorito, senão adiciona (ver [`add_smart`]).
/// Devolve onde ficou, ou `None` se foi removido.
pub fn toggle(conn: &Connection, url: &str, title: &str, now_ms: i64) -> Result<Option<Placement>> {
    if remove_by_url(conn, url)? {
        return Ok(None);
    }
    Ok(Some(add_smart(conn, url, title, now_ms)?.1))
}

/// Uma pasta com tudo dentro, para a barra e para o painel de gerenciamento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderNode {
    pub id: i64,
    pub name: String,
    pub folders: Vec<FolderNode>,
    pub bookmarks: Vec<Bookmark>,
}

/// A raiz: pastas primeiro, depois favoritos (cada grupo na ordem escolhida).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Tree {
    pub folders: Vec<FolderNode>,
    pub bookmarks: Vec<Bookmark>,
}

/// Carrega tudo e monta a árvore (2 consultas, sem recursão no banco).
pub fn tree(conn: &Connection) -> Result<Tree> {
    let all_folders = folders(conn)?;
    let all_bookmarks = {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {BOOKMARK_COLUMNS} FROM bookmarks ORDER BY position, id"
        ))?;
        let rows = stmt.query_map([], bookmark)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    fn build(
        parent: Option<i64>,
        folders: &[Folder],
        bookmarks: &[Bookmark],
    ) -> (Vec<FolderNode>, Vec<Bookmark>) {
        let nodes = folders
            .iter()
            .filter(|f| f.parent_id == parent)
            .map(|f| {
                let (sub_folders, sub_bookmarks) = build(Some(f.id), folders, bookmarks);
                FolderNode {
                    id: f.id,
                    name: f.name.clone(),
                    folders: sub_folders,
                    bookmarks: sub_bookmarks,
                }
            })
            .collect();
        let items = bookmarks
            .iter()
            .filter(|b| b.folder_id == parent)
            .cloned()
            .collect();
        (nodes, items)
    }
    let (folders, bookmarks) = build(None, &all_folders, &all_bookmarks);
    Ok(Tree { folders, bookmarks })
}

/// A pasta `candidate` é `folder` ou está dentro dela? (impede mover uma pasta para dentro de si)
fn is_inside(conn: &Connection, candidate: i64, folder: i64) -> Result<bool> {
    let mut current = Some(candidate);
    while let Some(id) = current {
        if id == folder {
            return Ok(true);
        }
        current = conn
            .query_row(
                "SELECT parent_id FROM bookmark_folders WHERE id = ?1",
                [id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten();
    }
    Ok(false)
}

/// Move um favorito para `folder_id` (`None` = raiz), na posição `index` entre os favoritos de
/// lá (limitada ao fim). Reordenar dentro da mesma pasta é o mesmo comando.
pub fn move_bookmark(
    conn: &Connection,
    id: i64,
    folder_id: Option<i64>,
    index: usize,
) -> Result<bool> {
    let tx = conn.unchecked_transaction()?;
    if !tx
        .query_row("SELECT 1 FROM bookmarks WHERE id = ?1", [id], |_| Ok(()))
        .optional()?
        .is_some()
    {
        return Ok(false);
    }
    if let Some(folder) = folder_id
        && !tx
            .query_row(
                "SELECT 1 FROM bookmark_folders WHERE id = ?1",
                [folder],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
    {
        return Ok(false);
    }
    let mut siblings: Vec<i64> = {
        let mut stmt = tx.prepare(
            "SELECT id FROM bookmarks WHERE folder_id IS ?1 AND id <> ?2 ORDER BY position, id",
        )?;
        let rows = stmt.query_map(params![folder_id, id], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    siblings.insert(index.min(siblings.len()), id);
    for (position, sibling) in siblings.iter().enumerate() {
        tx.execute(
            "UPDATE bookmarks SET folder_id = ?2, position = ?3 WHERE id = ?1",
            params![sibling, folder_id, position as i64],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

/// Move uma pasta para dentro de `parent_id` (`None` = raiz), na posição `index` entre as
/// pastas de lá. Recusa (`false`) mover uma pasta para dentro dela mesma ou de uma filha.
pub fn move_folder(
    conn: &Connection,
    id: i64,
    parent_id: Option<i64>,
    index: usize,
) -> Result<bool> {
    let tx = conn.unchecked_transaction()?;
    if !tx
        .query_row("SELECT 1 FROM bookmark_folders WHERE id = ?1", [id], |_| {
            Ok(())
        })
        .optional()?
        .is_some()
    {
        return Ok(false);
    }
    if let Some(parent) = parent_id {
        let target_exists = tx
            .query_row(
                "SELECT 1 FROM bookmark_folders WHERE id = ?1",
                [parent],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !target_exists || is_inside(&tx, parent, id)? {
            return Ok(false);
        }
    }
    let mut siblings: Vec<i64> = {
        let mut stmt = tx.prepare(
            "SELECT id FROM bookmark_folders WHERE parent_id IS ?1 AND id <> ?2
             ORDER BY position, id",
        )?;
        let rows = stmt.query_map(params![parent_id, id], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    siblings.insert(index.min(siblings.len()), id);
    for (position, sibling) in siblings.iter().enumerate() {
        tx.execute(
            "UPDATE bookmark_folders SET parent_id = ?2, position = ?3 WHERE id = ?1",
            params![sibling, parent_id, position as i64],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

pub fn remove_by_url(conn: &Connection, url: &str) -> Result<bool> {
    Ok(conn.execute("DELETE FROM bookmarks WHERE url = ?1", [url])? > 0)
}

pub fn remove(conn: &Connection, id: i64) -> Result<bool> {
    Ok(conn.execute("DELETE FROM bookmarks WHERE id = ?1", [id])? > 0)
}

pub fn rename(conn: &Connection, id: i64, title: &str) -> Result<()> {
    conn.execute(
        "UPDATE bookmarks SET title = ?2 WHERE id = ?1",
        params![id, title],
    )?;
    Ok(())
}

/// Favoritos de uma pasta (`None` = raiz), na ordem escolhida.
pub fn list(conn: &Connection, folder_id: Option<i64>) -> Result<Vec<Bookmark>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {BOOKMARK_COLUMNS} FROM bookmarks WHERE folder_id IS ?1 ORDER BY position, id"
    ))?;
    let rows = stmt.query_map([folder_id], bookmark)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Favoritos cujo título ou URL contém `query` (omnibox), mais recentes primeiro.
pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<Bookmark>> {
    let mut stmt = conn.prepare_cached(&format!(
        r"SELECT {BOOKMARK_COLUMNS} FROM bookmarks
          WHERE url LIKE ?1 ESCAPE '\' OR title LIKE ?1 ESCAPE '\'
          ORDER BY created_at DESC, id DESC LIMIT ?2"
    ))?;
    let pattern = format!("%{}%", escape_like(query));
    let rows = stmt.query_map(params![pattern, limit as i64], bookmark)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Todos os favoritos, mais recentes primeiro.
pub fn all(conn: &Connection) -> Result<Vec<Bookmark>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {BOOKMARK_COLUMNS} FROM bookmarks ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map([], bookmark)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Move para outra pasta, para o fim dela.
pub fn move_to_folder(conn: &Connection, id: i64, folder_id: Option<i64>) -> Result<()> {
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM bookmarks WHERE folder_id IS ?1",
        [folder_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "UPDATE bookmarks SET folder_id = ?2, position = ?3 WHERE id = ?1",
        params![id, folder_id, position],
    )?;
    Ok(())
}

pub fn create_folder(conn: &Connection, name: &str, parent_id: Option<i64>) -> Result<Folder> {
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM bookmark_folders WHERE parent_id IS ?1",
        [parent_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO bookmark_folders (parent_id, name, position) VALUES (?1, ?2, ?3)",
        params![parent_id, name, position],
    )?;
    Ok(Folder {
        id: conn.last_insert_rowid(),
        parent_id,
        name: name.to_owned(),
        position,
    })
}

pub fn rename_folder(conn: &Connection, id: i64, name: &str) -> Result<()> {
    conn.execute(
        "UPDATE bookmark_folders SET name = ?2 WHERE id = ?1",
        params![id, name],
    )?;
    Ok(())
}

/// Apaga a pasta com tudo dentro (subpastas e favoritos), por `ON DELETE CASCADE`.
pub fn delete_folder(conn: &Connection, id: i64) -> Result<bool> {
    Ok(conn.execute("DELETE FROM bookmark_folders WHERE id = ?1", [id])? > 0)
}

pub fn folders(conn: &Connection) -> Result<Vec<Folder>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, parent_id, name, position FROM bookmark_folders ORDER BY position, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Folder {
            id: r.get(0)?,
            parent_id: r.get(1)?,
            name: r.get(2)?,
            position: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    #[test]
    fn add_is_idempotent_per_url() {
        let db = db();
        let first = db.with(|c| add(c, "https://a.com/", "A", None, 1)).unwrap();
        let again = db
            .with(|c| add(c, "https://a.com/", "Outro", None, 2))
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(db.with(all).unwrap().len(), 1);
    }

    #[test]
    fn toggle_flips() {
        let db = db();
        let added = db.with(|c| toggle(c, "https://a.com/", "A", 1)).unwrap();
        assert_eq!(added, Some(Placement::Bar));
        assert!(db.with(|c| is_bookmarked(c, "https://a.com/")).unwrap());
        assert_eq!(
            db.with(|c| toggle(c, "https://a.com/", "A", 2)).unwrap(),
            None
        );
        assert!(!db.with(|c| is_bookmarked(c, "https://a.com/")).unwrap());
    }

    fn fill_bar(db: &Db) {
        for i in 0..BAR_LIMIT {
            db.with(|c| add(c, &format!("https://s{i}.com/"), "S", None, i as i64))
                .unwrap();
        }
    }

    #[test]
    fn the_bar_holds_ten_entries_counting_folders_too() {
        let db = db();
        db.with(|c| create_folder(c, "Pasta", None)).unwrap();
        for i in 0..BAR_LIMIT - 1 {
            let (_, placement) = db
                .with(|c| add_smart(c, &format!("https://s{i}.com/"), "S", 1))
                .unwrap();
            assert_eq!(placement, Placement::Bar, "item {i}");
        }
        assert_eq!(db.with(root_entry_count).unwrap(), BAR_LIMIT);
        let (extra, placement) = db
            .with(|c| add_smart(c, "https://extra.com/", "Extra", 2))
            .unwrap();
        assert_eq!(placement, Placement::Other);
        assert!(extra.folder_id.is_some());
    }

    #[test]
    fn overflow_goes_to_one_shared_other_folder() {
        let db = db();
        fill_bar(&db);
        let (a, _) = db.with(|c| add_smart(c, "https://a.com/", "A", 1)).unwrap();
        let (b, _) = db.with(|c| add_smart(c, "https://b.com/", "B", 2)).unwrap();
        assert_eq!(a.folder_id, b.folder_id);
        let tree = db.with(tree).unwrap();
        let other: Vec<_> = tree
            .folders
            .iter()
            .filter(|f| f.name == OTHER_FOLDER)
            .collect();
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].bookmarks.len(), 2);
    }

    #[test]
    fn adding_an_existing_url_reports_where_it_lives() {
        let db = db();
        fill_bar(&db);
        let (first, _) = db.with(|c| add_smart(c, "https://a.com/", "A", 1)).unwrap();
        let (again, placement) = db.with(|c| add_smart(c, "https://a.com/", "A", 2)).unwrap();
        assert_eq!(first.id, again.id);
        assert_eq!(placement, Placement::Other);
        assert_eq!(
            db.with(|c| add_smart(c, "https://s0.com/", "S", 3))
                .unwrap()
                .1,
            Placement::Bar
        );
    }

    #[test]
    fn removing_from_a_full_bar_frees_a_slot() {
        let db = db();
        fill_bar(&db);
        db.with(|c| remove_by_url(c, "https://s3.com/")).unwrap();
        let (_, placement) = db
            .with(|c| add_smart(c, "https://new.com/", "N", 1))
            .unwrap();
        assert_eq!(placement, Placement::Bar);
    }

    #[test]
    fn tree_nests_folders_and_keeps_order() {
        let db = db();
        let work = db.with(|c| create_folder(c, "Trabalho", None)).unwrap();
        let docs = db
            .with(|c| create_folder(c, "Docs", Some(work.id)))
            .unwrap();
        db.with(|c| add(c, "https://x.com/", "X", Some(docs.id), 1))
            .unwrap();
        db.with(|c| add(c, "https://b.com/", "B", None, 2)).unwrap();
        db.with(|c| add(c, "https://a.com/", "A", None, 3)).unwrap();
        let tree = db.with(tree).unwrap();
        assert_eq!(tree.folders.len(), 1);
        assert_eq!(tree.folders[0].folders[0].name, "Docs");
        assert_eq!(
            tree.folders[0].folders[0].bookmarks[0].url,
            "https://x.com/"
        );
        let order: Vec<_> = tree.bookmarks.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(order, ["B", "A"]);
    }

    #[test]
    fn move_bookmark_reorders_inside_a_folder() {
        let db = db();
        let a = db.with(|c| add(c, "https://a.com/", "A", None, 1)).unwrap();
        db.with(|c| add(c, "https://b.com/", "B", None, 2)).unwrap();
        db.with(|c| add(c, "https://c.com/", "C", None, 3)).unwrap();
        assert!(db.with(|c| move_bookmark(c, a.id, None, 2)).unwrap());
        let titles: Vec<_> = db
            .with(tree)
            .unwrap()
            .bookmarks
            .iter()
            .map(|b| b.title.clone())
            .collect();
        assert_eq!(titles, ["B", "C", "A"]);
        assert!(db.with(|c| move_bookmark(c, a.id, None, 0)).unwrap());
        assert_eq!(db.with(tree).unwrap().bookmarks[0].title, "A");
    }

    #[test]
    fn move_bookmark_into_a_folder_and_back_to_the_root() {
        let db = db();
        let folder = db.with(|c| create_folder(c, "F", None)).unwrap();
        let a = db.with(|c| add(c, "https://a.com/", "A", None, 1)).unwrap();
        assert!(
            db.with(|c| move_bookmark(c, a.id, Some(folder.id), 99))
                .unwrap()
        );
        assert_eq!(db.with(tree).unwrap().folders[0].bookmarks.len(), 1);
        assert!(db.with(|c| move_bookmark(c, a.id, None, 0)).unwrap());
        assert!(db.with(tree).unwrap().folders[0].bookmarks.is_empty());
    }

    #[test]
    fn move_bookmark_to_a_missing_folder_or_id_is_refused() {
        let db = db();
        let a = db.with(|c| add(c, "https://a.com/", "A", None, 1)).unwrap();
        assert!(!db.with(|c| move_bookmark(c, a.id, Some(999), 0)).unwrap());
        assert!(!db.with(|c| move_bookmark(c, 999, None, 0)).unwrap());
        assert_eq!(db.with(tree).unwrap().bookmarks.len(), 1);
    }

    #[test]
    fn move_folder_reorders_and_nests() {
        let db = db();
        let a = db.with(|c| create_folder(c, "A", None)).unwrap();
        let b = db.with(|c| create_folder(c, "B", None)).unwrap();
        assert!(db.with(|c| move_folder(c, b.id, None, 0)).unwrap());
        let names: Vec<_> = db
            .with(tree)
            .unwrap()
            .folders
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert_eq!(names, ["B", "A"]);
        assert!(db.with(|c| move_folder(c, a.id, Some(b.id), 0)).unwrap());
        let t = db.with(tree).unwrap();
        assert_eq!(t.folders.len(), 1);
        assert_eq!(t.folders[0].folders[0].name, "A");
    }

    #[test]
    fn a_folder_cannot_go_inside_itself_or_its_descendants() {
        let db = db();
        let parent = db.with(|c| create_folder(c, "P", None)).unwrap();
        let child = db.with(|c| create_folder(c, "C", Some(parent.id))).unwrap();
        let grandchild = db.with(|c| create_folder(c, "G", Some(child.id))).unwrap();
        assert!(
            !db.with(|c| move_folder(c, parent.id, Some(parent.id), 0))
                .unwrap()
        );
        assert!(
            !db.with(|c| move_folder(c, parent.id, Some(child.id), 0))
                .unwrap()
        );
        assert!(
            !db.with(|c| move_folder(c, parent.id, Some(grandchild.id), 0))
                .unwrap()
        );
        // E nada mudou:
        let t = db.with(tree).unwrap();
        assert_eq!(t.folders[0].name, "P");
        assert_eq!(t.folders[0].folders[0].folders[0].name, "G");
        assert!(db.with(|c| move_folder(c, grandchild.id, None, 0)).unwrap());
    }

    #[test]
    fn positions_grow_within_each_folder() {
        let db = db();
        let folder = db.with(|c| create_folder(c, "Dev", None)).unwrap();
        let a = db.with(|c| add(c, "https://a.com/", "A", None, 1)).unwrap();
        let b = db.with(|c| add(c, "https://b.com/", "B", None, 2)).unwrap();
        let c1 = db
            .with(|c| add(c, "https://c.com/", "C", Some(folder.id), 3))
            .unwrap();
        assert_eq!((a.position, b.position, c1.position), (0, 1, 0));
        let root = db.with(|c| list(c, None)).unwrap();
        assert_eq!(
            root.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
            ["A", "B"]
        );
        assert_eq!(db.with(|c| list(c, Some(folder.id))).unwrap().len(), 1);
    }

    #[test]
    fn deleting_a_folder_deletes_its_contents() {
        let db = db();
        let parent = db.with(|c| create_folder(c, "Pai", None)).unwrap();
        let child = db
            .with(|c| create_folder(c, "Filha", Some(parent.id)))
            .unwrap();
        db.with(|c| add(c, "https://x.com/", "X", Some(child.id), 1))
            .unwrap();
        db.with(|c| add(c, "https://keep.com/", "Keep", None, 2))
            .unwrap();
        assert!(db.with(|c| delete_folder(c, parent.id)).unwrap());
        assert!(db.with(folders).unwrap().is_empty());
        let left = db.with(all).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].url, "https://keep.com/");
    }

    #[test]
    fn move_goes_to_the_end_of_the_target_folder() {
        let db = db();
        let folder = db.with(|c| create_folder(c, "F", None)).unwrap();
        db.with(|c| add(c, "https://a.com/", "A", Some(folder.id), 1))
            .unwrap();
        let b = db.with(|c| add(c, "https://b.com/", "B", None, 2)).unwrap();
        db.with(|c| move_to_folder(c, b.id, Some(folder.id)))
            .unwrap();
        let in_folder = db.with(|c| list(c, Some(folder.id))).unwrap();
        assert_eq!(in_folder.len(), 2);
        assert_eq!(in_folder[1].url, "https://b.com/");
        assert!(db.with(|c| list(c, None)).unwrap().is_empty());
    }

    #[test]
    fn search_matches_title_or_url_and_treats_wildcards_literally() {
        let db = db();
        db.with(|c| add(c, "https://rust-lang.org/", "Rust", None, 1))
            .unwrap();
        db.with(|c| add(c, "https://example.com/50%25", "Promo", None, 2))
            .unwrap();
        assert_eq!(db.with(|c| search(c, "RUST", 10)).unwrap().len(), 1);
        assert_eq!(db.with(|c| search(c, "promo", 10)).unwrap().len(), 1);
        assert_eq!(db.with(|c| search(c, "%", 10)).unwrap().len(), 1);
        assert!(db.with(|c| search(c, "_", 10)).unwrap().is_empty());
    }

    #[test]
    fn rename_and_remove() {
        let db = db();
        let b = db.with(|c| add(c, "https://a.com/", "A", None, 1)).unwrap();
        db.with(|c| rename(c, b.id, "Novo")).unwrap();
        assert_eq!(
            db.with(|c| by_url(c, "https://a.com/"))
                .unwrap()
                .unwrap()
                .title,
            "Novo"
        );
        assert!(db.with(|c| remove(c, b.id)).unwrap());
        assert!(!db.with(|c| remove(c, b.id)).unwrap());
    }

    #[test]
    fn folders_can_be_renamed() {
        let db = db();
        let f = db.with(|c| create_folder(c, "Velha", None)).unwrap();
        db.with(|c| rename_folder(c, f.id, "Nova")).unwrap();
        assert_eq!(db.with(folders).unwrap()[0].name, "Nova");
    }
}
