//! Material da janela: Mica no Windows 11, Acrylic no Windows 10 e fundo sólido quando a
//! transparência não está disponível.
//!
//! A janela é sem moldura e transparente; o que aparece "atrás" da UI é decidido aqui e
//! informado ao frontend por [`window_chrome`], que ajusta o CSS (`data-material` / `data-corners`).

pub mod layout;
pub mod view;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{
    LogicalPosition, LogicalSize, Manager, Runtime, State, WebviewUrl, Window, WindowEvent,
};

use crate::nav::SHELL_LABEL;
use crate::omnibox::{SearchEngine, SearchEngineState};
use crate::settings::{AppearanceState, ThemeChoice};
use crate::storage::{Db, settings};
use crate::tabs::{self, TabManager};

/// Largura atual da sidebar (muda quadro a quadro durante a animação). A UI informa o estado
/// desejado; quem persiste é a T05.
pub struct SidebarState {
    collapsed: AtomicBool,
    width: Mutex<f64>,
    /// Cada pedido novo invalida a animação em andamento.
    generation: AtomicU64,
}

impl SidebarState {
    pub fn new(collapsed: bool) -> Self {
        Self {
            collapsed: AtomicBool::new(collapsed),
            width: Mutex::new(layout::sidebar_width(collapsed)),
            generation: AtomicU64::new(0),
        }
    }

    fn width(&self) -> f64 {
        *self.width.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_width(&self, width: f64) {
        *self.width.lock().unwrap_or_else(|e| e.into_inner()) = width;
    }
}

/// Duração da animação de colapsar/expandir. A `Sidebar.svelte` usa a mesma (`duration-200`).
const SIDEBAR_ANIMATION: Duration = Duration::from_millis(200);
/// Intervalo entre quadros (~120 Hz; o WebView2 aceita menos, e sobra folga).
const FRAME: Duration = Duration::from_millis(8);

/// A sidebar está colapsada? (a UI pergunta antes do primeiro render, para não piscar)
#[tauri::command]
pub fn sidebar_collapsed(state: State<'_, SidebarState>) -> bool {
    state.collapsed.load(Ordering::Relaxed)
}

/// Retângulo atual das páginas, considerando o tamanho da janela e a sidebar.
pub fn current_content_rect<R: Runtime>(window: &Window<R>) -> tauri::Result<layout::Rect> {
    let size = logical_size(window)?;
    let app = window.app_handle();
    if view::chrome_hidden(app) {
        return Ok(layout::area(size.width, size.height, 0.0, 0.0));
    }
    let sidebar = window.state::<SidebarState>().width();
    if app.state::<AppearanceState>().get().bookmarks_bar {
        let top = layout::TITLE_BAR_HEIGHT + layout::BOOKMARKS_BAR_HEIGHT;
        return Ok(layout::area(size.width, size.height, sidebar, top));
    }
    Ok(layout::content_rect(size.width, size.height, sidebar))
}

/// Label da janela principal.
pub const MAIN_LABEL: &str = "main";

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
        WindowMaterial::Mica => window_vibrancy::apply_mica(window, None),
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

/// Aplica o tema à janela (o Mica e o `prefers-color-scheme` das webviews acompanham).
pub fn apply_theme<R: Runtime>(app: &tauri::AppHandle<R>, theme: ThemeChoice) {
    app.set_theme(theme.window_theme());
}

/// As animações do Windows estão ligadas? (equivale ao `prefers-reduced-motion` da UI)
#[cfg(windows)]
fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut enabled = windows_core::BOOL(1);
    // SAFETY: o ponteiro aponta para um BOOL local, o tipo que esta consulta escreve.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_err() || enabled.as_bool()
}

#[cfg(not(windows))]
fn animations_enabled() -> bool {
    true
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

/// Reposiciona as webviews: `shell` cobre a janela; as abas ocupam o que sobra abaixo da barra.
pub fn relayout<R: Runtime>(window: &Window<R>) -> tauri::Result<()> {
    let size = logical_size(window)?;
    if let Some(shell) = window.get_webview(SHELL_LABEL) {
        shell.set_position(LogicalPosition::new(0.0, 0.0))?;
        shell.set_size(size)?;
    }
    tabs::relayout_tabs(window.app_handle(), current_content_rect(window)?)
}

/// Cria a janela principal (sem moldura, transparente) com a webview `shell` e a primeira aba.
///
/// No Windows, `add_child` trava se chamado de um comando síncrono; aqui roda no `setup`.
pub fn setup<R: Runtime>(app: &tauri::App<R>) -> tauri::Result<()> {
    let window = WindowBuilder::new(app, MAIN_LABEL)
        .title("Kite")
        .inner_size(1200.0, 780.0)
        .min_inner_size(720.0, 480.0)
        .center()
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .build()?;
    crate::startup_phase("janela criada");

    app.manage(ChromeState(apply(&window)));
    crate::startup_phase("material aplicado");

    let size = logical_size(&window)?;
    let (collapsed, engine) = app
        .state::<Db>()
        .with(|c| {
            Ok((
                settings::get_bool(c, settings::SIDEBAR_COLLAPSED)?.unwrap_or(false),
                settings::get(c, settings::SEARCH_ENGINE)?
                    .and_then(|id| SearchEngine::from_id(&id))
                    .unwrap_or_default(),
            ))
        })
        .unwrap_or_default();
    let appearance = AppearanceState::load(&app.state::<Db>());
    apply_theme(app.handle(), appearance.get().theme);
    app.manage(appearance);
    app.manage(view::ViewState::default());
    app.manage(crate::onboarding::Onboarding::load(&app.state::<Db>()));
    app.manage(crate::shortcuts::KeymapState::load(&app.state::<Db>()));
    app.manage(crate::popover::menu::MenuState::default());
    app.manage(SidebarState::new(collapsed));
    app.manage(SearchEngineState::new(engine));
    app.manage(TabManager::default());
    app.manage(crate::omnibox::popup::PopupMeta::default());
    app.manage(tabs::load_timers(&app.state::<Db>()));
    tabs::start_watcher(app.handle().clone());

    window.add_child(
        crate::with_webview_args(
            WebviewBuilder::new(SHELL_LABEL, WebviewUrl::App("index.html".into()))
                .transparent(true),
        ),
        LogicalPosition::new(0.0, 0.0),
        size,
    )?;
    crate::startup_phase("webview shell criada");

    // A UI do shell só consegue pintar quando a thread principal fica livre. A primeira aba e o
    // overlay (cada webview custa dezenas a centenas de ms) são criados logo depois, numa thread
    // própria: `add_child` só trava se chamado da principal (ver `tabs`).
    let handle = app.handle().clone();
    let overlay_window = window.clone();
    std::thread::spawn(move || {
        if let Err(error) = tabs::restore_or_open(&handle) {
            eprintln!("não consegui abrir a primeira aba: {error}");
        }
        crate::startup_phase("primeira aba criada");
        if let Err(error) = crate::omnibox::popup::attach(&overlay_window) {
            eprintln!("não consegui criar o overlay: {error}");
        }
        crate::startup_phase("overlay criado");
        let smartscreen = crate::privacy::smartscreen::enabled(&handle);
        crate::privacy::smartscreen::apply_to_all(&handle, smartscreen);
    });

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

/// A UI colapsou ou expandiu a sidebar. Com `animate`, a página acompanha a largura em
/// quadros (mesma duração e curva do CSS); sem, vai direto (restauração ao abrir o app).
#[tauri::command]
pub fn set_sidebar_collapsed<R: Runtime>(
    window: Window<R>,
    state: State<'_, SidebarState>,
    db: State<'_, Db>,
    collapsed: bool,
    animate: bool,
) {
    state.collapsed.store(collapsed, Ordering::Relaxed);
    if let Err(error) = db.with(|c| settings::set_bool(c, settings::SIDEBAR_COLLAPSED, collapsed)) {
        eprintln!("não consegui salvar a sidebar: {error}");
    }
    let target = layout::sidebar_width(collapsed);
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    if !animate || !animations_enabled() {
        state.set_width(target);
        if let Err(error) = relayout(&window) {
            eprintln!("relayout falhou: {error}");
        }
        return;
    }
    let from = state.width();
    // Thread própria: cada quadro espera a thread principal e o comando não pode bloqueá-la.
    std::thread::spawn(move || {
        let state = window.state::<SidebarState>();
        let start = Instant::now();
        loop {
            if state.generation.load(Ordering::SeqCst) != generation {
                return; // outro pedido assumiu
            }
            let t = (start.elapsed().as_secs_f64() / SIDEBAR_ANIMATION.as_secs_f64()).min(1.0);
            state.set_width(from + (target - from) * layout::ease_out_cubic(t));
            let result = if t < 1.0 {
                // Durante o movimento só a aba visível importa; as ocultas ficam para o fim.
                current_content_rect(&window)
                    .and_then(|rect| tabs::relayout_active(window.app_handle(), rect))
            } else {
                relayout(&window)
            };
            if let Err(error) = result {
                eprintln!("relayout falhou: {error}");
            }
            if t >= 1.0 {
                return;
            }
            std::thread::sleep(FRAME);
        }
    });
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
