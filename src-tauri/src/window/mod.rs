//! Material da janela: Mica no Windows 11, Acrylic no Windows 10 e fundo sólido quando a
//! transparência não está disponível.
//!
//! A janela é sem moldura e transparente; o que aparece "atrás" da UI é decidido aqui e
//! informado ao frontend por [`window_chrome`], que ajusta o CSS (`data-material` / `data-corners`).

pub mod layout;

use serde::Serialize;
use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{
    LogicalPosition, LogicalSize, Manager, Runtime, State, WebviewUrl, Window, WindowEvent,
};

use crate::nav::{self, SHELL_LABEL};

/// Primeiro build do Windows 11, a partir do qual o DWM arredonda os cantos e aceita o Mica.
const WINDOWS_11_BUILD: u32 = 22_000;
/// Primeiro build do Windows 10 com acrylic via `SetWindowCompositionAttribute` (1803).
const ACRYLIC_MIN_BUILD: u32 = 17_134;
/// Tint escuro do acrylic do Windows 10 (RGBA). Pouco opaco: a UI já pinta `--bg-window` em cima.
#[cfg(windows)]
const ACRYLIC_TINT: (u8, u8, u8, u8) = (26, 26, 28, 90);

/// O que fica atrás do conteúdo da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMaterial {
    Mica,
    Acrylic,
    Solid,
}

/// Quem arredonda os cantos da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowCorners {
    /// O DWM do Windows 11.
    Native,
    /// O container raiz da UI (`border-radius`), sobre uma área transparente.
    Css,
    /// Sem arredondar: o acrylic do Windows 10 borra o retângulo inteiro, então um raio em CSS
    /// deixaria cantos borrados para fora do desenho.
    Square,
}

/// O que a UI precisa saber para pintar a janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WindowChrome {
    pub material: WindowMaterial,
    pub corners: WindowCorners,
}

/// Material pedido ao sistema, guardado para o frontend consultar.
pub struct ChromeState(pub WindowChrome);

/// Escolhe o material a partir do build do Windows (`None` fora do Windows ou se não deu para
/// ler) e de a transparência estar ligada nas configurações do sistema.
pub fn choose_material(build: Option<u32>, transparency_enabled: bool) -> WindowMaterial {
    match build {
        _ if !transparency_enabled => WindowMaterial::Solid,
        Some(b) if b >= WINDOWS_11_BUILD => WindowMaterial::Mica,
        Some(b) if b >= ACRYLIC_MIN_BUILD => WindowMaterial::Acrylic,
        _ => WindowMaterial::Solid,
    }
}

/// Cantos conforme o material realmente aplicado e a versão do sistema.
pub fn choose_corners(build: Option<u32>, material: WindowMaterial) -> WindowCorners {
    match (build, material) {
        (Some(b), _) if b >= WINDOWS_11_BUILD => WindowCorners::Native,
        (_, WindowMaterial::Acrylic) => WindowCorners::Square,
        _ => WindowCorners::Css,
    }
}

/// Aplica o material e devolve o que de fato ficou (cai para sólido se o sistema recusar).
#[cfg(windows)]
pub fn apply<R: Runtime>(window: &Window<R>) -> WindowChrome {
    let build = windows_build();
    let wanted = choose_material(build, transparency_enabled());
    let applied = match wanted {
        WindowMaterial::Mica => window_vibrancy::apply_mica(window, Some(true)),
        WindowMaterial::Acrylic => window_vibrancy::apply_acrylic(window, Some(ACRYLIC_TINT)),
        WindowMaterial::Solid => Ok(()),
    };
    let material = match applied {
        Ok(()) => wanted,
        Err(error) => {
            eprintln!("material indisponível ({wanted:?}): {error}; usando fundo sólido");
            WindowMaterial::Solid
        }
    };
    WindowChrome {
        material,
        corners: choose_corners(build, material),
    }
}

/// Fora do Windows não há Mica/Acrylic: fundo sólido e cantos pelo CSS.
#[cfg(not(windows))]
pub fn apply<R: Runtime>(_window: &Window<R>) -> WindowChrome {
    WindowChrome {
        material: WindowMaterial::Solid,
        corners: WindowCorners::Css,
    }
}

/// Número do build do Windows (`CurrentBuildNumber`), ex.: 22631.
#[cfg(windows)]
fn windows_build() -> Option<u32> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};

    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ)
        .ok()?
        .get_value::<String, _>("CurrentBuildNumber")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// "Efeitos de transparência" de Configurações → Personalização → Cores (ligado por padrão).
#[cfg(windows)]
fn transparency_enabled() -> bool {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            KEY_READ,
        )
        .and_then(|key| key.get_value::<u32, _>("EnableTransparency"))
        .map_or(true, |value| value != 0)
}

/// Tamanho da área cliente da janela em pixels lógicos.
fn logical_size<R: Runtime>(window: &Window<R>) -> tauri::Result<LogicalSize<f64>> {
    Ok(window.inner_size()?.to_logical(window.scale_factor()?))
}

/// Reposiciona as webviews: `shell` cobre a janela; `content` ocupa o que sobra abaixo da barra.
pub fn relayout<R: Runtime>(window: &Window<R>) -> tauri::Result<()> {
    let size = logical_size(window)?;
    if let Some(shell) = window.get_webview(SHELL_LABEL) {
        shell.set_position(LogicalPosition::new(0.0, 0.0))?;
        shell.set_size(size)?;
    }
    if let Some(content) = window.get_webview(nav::CONTENT_LABEL) {
        let rect = layout::content_rect(size.width, size.height);
        content.set_position(LogicalPosition::new(rect.x, rect.y))?;
        content.set_size(LogicalSize::new(rect.width, rect.height))?;
    }
    Ok(())
}

/// Cria a janela principal (sem moldura, transparente) com a webview `shell` e a de conteúdo.
///
/// No Windows, `add_child` trava se chamado de um comando síncrono; aqui roda no `setup`.
pub fn setup<R: Runtime>(app: &tauri::App<R>) -> tauri::Result<()> {
    let window = WindowBuilder::new(app, "main")
        .title("Kite")
        .inner_size(1200.0, 780.0)
        .min_inner_size(720.0, 480.0)
        .center()
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .build()?;

    app.manage(ChromeState(apply(&window)));

    let size = logical_size(&window)?;
    window.add_child(
        WebviewBuilder::new(SHELL_LABEL, WebviewUrl::App("index.html".into())).transparent(true),
        LogicalPosition::new(0.0, 0.0),
        size,
    )?;
    let rect = layout::content_rect(size.width, size.height);
    nav::attach_content(&window, rect)?;

    let resized = window.clone();
    window.on_window_event(move |event| {
        let layout_changed = matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        );
        if layout_changed && let Err(error) = relayout(&resized) {
            eprintln!("relayout falhou: {error}");
        }
    });
    Ok(())
}

/// Como a janela foi pintada; a UI chama antes do primeiro render para não piscar.
#[tauri::command]
pub fn window_chrome(state: State<'_, ChromeState>) -> WindowChrome {
    state.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_11_uses_mica_and_native_corners() {
        let material = choose_material(Some(22_631), true);
        assert_eq!(material, WindowMaterial::Mica);
        assert_eq!(
            choose_corners(Some(22_631), material),
            WindowCorners::Native
        );
    }

    #[test]
    fn windows_10_uses_acrylic_with_square_corners() {
        let material = choose_material(Some(19_045), true);
        assert_eq!(material, WindowMaterial::Acrylic);
        assert_eq!(
            choose_corners(Some(19_045), material),
            WindowCorners::Square
        );
    }

    #[test]
    fn transparency_off_falls_back_to_solid_with_css_corners() {
        let material = choose_material(Some(19_045), false);
        assert_eq!(material, WindowMaterial::Solid);
        assert_eq!(choose_corners(Some(19_045), material), WindowCorners::Css);
    }

    #[test]
    fn unknown_system_is_solid() {
        assert_eq!(choose_material(None, true), WindowMaterial::Solid);
        assert_eq!(
            choose_corners(None, WindowMaterial::Solid),
            WindowCorners::Css
        );
    }
}
