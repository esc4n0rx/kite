//! Geometria da janela: onde fica a área de conteúdo (a webview das páginas) dentro dela.
//!
//! A webview `shell` (UI do Kite) cobre a janela inteira, transparente; a `content` fica por cima,
//! no retângulo que sobra depois de descontar a barra superior. Tudo em pixels lógicos.

/// Altura da barra superior (semáforo + navegação + omnibox). Espelha `h-11` do `TitleBar`.
pub const TOP_BAR_HEIGHT: f64 = 44.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Retângulo da área de conteúdo para uma janela de `width` × `height` (lógicos).
pub fn content_rect(width: f64, height: f64) -> Rect {
    Rect {
        x: 0.0,
        y: TOP_BAR_HEIGHT.min(height),
        width: width.max(0.0),
        height: (height - TOP_BAR_HEIGHT).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_sits_below_the_top_bar() {
        let rect = content_rect(1200.0, 780.0);
        assert_eq!(rect.y, TOP_BAR_HEIGHT);
        assert_eq!(rect.height, 780.0 - TOP_BAR_HEIGHT);
        assert_eq!(rect.width, 1200.0);
    }

    #[test]
    fn tiny_window_never_goes_negative() {
        let rect = content_rect(100.0, 10.0);
        assert_eq!(rect.height, 0.0);
        assert_eq!(rect.y, 10.0);
    }
}
