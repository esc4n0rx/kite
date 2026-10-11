//! Interpretação do que o usuário digita no omnibox: endereço ou busca.
//!
//! Versão mínima da T02 (suficiente para navegar); a T04 expande (sugestões, mecanismo de busca
//! configurável, `about:`, IPs...).

use tauri::Url;

/// Endereço de busca usado quando a entrada não parece uma URL.
const SEARCH_URL: &str = "https://duckduckgo.com/";

/// Transforma o texto digitado em uma URL navegável (`http`/`https`), ou em uma busca.
pub fn resolve(input: &str) -> Option<Url> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }

    if let Ok(url) = Url::parse(text)
        && matches!(url.scheme(), "http" | "https")
        && url.has_host()
    {
        return Some(url);
    }

    if looks_like_host(text)
        && let Ok(url) = Url::parse(&format!("https://{text}"))
    {
        return Some(url);
    }

    let mut url = Url::parse(SEARCH_URL).ok()?;
    url.query_pairs_mut().append_pair("q", text);
    Some(url)
}

/// `exemplo.com`, `exemplo.com/caminho`, `localhost:3000`: sem espaços e com ponto ou `localhost`.
fn looks_like_host(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or(text);
    let name = host.split(':').next().unwrap_or(host);
    name.eq_ignore_ascii_case("localhost") || name.contains('.') && !name.ends_with('.')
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
    }

    #[test]
    fn localhost_with_port() {
        assert_eq!(resolved("localhost:3000"), "https://localhost:3000/");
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
    fn dangerous_schemes_are_searched_not_navigated() {
        assert!(resolved("javascript:alert(1)").starts_with("https://duckduckgo.com/"));
    }

    #[test]
    fn empty_input_is_none() {
        assert!(resolve("   ").is_none());
    }
}
