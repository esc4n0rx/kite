//! Privacidade: bloqueio de anúncios/rastreadores, upgrade para HTTPS e sinais de não rastrear.
//!
//! O motor de bloqueio (crate `adblock`, do Brave) só carrega regras de **rede** (EasyList +
//! EasyPrivacy): as regras cosméticas custam RAM e parse e não entram. Ele é montado numa thread
//! à parte no startup; enquanto não termina, nada é bloqueado (nunca atrasa a primeira página).

pub mod lists;
pub mod smartscreen;
#[cfg(windows)]
pub(crate) mod webview2;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{Db, now_ms, permissions, settings};
use crate::tabs::model::TabId;

pub const KEY_ADBLOCK: &str = "privacy.adblock";
pub const KEY_HTTPS_UPGRADE: &str = "privacy.https_upgrade";
pub const KEY_GPC: &str = "privacy.gpc";
/// `1` = ao abrir o Kite, apagar histórico, sessão e dados de sites (cookies, cache, storage).
pub const KEY_CLEAR_ON_EXIT: &str = "privacy.clear_on_exit";

/// Estado de privacidade, gerenciado pelo Tauri.
pub struct Privacy {
    engine: RwLock<Option<Arc<Engine>>>,
    clear_on_exit: AtomicBool,
    /// Atualização das listas em andamento (evita duas ao mesmo tempo).
    updating: AtomicBool,
    adblock: AtomicBool,
    https_upgrade: AtomicBool,
    gpc: AtomicBool,
    /// Endereços `http://` que o upgrade tentou como `https://` (por aba), para voltar ao
    /// original se o servidor não falar HTTPS.
    upgraded: Mutex<std::collections::HashMap<TabId, String>>,
    /// Sites `http://` que o usuário/fallback liberou (host), sem novo upgrade.
    http_ok: Mutex<HashSet<String>>,
    /// Permissões decididas em abas privadas: valem até fechar o Kite e nunca vão ao banco.
    session_permissions: Mutex<std::collections::HashMap<(String, &'static str), bool>>,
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
            engine: RwLock::new(None),
            clear_on_exit: AtomicBool::new(read(KEY_CLEAR_ON_EXIT, false)),
            updating: AtomicBool::new(false),
            adblock: AtomicBool::new(read(KEY_ADBLOCK, true)),
            https_upgrade: AtomicBool::new(read(KEY_HTTPS_UPGRADE, true)),
            gpc: AtomicBool::new(read(KEY_GPC, true)),
            upgraded: Mutex::default(),
            http_ok: Mutex::default(),
            session_permissions: Mutex::default(),
        }
    }

    /// Monta o motor numa thread de fundo (listas em disco ou embutidas) e, se estiverem velhas,
    /// atualiza e remonta.
    pub fn load_engine_in_background<R: Runtime>(app: &AppHandle<R>) {
        let app = app.clone();
        std::thread::spawn(move || {
            let cache = crate::storage::data_dir(&app).map(|dir| lists::cache_dir(&dir));
            let privacy = app.state::<Privacy>();
            privacy.set_engine(build_engine(&lists::load(cache.as_deref())));
            if let Some(cache) = cache
                && lists::is_stale(&cache, std::time::SystemTime::now())
                && let Err(error) = privacy.update_lists(&cache)
            {
                eprintln!("não consegui atualizar as listas de filtros: {error}");
            }
        });
    }

    fn set_engine(&self, engine: Engine) {
        *self.engine.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(engine));
    }

    /// Baixa as listas novas e troca o motor. `Err` descreve a falha; nesse caso nada muda.
    pub fn update_lists(&self, cache: &std::path::Path) -> Result<(), String> {
        if self.updating.swap(true, Ordering::AcqRel) {
            return Err("já há uma atualização em andamento".into());
        }
        let result = lists::update(cache).map(|()| {
            self.set_engine(build_engine(&lists::load(Some(cache))));
        });
        self.updating.store(false, Ordering::Release);
        result
    }

    pub fn clear_on_exit_on(&self) -> bool {
        self.clear_on_exit.load(Ordering::Relaxed)
    }

    pub fn engine_ready(&self) -> bool {
        self.engine
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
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
        let Some(engine) = self
            .engine
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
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

    /// Decisão guardada para (`host`, `kind`): do banco, ou da memória se a aba é privada.
    pub fn stored_permission(
        &self,
        db: &Db,
        host: &str,
        kind: &'static str,
        private: bool,
    ) -> Option<bool> {
        if private
            && let Some(&allowed) = lock(&self.session_permissions).get(&(host.to_owned(), kind))
        {
            return Some(allowed);
        }
        db.with(|c| permissions::get(c, host, kind)).ok().flatten()
    }

    pub fn remember_permission(
        &self,
        db: &Db,
        host: &str,
        kind: &'static str,
        allowed: bool,
        private: bool,
    ) {
        if private {
            lock(&self.session_permissions).insert((host.to_owned(), kind), allowed);
        } else {
            let _ = db.with(|c| permissions::set(c, host, kind, allowed, now_ms()));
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

fn build_engine((easylist, easyprivacy): &(String, String)) -> Engine {
    let mut set = FilterSet::new(false);
    let options = ParseOptions {
        rule_types: RuleTypes::NetworkOnly,
        ..ParseOptions::default()
    };
    set.add_filter_list(easylist.clone(), options);
    set.add_filter_list(easyprivacy.clone(), options);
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

pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    Some(authority.to_ascii_lowercase())
}

/// Permissões de site que o Kite trata (`kind` do WebView2 → nome estável guardado no banco).
/// As demais seguem o padrão do WebView2.
pub fn permission_kind(webview2_kind: i32) -> Option<&'static str> {
    Some(match webview2_kind {
        1 => "microphone",
        2 => "camera",
        3 => "geolocation",
        4 => "notifications",
        6 => "clipboard",
        _ => return None,
    })
}

/// Como a pergunta aparece ao usuário ("exemplo.com quer usar a câmera").
pub fn permission_label(kind: &str) -> &'static str {
    match kind {
        "microphone" => "usar o microfone",
        "camera" => "usar a câmera",
        "geolocation" => "saber a sua localização",
        "notifications" => "mostrar notificações",
        "clipboard" => "ler a área de transferência",
        _ => "usar um recurso do dispositivo",
    }
}

/// Opções que a página de privacidade mostra/edita.
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize)]
pub struct PrivacySettings {
    pub adblock: bool,
    pub https_upgrade: bool,
    pub gpc: bool,
    pub clear_on_exit: bool,
}

impl Privacy {
    pub fn settings(&self) -> PrivacySettings {
        PrivacySettings {
            adblock: self.adblock_on(),
            https_upgrade: self.https_upgrade_on(),
            gpc: self.gpc_on(),
            clear_on_exit: self.clear_on_exit_on(),
        }
    }

    /// Aplica na hora e grava.
    pub fn apply_settings(&self, db: &Db, value: PrivacySettings) -> Result<(), String> {
        self.adblock.store(value.adblock, Ordering::Relaxed);
        self.https_upgrade
            .store(value.https_upgrade, Ordering::Relaxed);
        self.gpc.store(value.gpc, Ordering::Relaxed);
        self.clear_on_exit
            .store(value.clear_on_exit, Ordering::Relaxed);
        db.with(|c| {
            settings::set_bool(c, KEY_ADBLOCK, value.adblock)?;
            settings::set_bool(c, KEY_HTTPS_UPGRADE, value.https_upgrade)?;
            settings::set_bool(c, KEY_GPC, value.gpc)?;
            settings::set_bool(c, KEY_CLEAR_ON_EXIT, value.clear_on_exit)
        })
        .map_err(|e| e.to_string())
    }
}

/// Registra o estado de privacidade (precisa do banco já aberto), aplica "limpar ao sair" da
/// execução anterior e começa a montar o motor. Roda antes de qualquer webview existir.
pub fn setup<R: Runtime>(app: &tauri::App<R>) {
    let privacy = Privacy::from_db(&app.state::<Db>());
    if privacy.clear_on_exit_on() {
        clear_previous_session(app.handle());
    }
    app.manage(privacy);
    Privacy::load_engine_in_background(app.handle());
}

/// Apaga o que "limpar dados ao sair" promete: histórico, sessão, favicons e os dados dos sites
/// (a pasta do perfil do WebView2, que ainda não está em uso neste ponto do startup). Favoritos,
/// downloads e configurações ficam.
fn clear_previous_session<R: Runtime>(app: &AppHandle<R>) {
    use crate::storage::{favicons, history, session};

    let db = app.state::<Db>();
    let cleared = db.with(|c| {
        history::clear_since(c, None)?;
        favicons::clear(c)?;
        session::save(c, &[])
    });
    if let Err(error) = cleared {
        eprintln!("não consegui limpar os dados ao sair: {error}");
    }
    // Em debug, `KITE_DATA_DIR` isola o banco mas não o perfil do WebView2: não mexer nele.
    #[cfg(not(any(debug_assertions, feature = "bench")))]
    if let Ok(dir) = app.path().app_local_data_dir() {
        let profile = dir.join("EBWebView");
        if let Err(error) = std::fs::remove_dir_all(&profile)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("não consegui apagar os dados dos sites: {error}");
        }
    }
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
    fn permissions_are_remembered_per_site_and_private_ones_stay_in_memory() {
        let db = Db::open_in_memory().unwrap();
        let p = Privacy::from_db(&db);
        assert_eq!(p.stored_permission(&db, "a.com", "camera", false), None);
        p.remember_permission(&db, "a.com", "camera", true, false);
        assert_eq!(
            p.stored_permission(&db, "a.com", "camera", false),
            Some(true)
        );
        assert_eq!(p.stored_permission(&db, "b.com", "camera", false), None);

        p.remember_permission(&db, "c.com", "microphone", false, true);
        assert_eq!(
            p.stored_permission(&db, "c.com", "microphone", true),
            Some(false)
        );
        // Nada de aba privada chega ao banco nem às abas normais.
        assert_eq!(p.stored_permission(&db, "c.com", "microphone", false), None);
    }

    #[test]
    fn only_known_permission_kinds_are_handled() {
        assert_eq!(permission_kind(2), Some("camera"));
        assert_eq!(permission_kind(4), Some("notifications"));
        assert_eq!(permission_kind(0), None);
        assert_eq!(permission_kind(9), None);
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
        p.set_engine(build_engine(&lists::load(None)));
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
