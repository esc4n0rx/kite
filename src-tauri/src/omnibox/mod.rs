//! Interpretação do que o usuário digita no omnibox (endereço ou busca) e sugestões.
//!
//! Tudo local: nenhuma sugestão consulta servidores de terceiros. Histórico e favoritos entram
//! como fontes de sugestão quando a T05 (persistência) existir.

pub mod engine;
pub mod popup;
pub mod suggest;

use std::net::{Ipv4Addr, Ipv6Addr};

use tauri::Url;

pub use engine::{SearchEngine, SearchEngineState};

/// O que o texto digitado virou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub url: Url,
    /// `true` quando virou uma busca (não era um endereço).
    pub is_search: bool,
}

/// Transforma o texto digitado em uma URL navegável (`http`/`https`/`about:blank`) ou numa
/// busca no mecanismo `engine`.
pub fn resolve_with(input: &str, engine: SearchEngine) -> Option<Resolved> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    match parse_address(text) {
        Some(url) => Some(Resolved {
            url,
            is_search: false,
        }),
        None => Some(Resolved {
            url: engine.search_url(text),
            is_search: true,
        }),
    }
}

/// Atalho com o mecanismo padrão (só os testes precisam).
#[cfg(test)]
fn resolve(input: &str) -> Option<Url> {
    resolve_with(input, SearchEngine::default()).map(|r| r.url)
}

/// `Some` se `text` parece um endereço; `None` se deve virar busca.
pub fn parse_address(text: &str) -> Option<Url> {
    if text.chars().any(char::is_whitespace) {
        return None;
    }
    if text.eq_ignore_ascii_case("about:blank") {
        return Url::parse("about:blank").ok();
    }
    // Com esquema explícito: só http(s) com host; `javascript:`, `data:`, `file:`... viram busca.
    if let Ok(url) = Url::parse(text) {
        if matches!(url.scheme(), "http" | "https") && url.has_host() {
            return Some(url);
        }
        // `localhost:3000` e `exemplo.com:8080` também parseiam, com o host como "esquema".
        if !text.contains("://") && !looks_like_host(text) {
            return None;
        }
    }
    if !looks_like_host(text) {
        return None;
    }
    let scheme = if is_local_host(host_of(text)) {
        "http"
    } else {
        "https"
    };
    Url::parse(&format!("{scheme}://{text}")).ok()
}

/// `exemplo.com/caminho`, `localhost:3000`, `192.168.0.1`, `[::1]:8080` → só o host.
fn host_of(text: &str) -> &str {
    let authority = text.split(['/', '?', '#']).next().unwrap_or(text);
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    authority
        .rsplit_once(':')
        .map_or(authority, |(host, port)| {
            if port.bytes().all(|b| b.is_ascii_digit()) {
                host
            } else {
                authority
            }
        })
}

/// Hosts que quase sempre falam http (servidores de desenvolvimento, rede local).
fn is_local_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.parse::<Ipv4Addr>().is_ok()
        || host.parse::<Ipv6Addr>().is_ok()
}

fn looks_like_host(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let host = host_of(text);
    if host.is_empty() || host.ends_with('.') || host.starts_with('.') || host.contains("..") {
        return false;
    }
    if is_local_host(host) {
        return true;
    }
    // Precisa de ponto e de um TLD alfabético (ou punycode): `3.14` e `v1.2` não são sites.
    let Some((_, tld)) = host.rsplit_once('.') else {
        return false;
    };
    let tld_ok = tld.len() >= 2
        && (tld.starts_with("xn--") || tld.chars().all(|c| c.is_alphabetic()))
        && !host.starts_with(|c: char| !c.is_alphanumeric());
    tld_ok
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || c == '.' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(input: &str) -> String {
        resolve(input).map(|u| u.to_string()).unwrap_or_default()
    }

    #[test]
    fn full_urls_pass_through() {
        assert_eq!(
            resolved("https://example.com/a?b=1"),
            "https://example.com/a?b=1"
        );
        assert_eq!(resolved("http://example.com"), "http://example.com/");
    }

    #[test]
    fn bare_domains_get_https() {
        assert_eq!(resolved("example.com"), "https://example.com/");
        assert_eq!(resolved("example.com/docs"), "https://example.com/docs");
        assert_eq!(resolved("example.com:8443"), "https://example.com:8443/");
        assert_eq!(
            resolved("sub.exemplo.com.br"),
            "https://sub.exemplo.com.br/"
        );
        assert_eq!(resolved("EXAMPLE.com"), "https://example.com/");
    }

    #[test]
    fn local_hosts_and_ips_use_http() {
        assert_eq!(resolved("localhost:3000"), "http://localhost:3000/");
        assert_eq!(resolved("localhost"), "http://localhost/");
        assert_eq!(
            resolved("app.localhost:5173/x"),
            "http://app.localhost:5173/x"
        );
        assert_eq!(resolved("192.168.0.1"), "http://192.168.0.1/");
        assert_eq!(resolved("127.0.0.1:8080/api"), "http://127.0.0.1:8080/api");
        assert_eq!(resolved("[::1]:8080"), "http://[::1]:8080/");
        assert_eq!(resolved("impressora.local"), "http://impressora.local/");
    }

    #[test]
    fn explicit_scheme_is_respected() {
        assert_eq!(resolved("http://example.com"), "http://example.com/");
        assert_eq!(
            resolved("https://localhost:3000"),
            "https://localhost:3000/"
        );
    }

    #[test]
    fn about_blank_is_allowed() {
        assert_eq!(resolved("about:blank"), "about:blank");
        assert_eq!(resolved("ABOUT:BLANK"), "about:blank");
    }

    #[test]
    fn words_become_a_search() {
        assert_eq!(
            resolved("gatos fofos"),
            "https://duckduckgo.com/?q=gatos+fofos"
        );
        assert_eq!(resolved("rust"), "https://duckduckgo.com/?q=rust");
    }

    #[test]
    fn things_that_look_like_hosts_but_are_not() {
        for text in [
            "3.14",
            "v1.2",
            "arquivo.t",
            "fim.",
            ".com",
            "a..b",
            "-x.com",
        ] {
            let r = resolve_with(text, SearchEngine::default()).unwrap();
            assert!(r.is_search, "{text} deveria ser busca: {}", r.url);
        }
    }

    #[test]
    fn text_with_spaces_is_always_a_search() {
        let r = resolve_with("example.com tutorial", SearchEngine::default()).unwrap();
        assert!(r.is_search);
        assert!(r.url.as_str().contains("example.com+tutorial"));
    }

    #[test]
    fn search_text_is_percent_encoded() {
        assert_eq!(
            resolved("c++ & rust?"),
            "https://duckduckgo.com/?q=c%2B%2B+%26+rust%3F"
        );
    }

    #[test]
    fn dangerous_schemes_are_searched_not_navigated() {
        for text in [
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "file:///c:/windows",
            "vbscript:x",
            "tauri://localhost",
            "ftp://example.com",
        ] {
            let r = resolve_with(text, SearchEngine::default()).unwrap();
            assert!(r.is_search, "{text}");
            assert_eq!(r.url.scheme(), "https");
        }
    }

    #[test]
    fn empty_input_is_none() {
        assert!(resolve("   ").is_none());
        assert!(resolve("").is_none());
    }

    #[test]
    fn engine_changes_the_search_url() {
        let google = resolve_with("gatos", SearchEngine::Google).unwrap();
        assert_eq!(google.url.as_str(), "https://www.google.com/search?q=gatos");
        let brave = resolve_with("gatos", SearchEngine::Brave).unwrap();
        assert_eq!(
            brave.url.as_str(),
            "https://search.brave.com/search?q=gatos"
        );
    }

    #[test]
    fn surrounding_spaces_are_ignored() {
        assert_eq!(resolved("  example.com  "), "https://example.com/");
    }
}
