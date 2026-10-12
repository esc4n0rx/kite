//! Modelo das abas: lista ordenada, aba ativa e pilha de fechadas. Lógica pura, sem webviews.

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
    /// Webview suspensa para poupar RAM (a T06 implementa; o modelo já a representa).
    #[allow(dead_code)] // criada pela suspensão de abas (T06)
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

#[derive(Debug, Default)]
pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    closed: Vec<ClosedTab>,
    next_id: TabId,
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

    /// Cria uma aba logo à direita da ativa (ou no fim) e a torna ativa.
    pub fn open(&mut self, url: String) -> TabId {
        let index = self
            .active
            .and_then(|id| self.index_of(id))
            .map_or(self.tabs.len(), |i| i + 1);
        self.open_at(url, index)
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
        for tab in &mut self.tabs {
            tab.state = match (tab.id == id, tab.state) {
                (true, _) => TabState::Active,
                (false, TabState::Suspended) => TabState::Suspended,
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
        if !tab.url.is_empty() {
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

    #[test]
    fn suspended_state_survives_activation_of_others() {
        let (mut tabs, ids) = with(&["a", "b"]);
        tabs.update(ids[0], |t| t.state = TabState::Suspended);
        tabs.activate(ids[1]);
        assert_eq!(tabs.get(ids[0]).unwrap().state, TabState::Suspended);
    }
}
