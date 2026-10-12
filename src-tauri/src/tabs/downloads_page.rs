//! Página de downloads (`kite://downloads`): lista com progresso ao vivo, ações por item e
//! configurações (pasta e "perguntar onde salvar").
//!
//! HTML estático (o único valor dinâmico é o token de escrita); os dados chegam por `fetch` à API
//! em [`super::downloads_api`] (consultada a cada segundo enquanto algo baixa) e entram na página só
//! por `textContent`/propriedades do DOM, nunca por `innerHTML`.

const TOKEN_PLACEHOLDER: &str = "__KITE_TOKEN__";

/// A página, com o token de escrita embutido.
pub fn html(token: &str) -> String {
    super::internal_style::apply(&PAGE.replace(TOKEN_PLACEHOLDER, token))
}

const PAGE: &str = r####"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Downloads</title>
<style>
  /*__KITE_BASE_CSS__*/
  main { max-width: 820px; margin: 0 auto; padding: 28px 20px 80px; }
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 14px; }
  h1 { font-size: 20px; font-weight: 600; margin: 0; }
  button { border: 0; background: var(--chip); border-radius: 8px; padding: 6px 12px; cursor: pointer; }
  button:hover { background: var(--hover); }
  button.danger { color: var(--danger); }
  button:disabled { opacity: .5; cursor: default; }
  input[type=search] { height: 34px; border-radius: 8px; border: 1px solid var(--line); background: transparent; padding: 0 12px; outline: none; width: 100%; }
  input[type=search]:focus { border-color: var(--fg2); }
  .panel { border: 1px solid var(--line); border-radius: 12px; padding: 12px 14px; margin-bottom: 14px; display: flex; flex-direction: column; gap: 8px; }
  .panel .row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .panel .path { flex: 1; min-width: 0; color: var(--fg2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .panel label { display: flex; align-items: center; gap: 8px; }
  .panel input[type=checkbox] { accent-color: var(--accent); margin: 0; }
  #status { color: var(--fg2); min-height: 18px; margin: 4px 2px 8px; }
  #status.error { color: var(--danger); }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; flex-direction: column; gap: 6px; border-radius: 10px; padding: 10px 12px; }
  li:hover { background: var(--hover); }
  .top { display: flex; align-items: baseline; gap: 10px; }
  .name { font-weight: 500; flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .time { color: var(--fg3); font-size: 12px; white-space: nowrap; }
  .sub { color: var(--fg2); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub.error { color: var(--danger); }
  .bar { height: 4px; border-radius: 2px; background: var(--chip); overflow: hidden; }
  .bar > i { display: block; height: 100%; background: var(--accent); border-radius: 2px; transition: width .25s linear; }
  .bar.indeterminate > i { width: 35% !important; animation: slide 1.1s ease-in-out infinite; }
  @keyframes slide { 0% { margin-left: -35%; } 100% { margin-left: 100%; } }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .actions button { padding: 3px 10px; font-size: 12px; background: none; color: var(--fg2); }
  .actions button:hover { background: var(--chip); color: var(--fg); }
  .actions button.danger { color: var(--danger); }
  .done { opacity: .85; }
  .empty { color: var(--fg2); padding: 24px 4px; }
  [hidden] { display: none !important; }
</style>
</head>
<body>
<main>
  <header>
    <h1>Downloads</h1>
    <button id="clear" type="button">Limpar concluídos</button>
  </header>

  <section class="panel" aria-label="Configurações de downloads">
    <div class="row">
      <span>Salvar em</span>
      <span class="path" id="dir"></span>
      <button id="choose" type="button">Alterar…</button>
      <button id="default-dir" type="button" hidden>Usar a pasta padrão</button>
    </div>
    <label><input id="ask" type="checkbox"> Perguntar onde salvar cada arquivo</label>
  </section>

  <input id="q" type="search" placeholder="Buscar nos downloads" autocomplete="off">
  <div id="status" role="status" aria-live="polite"></div>
  <div id="list"></div>
</main>
<script>
(() => {
  const TOKEN = "__KITE_TOKEN__";
  const $ = (id) => document.getElementById(id);
  const state = { items: [], settings: null, query: "" };

  // Monta DOM só com texto e propriedades: nada vindo do banco vira HTML.
  function h(tag, props, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(props || {})) {
      if (key === "class") node.className = value;
      else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
      else node[key] = value;
    }
    for (const child of children.flat()) if (child != null) node.append(child);
    return node;
  }

  const say = (message, isError) => { $("status").textContent = message || ""; $("status").className = isError ? "error" : ""; };

  function bytes(n) {
    if (n == null) return "";
    const units = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
    return (i === 0 ? n.toFixed(0) : n.toFixed(n >= 100 ? 0 : 1)).replace(".", ",") + " " + units[i];
  }
  function duration(seconds) {
    if (seconds == null) return "";
    if (seconds < 60) return seconds + " s";
    if (seconds < 3600) return Math.ceil(seconds / 60) + " min";
    return Math.floor(seconds / 3600) + " h " + Math.ceil((seconds % 3600) / 60) + " min";
  }
  const when = (ms) => new Date(ms).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" });

  async function api(path, options) {
    const response = await fetch("/downloads/api/" + path, { cache: "no-store", ...options });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(data.error || "HTTP " + response.status);
    return data;
  }
  const act = async (path, body) => {
    try { await api(path, { method: "POST", headers: { "content-type": "application/json", "x-kite-token": TOKEN }, body: JSON.stringify(body || {}) }); say(""); }
    catch (error) { say(error.message, true); }
    await refresh();
  };

  function subline(d) {
    switch (d.state) {
      case "in_progress": case "inprogress": {
        const parts = [d.total ? bytes(d.received) + " de " + bytes(d.total) : bytes(d.received)];
        if (d.speed > 0) parts.push(bytes(d.speed) + "/s");
        if (d.eta_secs != null) parts.push(duration(d.eta_secs) + " restantes");
        return parts.join(" · ");
      }
      case "paused": return "Pausado · " + (d.total ? bytes(d.received) + " de " + bytes(d.total) : bytes(d.received));
      case "completed": return "Concluído · " + bytes(d.total || d.received);
      case "cancelled": return "Cancelado";
      default: return d.error || "Falhou";
    }
  }

  function row(d) {
    const live = d.state === "inprogress" || d.state === "paused";
    const fraction = d.total ? Math.min(1, d.received / d.total) : null;
    const buttons = [];
    if (d.state === "inprogress") buttons.push(h("button", { type: "button", textContent: "Pausar", onclick: () => act("pause", { id: d.id }) }));
    if (d.state === "paused") buttons.push(h("button", { type: "button", textContent: "Retomar", onclick: () => act("resume", { id: d.id }) }));
    if (live) buttons.push(h("button", { type: "button", class: "danger", textContent: "Cancelar", onclick: () => act("cancel", { id: d.id }) }));
    if (d.state === "completed") buttons.push(h("button", { type: "button", textContent: "Abrir", onclick: () => act("open", { id: d.id }) }));
    if (d.state === "completed" || d.state === "failed" || d.state === "cancelled") buttons.push(h("button", { type: "button", textContent: "Mostrar na pasta", onclick: () => act("reveal", { id: d.id }) }));
    if (!live) buttons.push(h("button", { type: "button", textContent: "Remover da lista", onclick: () => act("remove", { id: d.id }) }));
    return h("li", { class: live ? "" : "done", title: d.url },
      h("div", { class: "top" },
        h("span", { class: "name", textContent: d.file_name }),
        h("span", { class: "time", textContent: when(d.started_at) })),
      live ? h("div", { class: "bar" + (fraction == null ? " indeterminate" : "") }, h("i", { style: "width:" + (fraction == null ? 35 : Math.round(fraction * 100)) + "%" })) : null,
      h("div", { class: "sub" + (d.state === "failed" ? " error" : ""), textContent: subline(d) }),
      h("div", { class: "actions" }, buttons));
  }

  function render() {
    const q = state.query.toLowerCase();
    const items = state.items.filter((d) => !q || (d.file_name + " " + d.url).toLowerCase().includes(q));
    const list = $("list");
    list.replaceChildren();
    if (items.length === 0) {
      list.append(h("p", { class: "empty", textContent: q ? "Nenhum resultado." : "Nenhum download ainda." }));
    } else {
      list.append(h("ul", {}, items.map(row)));
    }
    if (state.settings) {
      $("dir").textContent = state.settings.dir;
      $("dir").title = state.settings.dir;
      $("ask").checked = state.settings.ask;
      $("default-dir").hidden = !state.settings.custom;
    }
  }

  let timer;
  async function refresh() {
    try {
      const data = await api("list");
      state.items = data.items;
      state.settings = data.settings;
      render();
    } catch { say("Não consegui carregar os downloads.", true); }
    clearTimeout(timer);
    const busy = state.items.some((d) => d.state === "inprogress" || d.state === "paused");
    timer = setTimeout(refresh, busy ? 1000 : 4000);
  }

  $("q").addEventListener("input", (e) => { state.query = e.target.value.trim(); render(); });
  $("clear").addEventListener("click", () => act("clear_finished"));
  $("choose").addEventListener("click", async () => {
    try { const settings = await api("choose_folder", { method: "POST", headers: { "x-kite-token": TOKEN } }); state.settings = settings; render(); say(""); }
    catch (error) { say(error.message, true); }
  });
  $("default-dir").addEventListener("click", () => act("set_settings", { dir: null, ask: $("ask").checked }));
  $("ask").addEventListener("change", (e) => act("set_settings", { dir: state.settings && state.settings.custom ? state.settings.dir : null, ask: e.target.checked }));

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
        assert!(!page.contains("__KITE_BASE_CSS__"));
        assert!(page.contains("@font-face"), "usa a fonte compartilhada");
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
    fn writes_only_go_through_post_with_the_token_header() {
        let page = html("t");
        assert_eq!(
            page.matches("fetch(").count(),
            1,
            "uma só porta para a rede"
        );
        assert_eq!(
            page.matches("x-kite-token").count(),
            2,
            "ações e escolha de pasta"
        );
        assert!(page.contains("method: \"POST\""));
    }

    #[test]
    fn the_page_offers_the_expected_controls() {
        let page = html("t");
        for id in [
            "id=\"clear\"",
            "id=\"choose\"",
            "id=\"ask\"",
            "id=\"q\"",
            "id=\"list\"",
        ] {
            assert!(page.contains(id), "falta {id}");
        }
    }

    #[test]
    fn state_names_match_what_the_api_serializes() {
        // `DownloadState` serializa em minúsculas sem separador (`inprogress`).
        let json =
            serde_json::to_string(&crate::downloads::model::DownloadState::InProgress).unwrap();
        assert_eq!(json, "\"inprogress\"");
        let page = html("t");
        assert!(
            page.contains("\"inprogress\"")
                && page.contains("\"completed\"")
                && page.contains("\"paused\"")
        );
    }
}
