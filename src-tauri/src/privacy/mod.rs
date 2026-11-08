//! Privacidade: bloqueio de anúncios/rastreadores, upgrade para HTTPS e sinais de não rastrear.
//!
//! O motor de bloqueio (crate `adblock`, do Brave) só carrega regras de **rede** (EasyList +
//! EasyPrivacy): as regras cosméticas custam RAM e parse e não entram. Ele é montado numa thread
//! à parte no startup; enquanto não termina, nada é bloqueado (nunca atrasa a primeira página).

#[cfg(windows)]
pub(crate) mod webview2;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::storage::{Db, settings};
use crate::tabs::model::TabId;

const EASYLIST: &str = include_str!("../../assets/filters/easylist.txt");
const EASYPRIVACY: &str = include_str!("../../assets/filters/easyprivacy.txt");

pub const KEY_ADBLOCK: &str = "privacy.adblock";
pub const KEY_HTTPS_UPGRADE: &str = "privacy.https_upgrade";
pub const KEY_GPC: &str = "privacy.gpc";

/// Estado de privacidade, gerenciado pelo Tauri.
pub struct Privacy {
    engine: OnceLock<Engine>,
    adblock: AtomicBool,
    https_upgrade: AtomicBool,
    gpc: AtomicBool,
    /// Endereços `http://` que o upgrade tentou como `https://` (por aba), para voltar ao
    /// original se o servidor não falar HTTPS.
    upgraded: Mutex<std::collections::HashMap<TabId, String>>,
    /// Sites `http://` que o usuário/fallback liberou (host), sem novo upgrade.
    http_ok: Mutex<HashSet<String>>,
}

impl Privacy {
    pub fn from_db(db: &Db) -> Self {
        let read = |key, default| {
            db.with(|c| settings::get_bool(c, key))
                .ok()
                .flatten()
                .unwrap_or(default)
        };
        Self {
            engine: OnceLock::new(),
            adblock: AtomicBool::new(read(KEY_ADBLOCK, true)),
            https_upgrade: AtomicBool::new(read(KEY_HTTPS_UPGRADE, true)),
            gpc: AtomicBool::new(read(KEY_GPC, true)),
            upgraded: Mutex::default(),
            http_ok: Mutex::default(),
        }
    }

    /// Monta o motor numa thread de fundo.
    pub fn load_engine_in_background<R: Runtime>(app: &AppHandle<R>) {
        let app = app.clone();
        std::thread::spawn(move || {
            let engine = build_engine();
            let _ = app.state::<Privacy>().engine.set(engine);
        });
    }

    pub fn adblock_on(&self) -> bool {
        self.adblock.load(Ordering::Relaxed)
    }

    pub fn gpc_on(&self) -> bool {
        self.gpc.load(Ordering::Relaxed)
    }

    pub fn https_upgrade_on(&self) -> bool {
        self.https_upgrade.load(Ordering::Relaxed)
    }

    /// Esta requisição deve ser bloqueada? `kind` usa os nomes do `adblock`.
    pub fn should_block(&self, url: &str, source: &str, kind: &str) -> bool {
        if !self.adblock_on() {
            return false;
        }
        let Some(engine) = self.engine.get() else {
            return false;
        };
        Request::new(url, source, kind, "GET")
            .map(|request| {
                let result = engine.check_network_request(&request);
                result.important || (result.filter.is_some() && result.exception.is_none())
            })
            .unwrap_or(false)
    }

    /// Se `url` (navegação de topo da aba `id`) deve virar `https://`, devolve o novo endereço.
    pub fn upgrade_target(&self, id: TabId, url: &str) -> Option<String> {
        if !self.https_upgrade_on() {
            return None;
        }
        let https = https_upgrade(url)?;
        let host = host_of(url)?;
        if lock(&self.http_ok).contains(&host) {
            return None;
        }
        // O servidor mandou de volta para `http://` o que acabamos de subir: laço de redirecionamentos.
        if lock(&self.upgraded)
            .get(&id)
            .is_some_and(|prev| prev == url)
        {
            self.allow_http(url);
            return None;
        }
        lock(&self.upgraded).insert(id, url.to_owned());
        Some(https)
    }

    /// A navegação da aba `id` para `failed_url` falhou: se era um upgrade, devolve o `http://`
    /// original (e passa a aceitar HTTP nesse host).
    pub fn downgrade_after_failure(&self, id: TabId, failed_url: &str) -> Option<String> {
        if !failed_url.starts_with("https://") {
            return None;
        }
        let original = lock(&self.upgraded).remove(&id)?;
        self.allow_http(&original);
        Some(original)
    }

    fn allow_http(&self, url: &str) {
        if let Some(host) = host_of(url) {
            lock(&self.http_ok).insert(host);
        }
    }

    /// A navegação carregou com sucesso: esquece a tentativa de upgrade.
    pub fn upgrade_succeeded(&self, id: TabId) {
        lock(&self.upgraded).remove(&id);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn build_engine() -> Engine {
    let mut set = FilterSet::new(false);
    let options = ParseOptions {
        rule_types: RuleTypes::NetworkOnly,
        ..ParseOptions::default()
    };
    set.add_filter_list(EASYLIST.to_owned(), options);
    set.add_filter_list(EASYPRIVACY.to_owned(), options);
    Engine::new_with_filter_set(set)
}

/// `http://exemplo.com/x` → `https://exemplo.com/x`. Fica de fora: endereços locais, IPs, portas
/// explícitas (o servidor provavelmente só fala HTTP nelas) e o que já não é `http`.
pub fn https_upgrade(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', ':']) {
        return None;
    }
    let host = authority.to_ascii_lowercase();
    let is_local = host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || !host.contains('.')
        || host.parse::<std::net::Ipv4Addr>().is_ok();
    (!is_local).then(|| format!("https://{rest}"))
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    Some(authority.to_ascii_lowercase())
}

/// Opções que a UI mostra/edita.
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize)]
pub struct PrivacySettings {
    pub adblock: bool,
    pub https_upgrade: bool,
    pub gpc: bool,
}

/// Registra o estado de privacidade (precisa do banco já aberto) e começa a montar o motor.
pub fn setup<R: Runtime>(app: &tauri::App<R>) {
    let privacy = Privacy::from_db(&app.state::<Db>());
    app.manage(privacy);
    Privacy::load_engine_in_background(app.handle());
}

#[tauri::command]
pub fn privacy_settings(state: State<'_, Privacy>) -> PrivacySettings {
    PrivacySettings {
        adblock: state.adblock_on(),
        https_upgrade: state.https_upgrade_on(),
        gpc: state.gpc_on(),
    }
}

#[tauri::command]
pub fn set_privacy_settings(
    state: State<'_, Privacy>,
    db: State<'_, Db>,
    value: PrivacySettings,
) -> Result<(), String> {
    state.adblock.store(value.adblock, Ordering::Relaxed);
    state
        .https_upgrade
        .store(value.https_upgrade, Ordering::Relaxed);
    state.gpc.store(value.gpc, Ordering::Relaxed);
    db.with(|c| {
        settings::set_bool(c, KEY_ADBLOCK, value.adblock)?;
        settings::set_bool(c, KEY_HTTPS_UPGRADE, value.https_upgrade)?;
        settings::set_bool(c, KEY_GPC, value.gpc)
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn privacy() -> Privacy {
        Privacy::from_db(&Db::open_in_memory().unwrap())
    }

    #[test]
    fn upgrades_plain_http_sites_only() {
        assert_eq!(
            https_upgrade("http://exemplo.com/a?b=1").as_deref(),
            Some("https://exemplo.com/a?b=1")
        );
        for skip in [
            "https://exemplo.com",
            "http://localhost:3000/",
            "http://127.0.0.1/",
            "http://192.168.0.1/admin",
            "http://roteador/",
            "http://exemplo.com:8080/",
            "http://impressora.local/",
            "http://u:p@exemplo.com/",
        ] {
            assert_eq!(https_upgrade(skip), None, "{skip}");
        }
    }

    #[test]
    fn failed_upgrade_goes_back_to_http_and_remembers_the_host() {
        let p = privacy();
        let https = p.upgrade_target(1, "http://velho.com/x").unwrap();
        assert_eq!(https, "https://velho.com/x");
        assert_eq!(
            p.downgrade_after_failure(1, &https).as_deref(),
            Some("http://velho.com/x")
        );
        // Não tenta de novo nesse host.
        assert_eq!(p.upgrade_target(1, "http://velho.com/y"), None);
    }

    #[test]
    fn disabled_upgrade_does_nothing() {
        let p = privacy();
        p.https_upgrade.store(false, Ordering::Relaxed);
        assert_eq!(p.upgrade_target(1, "http://velho.com/"), None);
    }

    #[test]
    fn blocks_known_trackers_when_the_engine_is_ready() {
        let p = privacy();
        assert!(!p.should_block(
            "https://ads.example.net/a.js",
            "https://site.com/",
            "script"
        ));
        let _ = p.engine.set(build_engine());
        assert!(p.should_block(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://site.com/",
            "script"
        ));
        assert!(!p.should_block("https://site.com/app.js", "https://site.com/", "script"));
        p.adblock.store(false, Ordering::Relaxed);
        assert!(!p.should_block(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://site.com/",
            "script"
        ));
    }
}
