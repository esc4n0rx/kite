//! Listas de filtros do bloqueador: as embutidas no binário (ponto de partida) e a cópia
//! atualizada em disco (`<dados>/filters`), baixada no máximo uma vez por semana.
//!
//! A atualização é "tudo ou nada": as duas listas são baixadas e validadas antes de qualquer
//! arquivo ser trocado, e a troca usa arquivo temporário + renomear. Uma lista corrompida ou uma
//! rede ruim nunca deixa o bloqueador pior do que estava.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const EMBEDDED_EASYLIST: &str = include_str!("../../assets/filters/easylist.txt");
const EMBEDDED_EASYPRIVACY: &str = include_str!("../../assets/filters/easyprivacy.txt");

/// (arquivo em disco, endereço de origem).
const SOURCES: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    (
        "easyprivacy.txt",
        "https://easylist.to/easylist/easyprivacy.txt",
    ),
];

/// Idade a partir da qual a cópia local é considerada velha.
pub const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Abaixo disso a "lista" é página de erro ou arquivo truncado.
const MIN_BYTES: usize = 100_000;
const MAX_BYTES: u64 = 24 * 1024 * 1024;

pub fn cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("filters")
}

/// Texto das duas listas: a cópia em disco, se existir e for válida; senão as embutidas.
pub fn load(cache: Option<&Path>) -> (String, String) {
    let read = |name: &str, fallback: &str| {
        cache
            .and_then(|dir| std::fs::read_to_string(dir.join(name)).ok())
            .filter(|text| looks_valid(text))
            .unwrap_or_else(|| fallback.to_owned())
    };
    (
        read(SOURCES[0].0, EMBEDDED_EASYLIST),
        read(SOURCES[1].0, EMBEDDED_EASYPRIVACY),
    )
}

/// Cabeçalho de lista do Adblock Plus e tamanho plausível.
pub fn looks_valid(text: &str) -> bool {
    text.len() >= MIN_BYTES && text.trim_start().starts_with("[Adblock")
}

/// Quando as listas em disco foram atualizadas (ms desde a época), se foram.
pub fn updated_at_ms(cache: &Path) -> Option<i64> {
    let modified = std::fs::metadata(cache.join(SOURCES[0].0))
        .ok()?
        .modified()
        .ok()?;
    let since = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// Falta atualizar? Sem cópia em disco, ou com mais de [`MAX_AGE`].
pub fn is_stale(cache: &Path, now: SystemTime) -> bool {
    let modified = std::fs::metadata(cache.join(SOURCES[0].0)).and_then(|m| m.modified());
    match modified {
        Ok(at) => now.duration_since(at).is_ok_and(|age| age > MAX_AGE),
        Err(_) => true,
    }
}

/// Baixa e valida as duas listas e só então as grava em `cache`.
pub fn update(cache: &Path) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        // O `ureq` usa `rustls` por padrão, mas só `native-tls` (Schannel) está compilado.
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                // Certificados raiz do próprio Windows (o conjunto embutido do ureq o Schannel recusa).
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let mut downloaded = Vec::new();
    for (name, url) in SOURCES {
        let text = agent
            .get(url)
            .call()
            .map_err(|e| format!("{url}: {e}"))?
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_string()
            .map_err(|e| format!("{url}: {e}"))?;
        if !looks_valid(&text) {
            return Err(format!("{url}: conteúdo não parece uma lista de filtros"));
        }
        downloaded.push((name, text));
    }
    store(cache, &downloaded).map_err(|e| e.to_string())
}

fn store(cache: &Path, files: &[(&str, String)]) -> std::io::Result<()> {
    std::fs::create_dir_all(cache)?;
    for (name, text) in files {
        let tmp = cache.join(format!("{name}.tmp"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, cache.join(name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_list() -> String {
        format!("[Adblock Plus 2.0]\n{}", "||ads.example^\n".repeat(10_000))
    }

    #[test]
    fn embedded_lists_are_valid() {
        assert!(looks_valid(EMBEDDED_EASYLIST));
        assert!(looks_valid(EMBEDDED_EASYPRIVACY));
    }

    #[test]
    fn rejects_error_pages_and_truncated_files() {
        assert!(!looks_valid("<html>404</html>"));
        assert!(!looks_valid("[Adblock Plus 2.0]\n||a^"));
        assert!(looks_valid(&fake_list()));
    }

    #[test]
    fn no_cache_means_embedded_and_stale() {
        let dir = std::env::temp_dir().join(format!("kite-lists-none-{}", std::process::id()));
        let (easylist, _) = load(Some(&dir));
        assert_eq!(easylist.len(), EMBEDDED_EASYLIST.len());
        assert!(is_stale(&dir, SystemTime::now()));
        assert_eq!(updated_at_ms(&dir), None);
    }

    #[test]
    fn stored_lists_are_preferred_until_they_get_old() {
        let dir = std::env::temp_dir().join(format!("kite-lists-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let list = fake_list();
        store(
            &dir,
            &[
                ("easylist.txt", list.clone()),
                ("easyprivacy.txt", list.clone()),
            ],
        )
        .unwrap();

        let (easylist, easyprivacy) = load(Some(&dir));
        assert_eq!(easylist, list);
        assert_eq!(easyprivacy, list);
        assert!(updated_at_ms(&dir).is_some());

        let now = SystemTime::now();
        assert!(!is_stale(&dir, now));
        assert!(is_stale(&dir, now + MAX_AGE + Duration::from_secs(60)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Usa a rede: `cargo test -- --ignored`. Pegou um pânico real de configuração de TLS.
    #[test]
    #[ignore = "precisa de internet"]
    fn downloads_the_real_lists_over_https() {
        let dir = std::env::temp_dir().join(format!("kite-lists-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        update(&dir).unwrap();
        let (easylist, easyprivacy) = load(Some(&dir));
        assert!(looks_valid(&easylist) && looks_valid(&easyprivacy));
        assert!(updated_at_ms(&dir).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_cache_falls_back_to_embedded() {
        let dir = std::env::temp_dir().join(format!("kite-lists-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("easylist.txt"), "lixo").unwrap();
        let (easylist, _) = load(Some(&dir));
        assert_eq!(easylist.len(), EMBEDDED_EASYLIST.len());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
