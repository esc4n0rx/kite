//! Página própria de erro de navegação (offline, DNS, certificado...), no estilo do Kite.
//!
//! Lógica pura (sem plataforma): o WebView2 informa um código e aqui viram texto e HTML.

/// Tipos de falha que o usuário precisa entender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// O nome do site não existe ou o DNS não respondeu.
    HostNotFound,
    /// Sem rede ou servidor inalcançável.
    Offline,
    /// O servidor demorou demais.
    Timeout,
    /// Problema no certificado HTTPS.
    Certificate,
    /// Conexão caiu no meio do caminho.
    ConnectionLost,
    /// O usuário cancelou ou navegou para outro lugar: não mostra página.
    Canceled,
    /// O servidor respondeu 401/403/429: o site recusou o pedido.
    Refused,
    /// O servidor respondeu 404/410.
    NotFound,
    /// O servidor respondeu 5xx.
    ServerError,
    Other,
}

impl ErrorKind {
    /// Converte o `COREWEBVIEW2_WEB_ERROR_STATUS` (valores fixos da API do WebView2).
    pub fn from_webview2(code: i32) -> Self {
        match code {
            1..=5 => Self::Certificate,
            6 | 12 => Self::Offline,
            7 => Self::Timeout,
            9..=11 => Self::ConnectionLost,
            13 => Self::HostNotFound,
            14 => Self::Canceled,
            _ => Self::Other,
        }
    }

    /// Erro HTTP (`>= 400`) que o WebView2 reporta como falha de navegação (código 0), em geral
    /// porque o servidor não mandou corpo. Sem isso o usuário veria "algo deu errado" para um
    /// 403 ou 404 que, na verdade, tem explicação.
    pub fn from_http(status: i32) -> Option<Self> {
        match status {
            401 | 403 | 429 => Some(Self::Refused),
            404 | 410 => Some(Self::NotFound),
            500..=599 => Some(Self::ServerError),
            _ => None,
        }
    }

    /// Título e explicação curtos, em português.
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::HostNotFound => (
                "Não encontramos esse site",
                "Confira se o endereço está certo e tente de novo.",
            ),
            Self::Offline => (
                "Sem conexão com o site",
                "Verifique sua internet ou se o site está fora do ar.",
            ),
            Self::Timeout => (
                "O site demorou para responder",
                "Tente recarregar a página em instantes.",
            ),
            Self::Certificate => (
                "Conexão não segura",
                "O certificado deste site é inválido, então bloqueamos o acesso.",
            ),
            Self::ConnectionLost => ("A conexão foi interrompida", "Tente recarregar a página."),
            Self::Canceled => ("Carregamento cancelado", ""),
            Self::Refused => (
                "O site recusou o acesso",
                "O servidor bloqueou este pedido. Alguns sites barram certos navegadores, redes ou bloqueadores.",
            ),
            Self::NotFound => (
                "Página não encontrada",
                "O endereço não existe neste site ou foi removido.",
            ),
            Self::ServerError => (
                "O site está com problemas",
                "O servidor falhou ao responder. Tente de novo em instantes.",
            ),
            Self::Other => (
                "Não foi possível abrir a página",
                "Algo deu errado ao carregar. Tente de novo.",
            ),
        }
    }
}

/// Escapa texto para HTML (o endereço digitado vai dentro da página).
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// HTML completo da página de erro. Sem JavaScript; claro/escuro pelo sistema.
pub fn html(kind: ErrorKind, url: &str) -> String {
    let (title, detail) = kind.text();
    let url = escape(url);
    format!(
        r#"<!doctype html>
<html lang="pt-BR"><head><meta charset="utf-8"><title>{title}</title>
<style>
@font-face{{font-family:"Inter Variable";font-style:normal;font-display:swap;font-weight:100 900;src:url("http://kite.localhost/assets/inter.woff2") format("woff2")}}
:root{{color-scheme:dark light;--bg:#1a1a1c;--fg:rgba(255,255,255,.92);--fg2:rgba(235,235,245,.6);--ctl:rgba(118,118,128,.24)}}
@media (prefers-color-scheme:light){{:root{{--bg:#f5f5f7;--fg:rgba(0,0,0,.88);--fg2:rgba(60,60,67,.65);--ctl:rgba(118,118,128,.12)}}}}
html,body{{height:100%;margin:0}}
body{{display:flex;align-items:center;justify-content:center;background:var(--bg);color:var(--fg);
font:13px/1.5 "Inter Variable","Segoe UI Variable",system-ui,sans-serif;-webkit-font-smoothing:antialiased}}
main{{max-width:28rem;padding:2rem;text-align:center}}
h1{{font-size:20px;font-weight:600;margin:0 0 .5rem}}
p{{color:var(--fg2);margin:0 0 1rem}}
code{{display:inline-block;max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;
background:var(--ctl);border-radius:10px;padding:.25rem .75rem;font:inherit;color:var(--fg2)}}
</style></head><body><main><h1>{title}</h1><p>{detail}</p><code>{url}</code></main></body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_webview2_codes() {
        assert_eq!(ErrorKind::from_webview2(13), ErrorKind::HostNotFound);
        assert_eq!(ErrorKind::from_webview2(2), ErrorKind::Certificate);
        assert_eq!(ErrorKind::from_webview2(12), ErrorKind::Offline);
        assert_eq!(ErrorKind::from_webview2(14), ErrorKind::Canceled);
        assert_eq!(ErrorKind::from_webview2(999), ErrorKind::Other);
    }

    #[test]
    fn http_errors_get_their_own_explanation() {
        assert_eq!(ErrorKind::from_http(403), Some(ErrorKind::Refused));
        assert_eq!(ErrorKind::from_http(401), Some(ErrorKind::Refused));
        assert_eq!(ErrorKind::from_http(404), Some(ErrorKind::NotFound));
        assert_eq!(ErrorKind::from_http(503), Some(ErrorKind::ServerError));
        assert_eq!(ErrorKind::from_http(200), None);
        assert_eq!(ErrorKind::from_http(0), None);
        assert_ne!(ErrorKind::Refused.text().0, ErrorKind::Other.text().0);
    }

    #[test]
    fn page_escapes_the_address() {
        let page = html(ErrorKind::Other, "https://a.com/<script>alert(1)</script>");
        assert!(!page.contains("<script>alert"));
        assert!(page.contains("&lt;script&gt;"));
    }
}
