//! Geometria da janela: onde fica a área de conteúdo (a webview das páginas) dentro dela.
//!
//! A webview `shell` (UI do Kite) cobre a janela inteira, transparente; as abas ficam por cima,
//! no retângulo que sobra depois de descontar a barra de título e a sidebar. Tudo em pixels lógicos.

/// Altura da barra de título (semáforo + navegação + omnibox). Espelha `h-[44px]` do `TitleBar`.
pub const TITLE_BAR_HEIGHT: f64 = 44.0;
/// Largura da sidebar fixa (expandida). Espelha `w-[220px]` da `Sidebar`.
pub const SIDEBAR_WIDTH: f64 = 220.0;
/// Largura da sidebar colapsada (só ícones). Espelha `w-[56px]` da `Sidebar`.
pub const SIDEBAR_COLLAPSED_WIDTH: f64 = 56.0;
/// Altura da barra de favoritos (opcional). Espelha `h-[32px]` da `BookmarksBar`.
pub const BOOKMARKS_BAR_HEIGHT: f64 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Largura que a sidebar ocupa no momento.
pub fn sidebar_width(collapsed: bool) -> f64 {
    if collapsed {
        SIDEBAR_COLLAPSED_WIDTH
    } else {
        SIDEBAR_WIDTH
    }
}

/// Curva da animação da sidebar (`cubic-bezier(0.215, 0.61, 0.355, 1)` no CSS), `t` em 0..=1.
pub fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Retângulo da área de conteúdo para uma janela de `width` × `height` (lógicos): à direita da
/// sidebar e abaixo da barra de título.
pub fn content_rect(width: f64, height: f64, sidebar: f64) -> Rect {
    area(width, height, sidebar, TITLE_BAR_HEIGHT)
}

/// Área à direita de `left` e abaixo de `top`; com `0, 0`, a janela inteira (modo foco).
pub fn area(width: f64, height: f64, left: f64, top: f64) -> Rect {
    let x = left.min(width).max(0.0);
    Rect {
        x,
        y: top.min(height),
        width: (width - x).max(0.0),
        height: (height - top).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_sits_right_of_sidebar_and_below_title_bar() {
        let rect = content_rect(1200.0, 780.0, SIDEBAR_WIDTH);
        assert_eq!(rect.x, SIDEBAR_WIDTH);
        assert_eq!(rect.y, TITLE_BAR_HEIGHT);
        assert_eq!(rect.width, 1200.0 - SIDEBAR_WIDTH);
        assert_eq!(rect.height, 780.0 - TITLE_BAR_HEIGHT);
    }

    #[test]
    fn collapsed_sidebar_gives_more_room() {
        let open = content_rect(1000.0, 700.0, sidebar_width(false));
        let closed = content_rect(1000.0, 700.0, sidebar_width(true));
        assert!(closed.width > open.width);
        assert_eq!(closed.x, SIDEBAR_COLLAPSED_WIDTH);
    }

    #[test]
    fn easing_starts_at_zero_ends_at_one_and_never_overshoots() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert_eq!(ease_out_cubic(2.0), 1.0);
    }

    #[test]
    fn tiny_window_never_goes_negative() {
        let rect = content_rect(100.0, 10.0, SIDEBAR_WIDTH);
        assert_eq!(rect.width, 0.0);
        assert_eq!(rect.height, 0.0);
        assert_eq!(rect.y, 10.0);
    }
}
