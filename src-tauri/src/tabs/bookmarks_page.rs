//! Página de gerenciamento de favoritos (`kite://bookmarks`): árvore com pastas e subpastas,
//! criar/renomear/apagar, mover por arrastar-e-soltar (ou "Mover para…") e busca.
//!
//! O HTML é estático (o único valor dinâmico é o token de escrita); os dados chegam por `fetch`
//! à API em [`super::bookmarks_api`] e entram na página só por `textContent`/propriedades do DOM,
//! nunca por `innerHTML`.

const TOKEN_PLACEHOLDER: &str = "__KITE_TOKEN__";

/// A página, com o token de escrita embutido.
pub fn html(token: &str) -> String {
    super::internal_style::apply(&PAGE.replace(TOKEN_PLACEHOLDER, token))
}

const PAGE: &str = r####"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Favoritos</title>
<style>
  /*__KITE_BASE_CSS__*/
  :root { --drop: #0a84ff; }
  main { max-width: 820px; margin: 0 auto; padding: 28px 20px 80px; }
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 6px; }
  h1 { font-size: 20px; font-weight: 600; margin: 0; }
  .hint { color: var(--fg2); margin: 0 0 14px; }
  button { border: 0; background: var(--chip); border-radius: 8px; padding: 6px 12px; cursor: pointer; }
  button:hover { background: var(--hover); }
  button.primary { background: var(--accent); color: var(--on-accent); }
  button.danger { color: var(--danger); }
  input[type=search], input[type=text], select { height: 32px; border-radius: 8px; border: 1px solid var(--line); padding: 0 10px; outline: none; }
  input[type=search], input[type=text] { background: transparent; }
  input:focus, select:focus { border-color: var(--fg2); }
  .bar { display: flex; gap: 8px; margin-bottom: 12px; }
  .bar input { flex: 1; min-width: 0; }
  .panel { display: flex; gap: 8px; flex-wrap: wrap; padding: 12px; margin-bottom: 12px; border: 1px solid var(--line); border-radius: 12px; }
  .panel input { flex: 1; min-width: 140px; }
  ul { list-style: none; margin: 0; padding: 0; }
  ul ul { margin-left: 22px; border-left: 1px solid var(--line); }
  .row { display: flex; align-items: center; gap: 8px; border-radius: 8px; padding: 5px 8px; position: relative; }
  .row:hover { background: var(--hover); }
  .row .name { flex: 1; min-width: 0; display: flex; gap: 8px; align-items: baseline; color: inherit; text-decoration: none; }
  .row .t { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 60%; }
  .row .u { color: var(--fg2); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .folder > .row .t { font-weight: 600; }
  .chev { width: 18px; text-align: center; cursor: pointer; color: var(--fg2); user-select: none; }
  .count { color: var(--fg3); font-size: 12px; }
  .actions { display: flex; gap: 4px; opacity: 0; }
  .row:hover .actions, .row:focus-within .actions { opacity: 1; }
  .actions button { background: none; padding: 3px 7px; color: var(--fg2); }
  .actions button:hover { background: var(--chip); color: var(--fg); }
  .actions select { height: 26px; font-size: 12px; max-width: 130px; }
  .row.drop-before::before, .row.drop-after::after { content: ""; position: absolute; left: 8px; right: 8px; height: 2px; background: var(--drop); }
  .row.drop-before::before { top: -1px; }
  .row.drop-after::after { bottom: -1px; }
  .row.drop-inside { outline: 2px solid var(--drop); outline-offset: -2px; }
  .row.dragging { opacity: .4; }
  .edit { flex: 1; height: 26px; }
  .divider { margin: 8px 8px; padding: 4px 0; border-top: 1px dashed var(--line); color: var(--fg3); font-size: 12px; }
  .empty { color: var(--fg2); padding: 24px 8px; }
  #status { color: var(--fg2); min-height: 18px; margin: 4px 8px 8px; }
  #status.error { color: var(--danger); }
  [hidden] { display: none !important; }
</style>
</head>
<body>
<main>
  <header>
    <h1>Favoritos</h1>
    <div>
      <button id="new-folder" type="button">Nova pasta</button>
      <button id="new-bookmark" type="button">Adicionar favorito</button>
    </div>
  </header>
  <p class="hint" id="hint"></p>

  <form class="panel" id="folder-form" hidden>
    <input id="folder-name" type="text" placeholder="Nome da pasta" maxlength="100" autocomplete="off">
    <button class="primary" type="submit">Criar</button>
    <button type="button" data-close="folder-form">Cancelar</button>
  </form>
  <form class="panel" id="bookmark-form" hidden>
    <input id="bookmark-url" type="text" placeholder="https://endereco.com" maxlength="2048" autocomplete="off">
    <input id="bookmark-title" type="text" placeholder="Título (opcional)" maxlength="300" autocomplete="off">
    <button class="primary" type="submit">Adicionar</button>
    <button type="button" data-close="bookmark-form">Cancelar</button>
  </form>

  <div class="bar"><input id="q" type="search" placeholder="Buscar nos favoritos" autocomplete="off"></div>
  <div id="status" role="status" aria-live="polite"></div>
  <div id="tree"></div>
</main>
<script>
(() => {
  const TOKEN = "__KITE_TOKEN__";
  const $ = (id) => document.getElementById(id);
  const state = { tree: { folders: [], bookmarks: [] }, barLimit: 10, query: "", collapsed: new Set(), drag: null };

  // Monta DOM só com texto e propriedades: nada vindo do banco vira HTML.
  function h(tag, props, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(props || {})) {
      if (key === "class") node.className = value;
      else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
      else if (key === "dataset") Object.assign(node.dataset, value);
      else node[key] = value;
    }
    for (const child of children.flat()) if (child != null) node.append(child);
    return node;
  }

  function say(message, isError) {
    const el = $("status");
    el.textContent = message || "";
    el.className = isError ? "error" : "";
  }

  async function read() {
    const response = await fetch("/bookmarks/api/tree", { cache: "no-store" });
    if (!response.ok) throw new Error("HTTP " + response.status);
    return response.json();
  }

  async function write(action, body) {
    const response = await fetch("/bookmarks/api/" + action, {
      method: "POST",
      headers: { "content-type": "application/json", "x-kite-token": TOKEN },
      body: JSON.stringify(body),
    });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(data.error || "HTTP " + response.status);
    return data;
  }

  async function act(action, body) {
    try { await write(action, body); say(""); } catch (error) { say(error.message, true); }
    await refresh();
  }

  async function refresh() {
    try {
      const data = await read();
      state.tree = data.tree;
      state.barLimit = data.bar_limit;
    } catch { say("Não consegui carregar os favoritos.", true); return; }
    render();
  }

  // ---- Árvore ---------------------------------------------------------------------------
  const safeHref = (url) => (/^https?:\/\//i.test(url) ? url : undefined);

  function folderOptions(skipId) {
    // Pastas em ordem de árvore, com recuo; exclui a própria pasta (e, por consequência, as filhas).
    const options = [h("option", { value: "", textContent: "Mover para…" }), h("option", { value: "root", textContent: "Raiz" })];
    const walk = (folders, depth) => {
      for (const f of folders) {
        if (f.id === skipId) continue;
        options.push(h("option", { value: String(f.id), textContent: "  ".repeat(depth + 1) + f.name }));
        walk(f.folders, depth + 1);
      }
    };
    walk(state.tree.folders, 0);
    return options;
  }

  function startRename(row, current, commit) {
    const input = h("input", { class: "edit", type: "text", value: current, maxLength: 300 });
    const finish = (save) => { if (save && input.value.trim() !== current) commit(input.value.trim()); else render(); };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") finish(true); if (e.key === "Escape") finish(false); });
    input.addEventListener("blur", () => finish(false));
    const name = row.querySelector(".name");
    name.replaceWith(input);
    input.focus(); input.select();
  }

  function actions(entry, kind) {
    const select = h("select", { ariaLabel: "Mover para", onchange: (e) => {
      const value = e.target.value;
      if (!value) return;
      act("move", { kind, id: entry.id, parent_id: value === "root" ? null : Number(value), index: 1e9 });
    } }, folderOptions(kind === "folder" ? entry.id : null));
    return h("div", { class: "actions" },
      select,
      h("button", { type: "button", title: "Renomear", textContent: "Renomear", onclick: (e) => {
        const row = e.target.closest(".row");
        startRename(row, kind === "folder" ? entry.name : entry.title, (value) =>
          act(kind === "folder" ? "rename_folder" : "rename", kind === "folder" ? { id: entry.id, name: value } : { id: entry.id, title: value }));
      } }),
      h("button", { type: "button", class: "danger", title: "Apagar", textContent: "Apagar", onclick: (e) => {
        const btn = e.target;
        if (kind === "folder" && !btn.dataset.armed) { btn.dataset.armed = "1"; btn.textContent = "Confirmar"; return; }
        act(kind === "folder" ? "delete_folder" : "delete", { id: entry.id });
      } }));
  }

  // ---- Arrastar e soltar ----------------------------------------------------------------
  function siblingsOf(parentId, kind) {
    if (parentId == null) return kind === "folder" ? state.tree.folders : state.tree.bookmarks;
    const find = (folders) => { for (const f of folders) { if (f.id === parentId) return f; const r = find(f.folders); if (r) return r; } };
    const node = find(state.tree.folders);
    return node ? (kind === "folder" ? node.folders : node.bookmarks) : [];
  }

  function zone(event, row, isFolder) {
    const rect = row.getBoundingClientRect();
    const y = (event.clientY - rect.top) / rect.height;
    if (isFolder) return y < 0.25 ? "before" : y > 0.75 ? "after" : "inside";
    return y < 0.5 ? "before" : "after";
  }

  function clearDropMarks() {
    document.querySelectorAll(".drop-before,.drop-after,.drop-inside").forEach((el) => el.classList.remove("drop-before", "drop-after", "drop-inside"));
  }

  function makeDraggable(row, kind, entry, parentId) {
    row.draggable = true;
    row.addEventListener("dragstart", (e) => {
      state.drag = { kind, id: entry.id, parentId };
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", kind + ":" + entry.id);
      row.classList.add("dragging");
    });
    row.addEventListener("dragend", () => { state.drag = null; row.classList.remove("dragging"); clearDropMarks(); });
    row.addEventListener("dragover", (e) => {
      if (!state.drag) return;
      const isFolder = kind === "folder";
      // Não deixa soltar uma pasta dentro dela mesma ou de uma filha (o servidor também recusa).
      if (state.drag.kind === "folder" && row.closest('[data-folder-id="' + state.drag.id + '"]')) return;
      e.preventDefault();
      clearDropMarks();
      row.classList.add("drop-" + zone(e, row, isFolder));
    });
    row.addEventListener("dragleave", () => row.classList.remove("drop-before", "drop-after", "drop-inside"));
    row.addEventListener("drop", (e) => {
      e.preventDefault();
      const drag = state.drag;
      if (!drag) return;
      const where = zone(e, row, kind === "folder");
      clearDropMarks();
      let parent, index;
      if (where === "inside") {
        parent = entry.id; index = 1e9;
      } else {
        parent = parentId;
        const same = siblingsOf(parentId, drag.kind);
        if (kind === drag.kind) {
          index = same.findIndex((s) => s.id === entry.id) + (where === "after" ? 1 : 0);
        } else {
          // Pastas aparecem antes dos favoritos: cruzar os grupos vai para a ponta do próprio grupo.
          index = drag.kind === "bookmark" ? 0 : same.length;
        }
        const from = same.findIndex((s) => s.id === drag.id);
        if (drag.parentId === parentId && from >= 0 && from < index) index -= 1; // o servidor tira o item antes de inserir
      }
      act("move", { kind: drag.kind, id: drag.id, parent_id: parent, index });
    });
  }

  // ---- Renderização ---------------------------------------------------------------------
  function bookmarkRow(b, parentId) {
    const row = h("div", { class: "row", dataset: { kind: "bookmark" } },
      h("span", { class: "chev" }),
      h("a", Object.assign({ class: "name", title: b.url }, safeHref(b.url) ? { href: b.url } : {}),
        h("span", { class: "t", textContent: b.title || b.url }),
        h("span", { class: "u", textContent: b.url })),
      actions(b, "bookmark"));
    makeDraggable(row, "bookmark", b, parentId);
    return h("li", {}, row);
  }

  function folderRow(f, parentId) {
    const collapsed = state.collapsed.has(f.id);
    const total = f.folders.length + f.bookmarks.length;
    const row = h("div", { class: "row" },
      h("span", { class: "chev", textContent: collapsed ? "▸" : "▾", onclick: () => {
        collapsed ? state.collapsed.delete(f.id) : state.collapsed.add(f.id);
        render();
      } }),
      h("span", { class: "name" }, h("span", { class: "t", textContent: f.name }), h("span", { class: "count", textContent: total ? total + (total === 1 ? " item" : " itens") : "vazia" })),
      actions(f, "folder"));
    makeDraggable(row, "folder", f, parentId);
    const li = h("li", { class: "folder", dataset: { folderId: String(f.id) } }, row);
    if (!collapsed && total) li.append(h("ul", {}, children(f.folders, f.bookmarks, f.id)));
    return li;
  }

  const children = (folders, bookmarks, parentId) =>
    [...folders.map((f) => folderRow(f, parentId)), ...bookmarks.map((b) => bookmarkRow(b, parentId))];

  function flatten(folders, bookmarks, out) {
    out.push(...bookmarks);
    for (const f of folders) flatten(f.folders, f.bookmarks, out);
    return out;
  }

  function render() {
    const root = $("tree");
    root.replaceChildren();
    const rootTotal = state.tree.folders.length + state.tree.bookmarks.length;
    $("hint").textContent = "A barra lateral mostra as " + state.barLimit + " primeiras entradas da raiz (pastas primeiro). Arraste para organizar.";

    if (state.query) {
      const q = state.query.toLowerCase();
      const found = flatten(state.tree.folders, state.tree.bookmarks, []).filter((b) => (b.title + " " + b.url).toLowerCase().includes(q));
      root.append(found.length ? h("ul", {}, found.map((b) => bookmarkRow(b, b.folder_id))) : h("p", { class: "empty", textContent: "Nenhum resultado." }));
      return;
    }
    if (rootTotal === 0) {
      root.append(h("p", { class: "empty", textContent: "Nenhum favorito ainda. Use Ctrl+D numa página ou “Adicionar favorito”." }));
      return;
    }
    const items = [...state.tree.folders.map((f) => ({ f })), ...state.tree.bookmarks.map((b) => ({ b }))];
    const ul = h("ul", {});
    items.forEach((item, i) => {
      if (i === state.barLimit) ul.append(h("li", { class: "divider", textContent: "Abaixo desta linha: fora da barra lateral" }));
      ul.append(item.f ? folderRow(item.f, null) : bookmarkRow(item.b, null));
    });
    root.append(ul);
  }

  // ---- Formulários ----------------------------------------------------------------------
  function toggleForm(id, focusId) {
    for (const other of ["folder-form", "bookmark-form"]) if (other !== id) $(other).hidden = true;
    $(id).hidden = !$(id).hidden;
    if (!$(id).hidden) $(focusId).focus();
  }
  $("new-folder").addEventListener("click", () => toggleForm("folder-form", "folder-name"));
  $("new-bookmark").addEventListener("click", () => toggleForm("bookmark-form", "bookmark-url"));
  document.querySelectorAll("[data-close]").forEach((b) => b.addEventListener("click", () => { $(b.dataset.close).hidden = true; }));
  $("folder-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const name = $("folder-name").value.trim();
    if (!name) return;
    await act("create_folder", { name, parent_id: null });
    $("folder-name").value = ""; $("folder-form").hidden = true;
  });
  $("bookmark-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const url = $("bookmark-url").value.trim();
    if (!url) return;
    await act("add", { url: /^[a-z][a-z0-9+.-]*:/i.test(url) ? url : "https://" + url, title: $("bookmark-title").value.trim(), folder_id: null });
    $("bookmark-url").value = ""; $("bookmark-title").value = ""; $("bookmark-form").hidden = true;
  });
  $("q").addEventListener("input", (e) => { state.query = e.target.value.trim(); render(); });

  refresh();
})();
</script>
</body>
</html>
"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_embedded_and_no_placeholder_is_left() {
        let page = html("abc123");
        assert!(page.contains("const TOKEN = \"abc123\";"));
        assert!(!page.contains(TOKEN_PLACEHOLDER));
    }

    #[test]
    fn data_never_goes_through_html_injection() {
        let page = html("t");
        for forbidden in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "eval(",
        ] {
            assert!(!page.contains(forbidden), "a página usa {forbidden}");
        }
    }

    #[test]
    fn writes_only_happen_through_post_with_the_token_header() {
        let page = html("t");
        assert!(page.contains("method: \"POST\""));
        assert!(page.contains("\"x-kite-token\": TOKEN"));
        assert_eq!(
            page.matches("fetch(").count(),
            2,
            "uma leitura e uma escrita"
        );
    }

    #[test]
    fn the_page_offers_the_expected_controls() {
        let page = html("t");
        for id in [
            "id=\"new-folder\"",
            "id=\"new-bookmark\"",
            "id=\"q\"",
            "id=\"tree\"",
            "id=\"folder-form\"",
        ] {
            assert!(page.contains(id), "falta {id}");
        }
    }
}
