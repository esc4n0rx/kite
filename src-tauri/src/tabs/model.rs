//! Modelo das abas: lista ordenada, aba ativa e pilha de fechadas. Lógica pura, sem webviews.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;

pub type TabId = u32;

/// Quantas abas fechadas ficam guardadas para `Ctrl+Shift+T`.
const CLOSED_LIMIT: usize = 25;

/// Em que ponto do ciclo de vida a aba está.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TabState {
    Active,
    Background,
    /// Webview viva, mas congelada (`TrySuspend`): sem timers/scripts e com a memória reduzida.
    /// Volta na hora ao ser ativada.
    Sleeping,
    /// Descartada: sem webview (só URL e título). Recarrega ao ser ativada.
    Suspended,
}

/// Uma aba como a UI a enxerga.
#[derive(Debug, Clone, Serialize)]
pub struct Tab {
    pub id: TabId,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub state: TabState,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Título do erro quando a página falhou (o Kite mostra a própria página de erro).
    pub error: Option<String>,
    /// Requisições bloqueadas (anúncios/rastreadores) na página atual.
    pub blocked: u32,
    /// Aba privada: sem histórico, favicon, sessão nem cookies que sobrevivam à aba.
    pub private: bool,
    /// Endereço de antes da última navegação: se ela virar um download, a aba volta para ele.
    #[serde(skip)]
    pub prev_url: Option<String>,
}

impl Tab {
    /// A tela inicial (aba em branco) é desenhada pelo próprio shell, por cima do wallpaper: a
    /// webview da aba fica escondida enquanto isso for verdade. Aba privada tem a página própria
    /// (webview) e uma aba com erro mostra a página de erro.
    pub fn shows_shell_page(&self) -> bool {
        let blank = self.url.is_empty() && !self.private;
        self.error.is_none() && (blank || self.url == crate::shortcuts::SETTINGS_URL)
    }

    /// Registra o endereço de uma navegação nova, guardando o anterior.
    pub fn navigate_to(&mut self, url: String) {
        if self.url != url {
            self.prev_url = Some(std::mem::replace(&mut self.url, url));
        }
    }

    /// A última navegação virou um download: a página mostrada continua a anterior.
    /// Devolve se havia o que desfazer (a URL atual era a do download).
    pub fn undo_navigation(&mut self, download_url: &str) -> bool {
        if self.url == download_url
            && let Some(previous) = self.prev_url.take()
        {
            self.url = previous;
            self.loading = false;
            return true;
        }
        false
    }
}

/// Lembrança de uma aba fechada, o bastante para reabri-la no mesmo lugar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTab {
    pub url: String,
    pub index: usize,
}

/// Resultado de fechar uma aba.
#[derive(Debug, PartialEq, Eq)]
pub struct Closed {
    /// Aba que passou a ser a ativa, se a fechada era a ativa.
    pub next_active: Option<TabId>,
    /// Não sobrou nenhuma aba.
    pub empty: bool,
}

/// Uma aba de sessão salva, para recriar no início.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredTab {
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub active: bool,
}

/// O que fazer com uma aba ociosa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idle {
    /// Congelar a webview (`TrySuspend`).
    Sleep,
    /// Destruir a webview, guardando só a URL.
    Discard,
}

#[derive(Debug, Default)]
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    closed: Vec<ClosedTab>,
    next_id: TabId,
    /// Desde quando cada aba não é a ativa (o relógio da ociosidade).
    idle_since: HashMap<TabId, Instant>,
}

impl Tabs {
    pub fn list(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Recria as abas de uma sessão salva, na ordem. Só a ativa (a marcada, ou a primeira)
    /// será carregada: as outras ficam `Suspended`, sem webview, até alguém ativá-las.
    /// Devolve a aba ativa, ou `None` se a lista veio vazia.
    pub fn restore(&mut self, saved: Vec<RestoredTab>) -> Option<TabId> {
        let mut active = None;
        for saved in saved {
            self.next_id += 1;
            let id = self.next_id;
            if active.is_none() && saved.active {
                active = Some(id);
            }
            self.tabs.push(Tab {
                id,
                url: saved.url,
                title: saved.title,
                favicon: saved.favicon,
                state: TabState::Suspended,
                loading: false,
                can_go_back: false,
                can_go_forward: false,
                error: None,
                blocked: 0,
                private: false,
                prev_url: None,
            });
        }
        let now = Instant::now();
        for tab in &self.tabs {
            self.idle_since.insert(tab.id, now);
        }
        let active = active.or_else(|| self.tabs.first().map(|t| t.id))?;
        self.activate(active);
        Some(active)
    }

    /// Cria uma aba logo à direita da ativa (ou no fim) e a torna ativa.
    pub fn open(&mut self, url: String) -> TabId {
        self.open_with(url, false)
    }

    /// Como [`Tabs::open`], mas a aba nasce privada.
    pub fn open_private(&mut self, url: String) -> TabId {
        self.open_with(url, true)
    }

    fn open_with(&mut self, url: String, private: bool) -> TabId {
        let index = self
            .active
            .and_then(|id| self.index_of(id))
            .map_or(self.tabs.len(), |i| i + 1);
        let id = self.open_at(url, index);
        if private {
            self.update(id, |t| t.private = true);
        }
        id
    }

    fn open_at(&mut self, url: String, index: usize) -> TabId {
        self.next_id += 1;
        let id = self.next_id;
        self.tabs.insert(
            index.min(self.tabs.len()),
            Tab {
                id,
                url,
                title: String::new(),
                favicon: None,
                state: TabState::Background,
                loading: false,
                can_go_back: false,
                can_go_forward: false,
                error: None,
                blocked: 0,
                private: false,
                prev_url: None,
            },
        );
        self.activate(id);
        id
    }

    /// Torna `id` a ativa; as demais ativas viram segundo plano (as suspensas continuam).
    pub fn activate(&mut self, id: TabId) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        if let Some(leaving) = self.active.filter(|&previous| previous != id) {
            self.idle_since.insert(leaving, Instant::now());
        }
        self.idle_since.remove(&id);
        for tab in &mut self.tabs {
            tab.state = match (tab.id == id, tab.state) {
                (true, _) => TabState::Active,
                (false, state @ (TabState::Suspended | TabState::Sleeping)) => state,
                (false, _) => TabState::Background,
            };
        }
        self.active = Some(id);
        true
    }

    /// Fecha `id`; se era a ativa, passa para a vizinha da direita (ou da esquerda).
    pub fn close(&mut self, id: TabId) -> Option<Closed> {
        let index = self.index_of(id)?;
        let tab = self.tabs.remove(index);
        self.idle_since.remove(&id);
        // Aba privada não deixa rastro: não entra em "reabrir aba fechada".
        if !tab.url.is_empty() && !tab.private {
            self.closed.push(ClosedTab {
                url: tab.url,
                index,
            });
            if self.closed.len() > CLOSED_LIMIT {
                self.closed.remove(0);
            }
        }
        let mut next_active = None;
        if self.active == Some(id) {
            self.active = None;
            let next = self
                .tabs
                .get(index)
                .or_else(|| self.tabs.last())
                .map(|t| t.id);
            if let Some(next) = next {
                self.activate(next);
                next_active = Some(next);
            }
        }
        Some(Closed {
            next_active,
            empty: self.tabs.is_empty(),
        })
    }

    /// Recupera a aba fechada mais recente, na posição em que estava.
    pub fn reopen(&mut self) -> Option<(TabId, String)> {
        let closed = self.closed.pop()?;
        let id = self.open_at(closed.url.clone(), closed.index);
        Some((id, closed.url))
    }

    /// Move `id` para a posição `to` (limitada ao fim da lista).
    pub fn move_to(&mut self, id: TabId, to: usize) -> bool {
        let Some(from) = self.index_of(id) else {
            return false;
        };
        let tab = self.tabs.remove(from);
        self.tabs.insert(to.min(self.tabs.len()), tab);
        true
    }

    /// Aba `delta` posições à frente da ativa, dando a volta (`Ctrl+Tab` / `Ctrl+Shift+Tab`).
    pub fn cycle(&self, delta: isize) -> Option<TabId> {
        let len = self.tabs.len() as isize;
        let current = self.index_of(self.active?)? as isize;
        self.tabs
            .get((current + delta).rem_euclid(len) as usize)
            .map(|t| t.id)
    }

    /// `Ctrl+1..8` vão para a n-ésima aba (1 = primeira); `Ctrl+9` vai para a última.
    pub fn nth(&self, n: usize) -> Option<TabId> {
        match n {
            0 => None,
            9 => self.tabs.last().map(|t| t.id),
            n => self.tabs.get(n - 1).map(|t| t.id),
        }
    }

    /// Recomeça o relógio de ociosidade de `id` (ex.: a aba está tocando áudio).
    pub fn touch(&mut self, id: TabId, now: Instant) {
        if self.idle_since.contains_key(&id) {
            self.idle_since.insert(id, now);
        }
    }

    /// Abas ociosas por mais tempo que os limites, e o que fazer com cada uma. Nunca inclui a
    /// ativa nem as que já foram descartadas; `None` desliga o limite correspondente.
    /// Descartar tem prioridade: uma aba velha demais vai direto para o descarte.
    pub fn due(
        &self,
        now: Instant,
        sleep_after: Option<Duration>,
        discard_after: Option<Duration>,
    ) -> Vec<(TabId, Idle)> {
        self.tabs
            .iter()
            .filter(|t| Some(t.id) != self.active && t.state != TabState::Suspended)
            .filter_map(|t| {
                let idle = now.saturating_duration_since(*self.idle_since.get(&t.id)?);
                // Descartar destruiria a webview (e a sessão privada com ela): só dorme.
                if !t.private && discard_after.is_some_and(|limit| idle >= limit) {
                    Some((t.id, Idle::Discard))
                } else if t.state == TabState::Background
                    && sleep_after.is_some_and(|limit| idle >= limit)
                {
                    Some((t.id, Idle::Sleep))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Descarta a aba: vira `Suspended` e esquece o que só existia na webview (histórico de
    /// navegação, carregamento, erro). `false` se é a ativa, já está descartada ou não existe.
    pub fn discard(&mut self, id: TabId) -> bool {
        if self.active == Some(id) {
            return false;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.state == TabState::Suspended {
            return false;
        }
        tab.state = TabState::Suspended;
        tab.loading = false;
        tab.can_go_back = false;
        tab.can_go_forward = false;
        tab.error = None;
        true
    }

    /// Altera uma aba; `None` se ela já não existe (ex.: evento tardio de uma aba fechada).
    pub fn update(&mut self, id: TabId, change: impl FnOnce(&mut Tab)) -> Option<&Tab> {
        let tab = self.tabs.iter_mut().find(|t| t.id == id)?;
        change(tab);
        Some(tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(urls: &[&str]) -> (Tabs, Vec<TabId>) {
        let mut tabs = Tabs::default();
        let ids = urls.iter().map(|u| tabs.open((*u).to_owned())).collect();
        (tabs, ids)
    }

    fn order(tabs: &Tabs) -> Vec<TabId> {
        tabs.list().iter().map(|t| t.id).collect()
    }

    #[test]
    fn open_goes_right_of_active_and_activates() {
        let (mut tabs, ids) = with(&["a", "b", "c"]);
        tabs.activate(ids[0]);
        let new = tabs.open("d".into());
        assert_eq!(order(&tabs), [ids[0], new, ids[1], ids[2]]);
        assert_eq!(tabs.active(), Some(new));
    }

    #[test]
    fn private_tabs_leave_no_trace_and_are_never_discarded() {
        let mut tabs = Tabs::default();
        let normal = tabs.open("a".into());
        let private = tabs.open_private("https://secreto.com".into());
        assert!(tabs.get(private).unwrap().private);
        assert!(!tabs.get(normal).unwrap().private);
        tabs.activate(normal);

        let long = Instant::now() + Duration::from_secs(10_000);
        let due = tabs.due(
            long,
            Some(Duration::from_secs(1)),
            Some(Duration::from_secs(2)),
        );
        assert!(due.contains(&(private, Idle::Sleep)));
        assert!(!due.contains(&(private, Idle::Discard)));

        tabs.close(private);
        assert!(tabs.reopen().is_none());
    }

    #[test]
    fn a_blank_normal_tab_is_drawn_by_the_shell() {
        let mut tabs = Tabs::default();
        let blank = tabs.open(String::new());
        let site = tabs.open("https://a.com".into());
        let private = tabs.open_private(String::new());
        assert!(tabs.get(blank).unwrap().shows_shell_page());
        assert!(!tabs.get(site).unwrap().shows_shell_page());
        assert!(
            !tabs.get(private).unwrap().shows_shell_page(),
            "privada tem página própria"
        );
        // Navegar tira a aba da tela inicial; um erro também.
        tabs.update(blank, |t| t.url = "https://b.com".into());
        assert!(!tabs.get(blank).unwrap().shows_shell_page());
        tabs.update(blank, |t| {
            t.url.clear();
            t.error = Some("x".into());
        });
        assert!(!tabs.get(blank).unwrap().shows_shell_page());
    }

    #[test]
    fn only_the_active_tab_has_active_state() {
        let (tabs, ids) = with(&["a", "b"]);
        assert_eq!(tabs.get(ids[0]).unwrap().state, TabState::Background);
        assert_eq!(tabs.get(ids[1]).unwrap().state, TabState::Active);
    }

    #[test]
    fn closing_active_picks_right_neighbour_then_left() {
        let (mut tabs, ids) = with(&["a", "b", "c"]);
        tabs.activate(ids[1]);
        assert_eq!(tabs.close(ids[1]).unwrap().next_active, Some(ids[2]));
        assert_eq!(tabs.close(ids[2]).unwrap().next_active, Some(ids[0]));
        let last = tabs.close(ids[0]).unwrap();
        assert!(last.empty);
        assert_eq!(last.next_active, None);
    }

    #[test]
    fn closing_background_tab_keeps_active() {
        let (mut tabs, ids) = with(&["a", "b"]);
        let closed = tabs.close(ids[0]).unwrap();
        assert_eq!(closed.next_active, None);
        assert_eq!(tabs.active(), Some(ids[1]));
    }

    #[test]
    fn closing_unknown_tab_is_none() {
        let (mut tabs, _) = with(&["a"]);
        assert!(tabs.close(999).is_none());
    }

    #[test]
    fn reopen_restores_url_and_position() {
        let (mut tabs, ids) = with(&["a", "b", "c"]);
        tabs.close(ids[1]);
        let (id, url) = tabs.reopen().unwrap();
        assert_eq!(url, "b");
        assert_eq!(tabs.index_of(id), Some(1));
        assert_eq!(tabs.active(), Some(id));
        assert!(tabs.reopen().is_none());
    }

    #[test]
    fn reopen_is_last_closed_first() {
        let (mut tabs, ids) = with(&["a", "b", "c"]);
        tabs.close(ids[0]);
        tabs.close(ids[2]);
        assert_eq!(tabs.reopen().unwrap().1, "c");
        assert_eq!(tabs.reopen().unwrap().1, "a");
    }

    #[test]
    fn blank_tabs_are_not_remembered() {
        let (mut tabs, ids) = with(&[""]);
        tabs.close(ids[0]);
        assert!(tabs.reopen().is_none());
    }

    #[test]
    fn closed_stack_is_bounded() {
        let mut tabs = Tabs::default();
        for i in 0..CLOSED_LIMIT + 5 {
            let id = tabs.open(format!("u{i}"));
            tabs.close(id);
        }
        let mut reopened = 0;
        while tabs.reopen().is_some() {
            reopened += 1;
        }
        assert_eq!(reopened, CLOSED_LIMIT);
    }

    #[test]
    fn move_reorders_and_clamps() {
        let (mut tabs, ids) = with(&["a", "b", "c"]);
        assert!(tabs.move_to(ids[0], 99));
        assert_eq!(order(&tabs), [ids[1], ids[2], ids[0]]);
        assert!(tabs.move_to(ids[0], 0));
        assert_eq!(order(&tabs), [ids[0], ids[1], ids[2]]);
        assert!(!tabs.move_to(999, 0));
    }

    #[test]
    fn cycle_wraps_both_ways() {
        let (mut tabs, ids) = with(&["a", "b", "c"]);
        tabs.activate(ids[2]);
        assert_eq!(tabs.cycle(1), Some(ids[0]));
        tabs.activate(ids[0]);
        assert_eq!(tabs.cycle(-1), Some(ids[2]));
    }

    #[test]
    fn nth_maps_nine_to_last() {
        let (tabs, ids) = with(&["a", "b", "c"]);
        assert_eq!(tabs.nth(1), Some(ids[0]));
        assert_eq!(tabs.nth(3), Some(ids[2]));
        assert_eq!(tabs.nth(5), None);
        assert_eq!(tabs.nth(9), Some(ids[2]));
        assert_eq!(tabs.nth(0), None);
    }

    fn saved(url: &str, active: bool) -> RestoredTab {
        RestoredTab {
            url: url.to_owned(),
            title: format!("t {url}"),
            favicon: None,
            active,
        }
    }

    #[test]
    fn restore_keeps_order_and_loads_only_the_active_tab() {
        let mut tabs = Tabs::default();
        let active = tabs
            .restore(vec![saved("a", false), saved("b", true), saved("c", false)])
            .unwrap();
        assert_eq!(tabs.active(), Some(active));
        let states: Vec<_> = tabs.list().iter().map(|t| t.state).collect();
        assert_eq!(
            states,
            [TabState::Suspended, TabState::Active, TabState::Suspended]
        );
        assert_eq!(tabs.list()[1].title, "t b");
    }

    #[test]
    fn restore_without_an_active_flag_picks_the_first() {
        let mut tabs = Tabs::default();
        let active = tabs
            .restore(vec![saved("a", false), saved("b", false)])
            .unwrap();
        assert_eq!(tabs.index_of(active), Some(0));
    }

    #[test]
    fn restore_of_nothing_is_none_and_new_tabs_still_work() {
        let mut tabs = Tabs::default();
        assert!(tabs.restore(Vec::new()).is_none());
        let id = tabs.open("x".into());
        assert_eq!(tabs.active(), Some(id));
    }

    #[test]
    fn restored_tabs_get_unique_ids_and_activating_one_loads_it() {
        let mut tabs = Tabs::default();
        tabs.restore(vec![saved("a", true), saved("b", false)]);
        let b = tabs.list()[1].id;
        let fresh = tabs.open("c".into());
        assert!(
            tabs.list()
                .iter()
                .map(|t| t.id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == 3
        );
        tabs.activate(b);
        assert_eq!(tabs.get(b).unwrap().state, TabState::Active);
        assert_eq!(tabs.get(fresh).unwrap().state, TabState::Background);
    }

    #[test]
    fn a_navigation_that_becomes_a_download_goes_back_to_the_previous_page() {
        let mut tabs = Tabs::default();
        let id = tabs.open("https://a.com/".into());
        tabs.update(id, |t| t.navigate_to("https://a.com/arquivo.zip".into()));
        tabs.update(id, |t| t.loading = true);
        let undone = tabs
            .update(id, |t| {
                assert!(t.undo_navigation("https://a.com/arquivo.zip"))
            })
            .is_some();
        assert!(undone);
        let tab = tabs.get(id).unwrap();
        assert_eq!(tab.url, "https://a.com/");
        assert!(!tab.loading);
    }

    #[test]
    fn undo_does_nothing_when_the_urls_differ_or_there_is_no_previous_page() {
        let mut tab = Tabs::default();
        let id = tab.open("https://a.com/".into());
        tab.update(id, |t| {
            assert!(
                !t.undo_navigation("https://a.com/"),
                "sem navegação anterior"
            );
            t.navigate_to("https://b.com/".into());
            assert!(!t.undo_navigation("https://outro.com/x.zip"), "outra URL");
            assert_eq!(t.url, "https://b.com/");
            t.navigate_to("https://b.com/".into()); // igual: não sobrescreve o anterior
            assert_eq!(t.prev_url.as_deref(), Some("https://a.com/"));
        });
    }

    fn tabs_idle(n: usize) -> (Tabs, Vec<TabId>, Instant) {
        let mut tabs = Tabs::default();
        let ids: Vec<_> = (0..n).map(|i| tabs.open(format!("u{i}"))).collect();
        (tabs, ids, Instant::now())
    }

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn nothing_is_due_before_the_limits() {
        let (tabs, _, base) = tabs_idle(3);
        assert!(
            tabs.due(base + 4 * MIN, Some(5 * MIN), Some(30 * MIN))
                .is_empty()
        );
    }

    #[test]
    fn idle_background_tabs_sleep_and_the_active_one_never_does() {
        let (tabs, ids, base) = tabs_idle(3);
        let due = tabs.due(base + 6 * MIN, Some(5 * MIN), Some(30 * MIN));
        assert_eq!(due, [(ids[0], Idle::Sleep), (ids[1], Idle::Sleep)]);
        assert!(due.iter().all(|(id, _)| Some(*id) != tabs.active()));
    }

    #[test]
    fn very_old_tabs_go_straight_to_discard() {
        let (tabs, ids, base) = tabs_idle(2);
        let due = tabs.due(base + 31 * MIN, Some(5 * MIN), Some(30 * MIN));
        assert_eq!(due, [(ids[0], Idle::Discard)]);
    }

    #[test]
    fn sleeping_tabs_wait_for_the_discard_limit_and_are_not_put_to_sleep_twice() {
        let (mut tabs, ids, base) = tabs_idle(2);
        tabs.update(ids[0], |t| t.state = TabState::Sleeping);
        assert!(
            tabs.due(base + 10 * MIN, Some(5 * MIN), Some(30 * MIN))
                .is_empty()
        );
        assert_eq!(
            tabs.due(base + 31 * MIN, Some(5 * MIN), Some(30 * MIN)),
            [(ids[0], Idle::Discard)]
        );
    }

    #[test]
    fn discarded_tabs_are_never_due_again() {
        let (mut tabs, ids, base) = tabs_idle(2);
        assert!(tabs.discard(ids[0]));
        assert!(
            tabs.due(base + 99 * MIN, Some(5 * MIN), Some(30 * MIN))
                .is_empty()
        );
    }

    #[test]
    fn a_disabled_limit_never_fires() {
        let (tabs, _, base) = tabs_idle(2);
        assert!(tabs.due(base + 99 * MIN, None, None).is_empty());
        assert_eq!(tabs.due(base + 99 * MIN, Some(5 * MIN), None).len(), 1);
        assert_eq!(tabs.due(base + 99 * MIN, None, Some(30 * MIN)).len(), 1);
    }

    #[test]
    fn the_idle_clock_starts_when_a_tab_stops_being_active() {
        let (mut tabs, ids, _) = tabs_idle(2);
        tabs.activate(ids[0]); // ids[1] sai agora
        let after = Instant::now();
        let due = tabs.due(after + 6 * MIN, Some(5 * MIN), None);
        assert_eq!(due, [(ids[1], Idle::Sleep)]);
        // E a que acabou de voltar a ser ativa não conta mais como ociosa.
        tabs.activate(ids[1]);
        assert!(
            tabs.due(after + 6 * MIN, Some(5 * MIN), None)
                .iter()
                .all(|(id, _)| *id != ids[1])
        );
    }

    #[test]
    fn touching_a_tab_postpones_it() {
        let (mut tabs, ids, base) = tabs_idle(2);
        tabs.touch(ids[0], base + 10 * MIN);
        let due = tabs.due(base + 12 * MIN, Some(5 * MIN), None);
        assert!(due.is_empty(), "tocada há 2 min: {due:?}");
    }

    #[test]
    fn discard_refuses_the_active_tab_and_clears_webview_only_state() {
        let (mut tabs, ids, _) = tabs_idle(2);
        assert!(!tabs.discard(ids[1]), "a ativa não se descarta");
        tabs.update(ids[0], |t| {
            t.can_go_back = true;
            t.loading = true;
            t.error = Some("x".into());
            t.title = "Título".into();
        });
        assert!(tabs.discard(ids[0]));
        let tab = tabs.get(ids[0]).unwrap();
        assert_eq!(tab.state, TabState::Suspended);
        assert!(!tab.can_go_back && !tab.loading && tab.error.is_none());
        assert_eq!(tab.title, "Título", "título e URL ficam");
        assert!(!tabs.discard(ids[0]), "já descartada");
        assert!(!tabs.discard(999));
    }

    #[test]
    fn sleeping_state_survives_activation_of_others() {
        let (mut tabs, ids, _) = tabs_idle(2);
        tabs.update(ids[0], |t| t.state = TabState::Sleeping);
        tabs.activate(ids[1]);
        assert_eq!(tabs.get(ids[0]).unwrap().state, TabState::Sleeping);
        tabs.activate(ids[0]);
        assert_eq!(tabs.get(ids[0]).unwrap().state, TabState::Active);
    }

    #[test]
    fn closing_forgets_the_idle_clock() {
        let (mut tabs, ids, base) = tabs_idle(3);
        tabs.close(ids[0]);
        let due = tabs.due(base + 31 * MIN, Some(5 * MIN), Some(30 * MIN));
        assert!(due.iter().all(|(id, _)| *id != ids[0]));
    }

    #[test]
    fn suspended_state_survives_activation_of_others() {
        let (mut tabs, ids) = with(&["a", "b"]);
        tabs.update(ids[0], |t| t.state = TabState::Suspended);
        tabs.activate(ids[1]);
        assert_eq!(tabs.get(ids[0]).unwrap().state, TabState::Suspended);
    }
}
