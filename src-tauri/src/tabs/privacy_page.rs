//! Página de privacidade (`kite://privacy`): bloqueador, HTTPS, sinais de não rastrear, limpar
//! dados ao sair, listas de filtros e permissões concedidas a cada site.
//!
//! HTML estático (o único valor dinâmico é o token de escrita); os dados chegam por `fetch` à API
//! em [`super::privacy_api`] e entram na página só por `textContent`/propriedades do DOM, nunca
//! por `innerHTML`.

const TOKEN_PLACEHOLDER: &str = "__KITE_TOKEN__";

/// A página, com o token de escrita embutido.
pub fn html(token: &str) -> String {
    super::internal_style::apply(&PAGE.replace(TOKEN_PLACEHOLDER, token))
}

const PAGE: &str = r####"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Privacidade</title>
<style>
  /*__KITE_BASE_CSS__*/
  main { max-width: 760px; margin: 0 auto; padding: 28px 20px 80px; }
  h1 { font-size: 20px; font-weight: 600; margin: 0 0 16px; }
  h2 { font-size: 12px; font-weight: 600; color: var(--fg2); margin: 24px 0 8px; padding: 0 2px; }
  button { border: 0; background: var(--chip); border-radius: 8px; padding: 6px 12px; cursor: pointer; }
  button:hover { background: var(--hover); }
  button.danger { color: var(--danger); }
  button:disabled { opacity: .5; cursor: default; }
  .panel { border: 1px solid var(--line); border-radius: 12px; padding: 4px 14px; }
  .opt { display: flex; align-items: flex-start; gap: 10px; padding: 10px 0; }
  .opt + .opt { border-top: 1px solid var(--line); }
  .opt input { accent-color: var(--accent); margin: 3px 0 0; }
  .opt b { font-weight: 500; display: block; }
  .opt span { color: var(--fg2); font-size: 12px; }
  .row { display: flex; align-items: center; gap: 10px; padding: 10px 0; flex-wrap: wrap; }
  .row .grow { flex: 1; min-width: 0; }
  .row .sub { color: var(--fg2); font-size: 12px; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; align-items: center; gap: 10px; padding: 8px 0; }
  li + li { border-top: 1px solid var(--line); }
  li .host { font-weight: 500; flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  li .what { color: var(--fg2); }
  li .yes { color: var(--fg); } li .no { color: var(--danger); }
  #status { color: var(--fg2); min-height: 18px; margin: 10px 2px 0; }
  #status.error { color: var(--danger); }
  .empty { color: var(--fg2); padding: 14px 0; }
</style>
</head>
<body>
<main>
  <h1>Privacidade e segurança</h1>

  <div class="panel" aria-label="Proteções">
    <label class="opt"><input id="adblock" type="checkbox">
      <div><b>Bloquear anúncios e rastreadores</b><span>Usa as listas EasyList e EasyPrivacy. Páginas carregam mais rápido e com menos rastreamento.</span></div></label>
    <label class="opt"><input id="https_upgrade" type="checkbox">
      <div><b>Preferir HTTPS</b><span>Abre a versão segura dos sites; se o site não oferecer, volta para HTTP.</span></div></label>
    <label class="opt"><input id="gpc" type="checkbox">
      <div><b>Enviar “Não rastrear” (Do Not Track e Global Privacy Control)</b><span>Pede aos sites que não vendam nem compartilhem os seus dados.</span></div></label>
    <label class="opt"><input id="clear_on_exit" type="checkbox">
      <div><b>Limpar dados ao sair</b><span>Na próxima abertura, apaga histórico, abas abertas, cookies e dados dos sites. Favoritos e downloads ficam.</span></div></label>
  </div>

  <h2>Listas de filtros</h2>
  <div class="panel">
    <div class="row">
      <div class="grow"><div id="lists-state"></div><div class="sub" id="lists-when"></div></div>
      <button id="update" type="button">Atualizar agora</button>
    </div>
  </div>

  <h2>Permissões dos sites</h2>
  <div class="panel">
    <div id="perms"></div>
    <div class="row"><button id="clear-perms" type="button" class="danger">Esquecer todas</button></div>
  </div>

  <div id="status" role="status" aria-live="polite"></div>
</main>
<script>
(() => {
  const TOKEN = "__KITE_TOKEN__";
  const $ = (id) => document.getElementById(id);
  const FIELDS = ["adblock", "https_upgrade", "gpc", "clear_on_exit"];
  let labels = {};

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

  async function call(path, body) {
    const post = body !== undefined;
    const response = await fetch("/privacy/api/" + path, post
      ? { method: "POST", cache: "no-store", headers: { "content-type": "application/json", "x-kite-token": TOKEN }, body: JSON.stringify(body) }
      : { cache: "no-store" });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(data.error || "HTTP " + response.status);
    return data;
  }

  function render(state) {
    labels = state.permission_labels || {};
    for (const id of FIELDS) $(id).checked = !!state.settings[id];
    $("lists-state").textContent = state.engine_ready ? "Bloqueador ativo" : "Carregando o bloqueador…";
    $("lists-when").textContent = state.lists_updated_at
      ? "Listas atualizadas em " + new Date(state.lists_updated_at).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" })
      : "Usando as listas que vieram com o Kite; atualizam sozinhas a cada semana.";
    const box = $("perms");
    box.replaceChildren();
    if (!state.permissions.length) {
      box.append(h("div", { class: "empty", textContent: "Nenhum site recebeu permissões ainda." }));
    } else {
      box.append(h("ul", null, state.permissions.map((p) => h("li", null,
        h("span", { class: "host", textContent: p.host }),
        h("span", { class: "what", textContent: (labels[p.kind] || p.kind) }),
        h("span", { class: p.allowed ? "yes" : "no", textContent: p.allowed ? "Permitido" : "Bloqueado" }),
        h("button", { type: "button", textContent: "Esquecer", onclick: () => run(() => call("forget_permission", { host: p.host, kind: p.kind })) })))));
    }
    $("clear-perms").disabled = !state.permissions.length;
  }

  async function run(action) {
    try { render(await action()); say(""); } catch (error) { say(error.message, true); }
  }

  for (const id of FIELDS) {
    $(id).addEventListener("change", () => run(() => call("set_settings", Object.fromEntries(FIELDS.map((f) => [f, $(f).checked])))));
  }
  $("update").addEventListener("click", async () => {
    $("update").disabled = true; say("Baixando as listas…");
    await run(() => call("update_lists", {}));
    $("update").disabled = false;
  });
  $("clear-perms").addEventListener("click", () => run(() => call("clear_permissions", {})));

  run(() => call("state"));
})();
</script>
</body>
</html>
"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_embedded_and_base_style_applied() {
        let page = html("abc123");
        assert!(page.contains("const TOKEN = \"abc123\";"));
        assert!(!page.contains(TOKEN_PLACEHOLDER));
        assert!(!page.contains("__KITE_BASE_CSS__"));
        assert!(page.contains("@font-face"));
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
    fn page_has_a_control_for_every_setting() {
        let page = html("t");
        for id in ["adblock", "https_upgrade", "gpc", "clear_on_exit"] {
            assert!(page.contains(&format!("id=\"{id}\"")), "falta {id}");
        }
    }
}
