//! Estilo e fonte comuns às páginas internas (`kite://`): mesma Inter e mesmos tokens de cor do
//! app (`src/app.css`), claro/escuro pelo sistema.
//!
//! As páginas são servidas pelo protocolo interno e não enxergam os arquivos do frontend, então a
//! fonte (Inter variável, subconjunto latino, licença OFL) vai embutida no binário e sai por
//! [`FONT_PATH`]. A resposta traz `Access-Control-Allow-Origin` para a página de erro (que é
//! `about:blank`, outra origem) poder usá-la também.

use tauri::http::{Response, header::CONTENT_TYPE};

/// Caminho da fonte no protocolo interno.
pub const FONT_PATH: &str = "/assets/inter.woff2";

static FONT: &[u8] = include_bytes!("../../assets/inter-latin.woff2");

/// Onde o CSS base entra nas páginas.
pub const PLACEHOLDER: &str = "/*__KITE_BASE_CSS__*/";

/// Fonte, variáveis de cor (iguais às do app), tipografia e controles nativos. `select` e
/// `option` com fundo explícito: com fundo transparente o Windows desenha o popup em branco.
pub const BASE_CSS: &str = r#"
@font-face { font-family: "Inter Variable"; font-style: normal; font-display: swap; font-weight: 100 900;
  src: url("/assets/inter.woff2") format("woff2"); }
:root { color-scheme: dark light;
  --bg: #1a1a1c; --fg: rgb(255 255 255 / .92); --fg2: rgb(235 235 245 / .6); --fg3: rgb(235 235 245 / .3);
  --line: rgb(84 84 88 / .45); --chip: rgb(118 118 128 / .24); --hover: rgb(118 118 128 / .36);
  --accent: #f5f5f7; --on-accent: #1a1a1c; --danger: #ff453a; }
@media (prefers-color-scheme: light) { :root {
  --bg: #f5f5f7; --fg: rgb(0 0 0 / .88); --fg2: rgb(60 60 67 / .65); --fg3: rgb(60 60 67 / .35);
  --line: rgb(60 60 67 / .2); --chip: rgb(118 118 128 / .12); --hover: rgb(118 118 128 / .2);
  --accent: #1d1d1f; --on-accent: #fff; --danger: #d70015; } }
* { box-sizing: border-box; }
html { font-feature-settings: "cv11", "ss01"; -webkit-font-smoothing: antialiased; }
body { margin: 0; background: var(--bg); color: var(--fg);
  font: 400 13px/1.4 "Inter Variable", "Segoe UI Variable", system-ui, sans-serif; }
button, input, select, textarea { font: inherit; color: inherit; }
select, select option { background-color: var(--bg); color: var(--fg); }
"#;

/// Troca o marcador pelo CSS base.
pub fn apply(page: &str) -> String {
    page.replace(PLACEHOLDER, BASE_CSS)
}

/// A fonte, com cache longo (muda só com o binário).
pub fn font_response() -> Response<Vec<u8>> {
    Response::builder()
        .status(200)
        .header(CONTENT_TYPE, "font/woff2")
        .header("Cache-Control", "public, max-age=31536000, immutable")
        .header("Access-Control-Allow-Origin", "*")
        .body(FONT.to_vec())
        .expect("resposta válida")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_is_a_real_woff2() {
        assert_eq!(&FONT[..4], b"wOF2");
        assert!(FONT.len() > 10_000);
    }

    #[test]
    fn the_font_response_is_cacheable_and_cross_origin_readable() {
        let response = font_response();
        assert_eq!(response.headers()["content-type"], "font/woff2");
        assert_eq!(response.headers()["access-control-allow-origin"], "*");
        assert_eq!(response.body().len(), FONT.len());
    }

    #[test]
    fn base_css_matches_the_app_tokens_and_fixes_native_selects() {
        for needle in [
            "\"Inter Variable\"",
            "--bg: #1a1a1c",
            "--bg: #f5f5f7",
            "select option { background-color: var(--bg)",
        ] {
            assert!(BASE_CSS.contains(needle), "falta {needle}");
        }
        assert!(!BASE_CSS.contains("transparent"));
    }

    /// Select com fundo transparente faz o Windows desenhar o popup em branco no tema escuro.
    #[test]
    fn no_internal_page_makes_a_select_transparent() {
        let pages = [
            super::super::history_page::html("t"),
            super::super::bookmarks_page::html("t"),
        ];
        for page in pages {
            let css = &page[page.find("<style>").unwrap()..page.find("</style>").unwrap()];
            for line in css.lines().filter(|l| l.contains("select")) {
                assert!(!line.contains("transparent"), "select transparente: {line}");
            }
        }
    }

    #[test]
    fn every_internal_page_uses_the_shared_base_and_allows_the_font() {
        let pages = [
            super::super::history_page::html("t"),
            super::super::bookmarks_page::html("t"),
            apply(super::super::newtab::PAGE),
        ];
        for page in pages {
            assert!(!page.contains(PLACEHOLDER));
            assert!(page.contains("@font-face"));
            assert!(
                !page.contains("system-ui, \"Segoe UI\", sans-serif"),
                "fonte fora do padrão"
            );
        }
        for csp in [
            super::super::newtab::STATIC_CSP,
            super::super::newtab::API_CSP,
        ] {
            assert!(csp.contains("font-src 'self'"), "{csp}");
        }
    }

    #[test]
    fn apply_replaces_the_placeholder() {
        let page = apply("<style>/*__KITE_BASE_CSS__*/ a{}</style>");
        assert!(!page.contains(PLACEHOLDER));
        assert!(page.contains("@font-face"));
    }
}
