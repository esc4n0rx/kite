//! Página de nova aba **privada** (`kite://localhost/private`). HTML e CSS estáticos, sem script e
//! sem rede: a máscara se desenha, os cartões entram em sequência e tudo respeita
//! `prefers-reduced-motion`. O texto diz o que o modo privado faz e, com a mesma clareza, o que
//! ele não faz.

use tauri::Url;

use super::INTERNAL_SCHEME;

/// Endereço da página (no Windows o Tauri o traduz para `http://kite.localhost/private`).
pub fn url() -> Url {
    format!("{INTERNAL_SCHEME}://localhost/private")
        .parse()
        .expect("URL fixa válida")
}

/// A página, com o CSS base das páginas internas.
pub fn html() -> String {
    super::internal_style::apply(PAGE)
}

const PAGE: &str = r####"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Navegação privada</title>
<style>
  /*__KITE_BASE_CSS__*/
  :root { --private: #b794f6; --private-soft: rgb(183 148 246 / .14); --private-line: rgb(183 148 246 / .35); }
  @media (prefers-color-scheme: light) { :root { --private: #7c4dcc; --private-soft: rgb(124 77 204 / .10); --private-line: rgb(124 77 204 / .32); } }
  html, body { height: 100%; margin: 0; }
  body { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px;
    user-select: none; text-align: center; padding: 24px; box-sizing: border-box;
    background: radial-gradient(ellipse 70% 55% at 50% 38%, var(--private-soft), transparent 70%), var(--bg);
    animation: fade .5s ease-out both; }

  /* Medalhão: anel que "respira" e um brilho que acende depois que a máscara termina de ser traçada. */
  .badge { position: relative; width: 112px; height: 112px; display: grid; place-items: center; margin-bottom: 10px;
    border-radius: 50%; border: 1px solid var(--private-line); background: var(--private-soft);
    animation: pop .65s cubic-bezier(.2, 1.4, .4, 1) both, glow 3.2s ease-in-out 1.2s infinite; }
  .badge::before { content: ""; position: absolute; inset: -14px; border-radius: 50%; border: 1px solid var(--private-line);
    opacity: 0; animation: ring 3.2s ease-out 1.2s infinite; }
  svg { width: 58px; height: 58px; fill: none; stroke: var(--private); stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  svg path { stroke-dasharray: 80; stroke-dashoffset: 80; animation: draw 1s ease-out .25s forwards; }
  svg path:nth-child(2) { stroke-dasharray: 130; stroke-dashoffset: 130; animation-duration: 1.2s; fill: var(--private-soft); fill-opacity: 0; animation-name: draw, fill; animation-delay: .25s, 1s; animation-fill-mode: forwards; }

  h1 { font-size: 26px; font-weight: 600; margin: 0; letter-spacing: -.01em; animation: rise .5s ease-out .35s both; }
  .lead { color: var(--fg2); max-width: 460px; line-height: 1.5; margin: 0; animation: rise .5s ease-out .45s both; }

  .cards { display: flex; gap: 12px; margin-top: 22px; flex-wrap: wrap; justify-content: center; }
  .card { width: 250px; text-align: left; border: 1px solid var(--line); border-radius: 14px; padding: 14px 16px; background: var(--chip); }
  .card:nth-child(1) { animation: rise .5s ease-out .6s both; }
  .card:nth-child(2) { animation: rise .5s ease-out .72s both; }
  .card h2 { font-size: 12px; font-weight: 600; margin: 0 0 8px; color: var(--private); }
  .card ul { margin: 0; padding: 0; list-style: none; color: var(--fg2); font-size: 12.5px; line-height: 1.55; }
  .card li { padding-left: 16px; position: relative; }
  .card li::before { content: ""; position: absolute; left: 3px; top: .62em; width: 5px; height: 5px; border-radius: 50%; background: var(--private); opacity: .8; }
  .card.warn li::before { background: var(--fg3); }

  .hint { margin-top: 20px; color: var(--fg3); font-size: 12px; animation: rise .5s ease-out .9s both; }
  kbd { font: inherit; padding: 1px 6px; border: 1px solid var(--line); border-radius: 5px; margin: 0 2px; color: var(--fg2); }

  @keyframes fade { from { opacity: 0 } to { opacity: 1 } }
  @keyframes pop { from { opacity: 0; transform: scale(.55) } to { opacity: 1; transform: scale(1) } }
  @keyframes draw { to { stroke-dashoffset: 0 } }
  @keyframes fill { to { fill-opacity: 1 } }
  @keyframes rise { from { opacity: 0; transform: translateY(10px) } to { opacity: 1; transform: none } }
  @keyframes glow { 0%, 100% { box-shadow: 0 0 0 0 transparent } 50% { box-shadow: 0 0 34px 2px var(--private-soft) } }
  @keyframes ring { 0% { opacity: .7; transform: scale(.92) } 100% { opacity: 0; transform: scale(1.18) } }
  @media (prefers-reduced-motion: reduce) {
    *, *::before, *::after { animation: none !important; }
    svg path { stroke-dashoffset: 0 !important; }
    svg path:nth-child(2) { fill-opacity: 1 !important; }
  }
</style>
</head>
<body>
  <div class="badge" aria-hidden="true">
    <svg viewBox="0 0 24 24"><path d="M18 11c-1.5 0-2.5.5-3 2"/><path d="M4 6a2 2 0 0 0-2 2v4a5 5 0 0 0 5 5 8 8 0 0 1 5 2 8 8 0 0 1 5-2 5 5 0 0 0 5-5V8a2 2 0 0 0-2-2h-3a8 8 0 0 0-5 2 8 8 0 0 0-5-2z"/><path d="M6 11c1.5 0 2.5.5 3 2"/></svg>
  </div>
  <h1>Navegação privada</h1>
  <p class="lead">Esta aba começa do zero e não deixa rastros neste computador depois que você a fecha.</p>
  <div class="cards">
    <section class="card">
      <h2>O que o Kite não guarda</h2>
      <ul>
        <li>Histórico de páginas visitadas</li>
        <li>Cookies e dados dos sites</li>
        <li>Ícones dos sites</li>
        <li>Permissões (só valem nesta sessão)</li>
      </ul>
    </section>
    <section class="card warn">
      <h2>O que continua visível</h2>
      <ul>
        <li>Os sites que você visita</li>
        <li>Seu provedor de internet</li>
        <li>A rede do trabalho ou da escola</li>
        <li>Downloads e favoritos que você salvar</li>
      </ul>
    </section>
  </div>
  <div class="hint">Nova aba privada: <kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>N</kbd></div>
</body>
</html>
"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_is_static_and_honest() {
        let page = html();
        assert!(!page.contains("__KITE_BASE_CSS__"), "CSS base aplicado");
        assert!(!page.contains("<script"), "sem script");
        assert!(page.contains("prefers-reduced-motion"));
        assert!(page.contains("O que continua visível"));
    }

    #[test]
    fn url_uses_the_internal_scheme() {
        assert_eq!(url().as_str(), "kite://localhost/private");
    }
}
