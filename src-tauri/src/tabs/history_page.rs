//! Página de histórico (`kite://history`): agrupada por dia, com busca, filtros, seleção,
//! remoção e limpeza.
//!
//! O HTML é estático (o único valor dinâmico é o token de escrita); os dados chegam por `fetch`
//! à API em [`super::history_api`] e entram na página só por `textContent`/propriedades do DOM,
//! nunca por `innerHTML`, então títulos e URLs maliciosos não executam nada.

/// Onde o token entra no HTML.
const TOKEN_PLACEHOLDER: &str = "__KITE_TOKEN__";

/// A página, com o token de escrita embutido.
pub fn html(token: &str) -> String {
    super::internal_style::apply(&PAGE.replace(TOKEN_PLACEHOLDER, token))
}

const PAGE: &str = r####"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Histórico</title>
<style>
  /*__KITE_BASE_CSS__*/
  main { max-width: 820px; margin: 0 auto; padding: 28px 20px 80px; }
  header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px; }
  h1 { font-size: 20px; font-weight: 600; margin: 0; }
  h2 { font-size: 12px; font-weight: 600; color: var(--fg2); margin: 22px 0 6px; padding: 0 10px; }
  button { border: 0; background: var(--chip); border-radius: 8px; padding: 6px 12px; cursor: pointer; }
  button:hover { background: var(--hover); }
  button.primary { background: var(--accent); color: var(--on-accent); }
  button.danger { color: var(--danger); }
  button:disabled { opacity: .5; cursor: default; }
  .bar { display: flex; gap: 8px; margin-bottom: 10px; }
  input[type=search], select { height: 34px; border-radius: 8px; border: 1px solid var(--line); padding: 0 12px; outline: none; }
  input[type=search] { background: transparent; }
  input[type=search] { flex: 1; min-width: 0; }
  input[type=search]:focus, select:focus { border-color: var(--fg2); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 8px; }
  .chip { border-radius: 999px; padding: 4px 12px; }
  .chip[aria-pressed=true] { background: var(--accent); color: var(--on-accent); }
  .banner { display: flex; align-items: center; gap: 8px; padding: 6px 10px; margin: 6px 0; border-radius: 8px; background: var(--chip); }
  .banner .grow { flex: 1; }
  .summary { color: var(--fg3); font-size: 12px; padding: 0 10px; margin-top: 6px; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; align-items: center; gap: 8px; border-radius: 8px; padding-left: 6px; }
  li:hover { background: var(--hover); }
  li input[type=checkbox] { margin: 0 4px 0 2px; accent-color: var(--accent); }
  li a { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: 10px; padding: 7px 4px; color: inherit; text-decoration: none; }
  .t { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 55%; }
  .u { color: var(--fg2); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .site { color: var(--fg2); font-size: 12px; background: none; padding: 2px 6px; border-radius: 6px; }
  .site:hover { background: var(--chip); color: var(--fg); }
  .meta { color: var(--fg2); font-size: 12px; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .x { opacity: 0; background: none; padding: 4px 8px; color: var(--fg2); }
  li:hover .x { opacity: 1; }
  .empty { color: var(--fg2); padding: 24px 10px; }
  #more { display: block; margin: 16px auto 0; }
  #clear-panel { margin: 0 0 14px; padding: 14px; border: 1px solid var(--line); border-radius: 12px; }
  #clear-panel label { display: block; padding: 3px 0; }
  #clear-panel .row { display: flex; gap: 8px; align-items: center; margin-top: 10px; }
  #clear-msg { color: var(--fg2); }
  [hidden] { display: none !important; }
</style>
</head>
<body>
<main>
  <header>
    <h1>Histórico</h1>
    <button id="clear-toggle" type="button">Limpar dados…</button>
  </header>

  <section id="clear-panel" hidden aria-label="Limpar dados de navegação">
    <strong>Apagar histórico de</strong>
    <label><input type="radio" name="clear" value="hour"> Última hora</label>
    <label><input type="radio" name="clear" value="today"> Hoje</label>
    <label><input type="radio" name="clear" value="7d"> Últimos 7 dias</label>
    <label><input type="radio" name="clear" value="all" checked> Todo o período</label>
    <div class="row">
      <button id="clear-go" class="danger" type="button">Apagar</button>
      <button id="clear-cancel" type="button">Cancelar</button>
      <span id="clear-msg" role="status"></span>
    </div>
  </section>

  <div class="bar">
    <input id="q" type="search" placeholder="Buscar no histórico" autocomplete="off" autofocus>
    <select id="sort" aria-label="Ordenar">
      <option value="recent">Mais recentes</option>
      <option value="visits">Mais visitados</option>
    </select>
  </div>
  <div class="chips" id="periods" role="group" aria-label="Período"></div>
  <div class="banner" id="site-banner" hidden>
    <span class="grow">Só do site <strong id="site-name"></strong></span>
    <button id="site-clear" type="button">Mostrar todos</button>
  </div>
  <div class="banner" id="selection-bar" hidden>
    <span class="grow" id="selection-count"></span>
    <button id="selection-delete" class="danger" type="button">Remover selecionados</button>
    <button id="selection-cancel" type="button">Cancelar</button>
  </div>

  <div class="summary" id="summary" aria-live="polite"></div>
  <div id="list"></div>
  <button id="more" type="button" hidden>Carregar mais</button>
</main>
<script>
(() => {
  const TOKEN = "__KITE_TOKEN__";
  const DAY = 864e5, PAGE = 100;
  const PERIODS = [["all", "Tudo"], ["today", "Hoje"], ["yesterday", "Ontem"], ["7d", "7 dias"], ["30d", "30 dias"]];

  const $ = (id) => document.getElementById(id);
  const state = { q: "", period: "all", sort: "recent", host: "", items: [], total: 0, selected: new Set(), seq: 0 };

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

  const startOfDay = (ms) => { const d = new Date(ms); d.setHours(0, 0, 0, 0); return d.getTime(); };
  const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);

  function range(period) {
    const t0 = startOfDay(Date.now());
    switch (period) {
      case "today": return { since: t0 };
      case "yesterday": return { since: t0 - DAY, until: t0 };
      case "7d": return { since: t0 - 6 * DAY };
      case "30d": return { since: t0 - 29 * DAY };
      default: return {};
    }
  }

  function dayLabel(ms) {
    const diff = Math.round((startOfDay(Date.now()) - startOfDay(ms)) / DAY);
    if (diff === 0) return "Hoje";
    if (diff === 1) return "Ontem";
    const date = new Date(ms);
    if (diff < 7) return cap(date.toLocaleDateString("pt-BR", { weekday: "long", day: "numeric", month: "long" }));
    return cap(date.toLocaleDateString("pt-BR", { weekday: "long", day: "numeric", month: "long", year: "numeric" }));
  }

  const hhmm = (ms) => new Date(ms).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });

  async function api(path, options) {
    const response = await fetch("/history/api/" + path, { cache: "no-store", ...options });
    if (!response.ok) throw new Error("HTTP " + response.status);
    return response.json();
  }

  const write = (path, body) => api(path, {
    method: "POST",
    headers: { "content-type": "application/json", "x-kite-token": TOKEN },
    body: JSON.stringify(body),
  });

  async function load(reset) {
    const seq = ++state.seq;
    if (reset) { state.items = []; }
    const params = new URLSearchParams({ sort: state.sort, limit: String(PAGE), offset: String(state.items.length) });
    if (state.q) params.set("q", state.q);
    if (state.host) params.set("host", state.host);
    const { since, until } = range(state.period);
    if (since != null) params.set("since", String(since));
    if (until != null) params.set("until", String(until));
    let data;
    try { data = await api("list?" + params); } catch { $("summary").textContent = "Não consegui carregar o histórico."; return; }
    if (seq !== state.seq) return; // chegou uma busca mais nova
    state.items = state.items.concat(data.items);
    state.total = data.total;
    render();
  }

  function row(entry) {
    const checked = state.selected.has(entry.url);
    const safe = /^https?:\/\//i.test(entry.url);
    return h("li", {},
      h("input", { type: "checkbox", checked, ariaLabel: "Selecionar", onchange: (e) => {
        e.target.checked ? state.selected.add(entry.url) : state.selected.delete(entry.url);
        renderSelection();
      } }),
      h("a", safe ? { href: entry.url } : {},
        h("span", { class: "t", textContent: entry.title || entry.url }),
        h("span", { class: "u", textContent: entry.url })),
      h("button", { class: "site", type: "button", title: "Só deste site", textContent: entry.host,
        onclick: () => { state.host = entry.host; syncFilters(); load(true); } }),
      h("span", { class: "meta", textContent: entry.visit_count > 1 ? entry.visit_count + " visitas" : "" }),
      h("span", { class: "meta", textContent: hhmm(entry.last_visit) }),
      h("button", { class: "x", type: "button", title: "Remover do histórico", ariaLabel: "Remover", textContent: "✕",
        onclick: async () => { await write("delete", { urls: [entry.url] }); state.selected.delete(entry.url); load(true); } }));
  }

  function render() {
    const list = $("list");
    list.replaceChildren();
    $("summary").textContent = state.total === 0 ? "" : state.total + (state.total === 1 ? " página" : " páginas");
    if (state.items.length === 0) {
      list.append(h("p", { class: "empty", textContent: state.q || state.host || state.period !== "all" ? "Nenhum resultado." : "Nada no histórico ainda." }));
    } else if (state.sort === "visits") {
      list.append(h("ul", {}, state.items.map(row)));
    } else {
      let group = null, ul = null;
      for (const entry of state.items) {
        const label = dayLabel(entry.last_visit);
        if (label !== group) {
          group = label;
          ul = h("ul", {});
          list.append(h("h2", { textContent: label }), ul);
        }
        ul.append(row(entry));
      }
    }
    $("more").hidden = state.items.length >= state.total;
    renderSelection();
  }

  function renderSelection() {
    const n = state.selected.size;
    $("selection-bar").hidden = n === 0;
    $("selection-count").textContent = n === 1 ? "1 selecionada" : n + " selecionadas";
  }

  function syncFilters() {
    for (const chip of $("periods").children) chip.setAttribute("aria-pressed", String(chip.dataset.period === state.period));
    $("site-banner").hidden = !state.host;
    $("site-name").textContent = state.host;
  }

  // Controles
  for (const [value, label] of PERIODS) {
    $("periods").append(h("button", { class: "chip", type: "button", textContent: label, onclick: () => {
      state.period = value; syncFilters(); load(true);
    } }));
    $("periods").lastChild.dataset.period = value;
  }
  let timer;
  $("q").addEventListener("input", (e) => { clearTimeout(timer); timer = setTimeout(() => { state.q = e.target.value.trim(); load(true); }, 200); });
  $("q").addEventListener("keydown", (e) => { if (e.key === "Escape") { e.target.value = ""; state.q = ""; load(true); } });
  $("sort").addEventListener("change", (e) => { state.sort = e.target.value; load(true); });
  $("site-clear").addEventListener("click", () => { state.host = ""; syncFilters(); load(true); });
  $("more").addEventListener("click", () => load(false));
  $("selection-cancel").addEventListener("click", () => { state.selected.clear(); render(); });
  $("selection-delete").addEventListener("click", async () => {
    await write("delete", { urls: [...state.selected] });
    state.selected.clear();
    load(true);
  });

  // Limpar dados: dois cliques (o segundo confirma), sem diálogos do sistema.
  let armed = false;
  const resetClear = () => { armed = false; $("clear-go").textContent = "Apagar"; $("clear-msg").textContent = ""; };
  $("clear-toggle").addEventListener("click", () => { $("clear-panel").hidden = !$("clear-panel").hidden; resetClear(); });
  $("clear-cancel").addEventListener("click", () => { $("clear-panel").hidden = true; resetClear(); });
  document.querySelectorAll("input[name=clear]").forEach((r) => r.addEventListener("change", resetClear));
  $("clear-go").addEventListener("click", async () => {
    if (!armed) { armed = true; $("clear-go").textContent = "Confirmar: apagar"; return; }
    const choice = document.querySelector("input[name=clear]:checked").value;
    const now = Date.now();
    const body = { hour: { since: now - 3600e3 }, today: { since: startOfDay(now) }, "7d": { since: startOfDay(now) - 6 * DAY }, all: { all: true } }[choice];
    try {
      const { removed } = await write("clear", body);
      $("clear-go").textContent = "Apagar"; armed = false;
      $("clear-msg").textContent = removed + (removed === 1 ? " item apagado." : " itens apagados.");
      state.selected.clear();
      load(true);
    } catch { $("clear-msg").textContent = "Não consegui apagar."; }
  });

  syncFilters();
  load(true);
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
    fn data_never_goes_through_inner_html() {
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
        // Leitura (`list`) é a única chamada sem método explícito.
        assert_eq!(page.matches("api(\"list?").count(), 1);
    }

    #[test]
    fn the_page_offers_the_expected_controls() {
        let page = html("t");
        for id in [
            "id=\"q\"",
            "id=\"sort\"",
            "id=\"periods\"",
            "id=\"clear-panel\"",
            "id=\"selection-bar\"",
            "id=\"more\"",
        ] {
            assert!(page.contains(id), "falta {id}");
        }
    }
}
