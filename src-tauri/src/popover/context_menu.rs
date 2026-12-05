//! Menu de contexto das páginas: o WebView2 entrega os itens (copiar, colar, salvar...), o Kite
//! os desenha no overlay e devolve ao WebView2 o comando escolhido. A página continua sem IPC.

use std::cell::RefCell;
use std::collections::HashMap;

use tauri::{AppHandle, Runtime};
use webview2_com::ContextMenuRequestedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX,
    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO,
    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR, ICoreWebView2, ICoreWebView2_11,
    ICoreWebView2ContextMenuItem, ICoreWebView2ContextMenuRequestedEventArgs,
    ICoreWebView2Deferral,
};
use windows_core::{BOOL, Interface, PWSTR};

use super::menu::{self, MenuItem};
use crate::tabs::model::TabId;

type Pending = (
    ICoreWebView2ContextMenuRequestedEventArgs,
    ICoreWebView2Deferral,
);

thread_local! {
    /// Menus esperando a escolha. Objetos COM: só existem na thread da UI.
    static PENDING: RefCell<HashMap<TabId, Pending>> = RefCell::new(HashMap::new());
}

/// Nomes (estáveis entre idiomas) que o Kite renomeia: aqui "nova janela" abre uma aba.
const RENAMED: &[(&str, &str)] = &[
    ("openLinkInNewWindow", "Abrir link em nova aba"),
    ("back", "Voltar"),
    ("forward", "Avançar"),
    ("reload", "Recarregar"),
];

/// Tira o `&` das teclas de acesso do rótulo nativo (`&&` é um `&` de verdade).
fn clean_label(label: &str) -> String {
    label
        .replace("&&", "\u{0}")
        .replace('&', "")
        .replace('\u{0}', "&")
}

/// Remove separadores nas pontas e repetidos.
fn trim_separators(items: Vec<MenuItem>) -> Vec<MenuItem> {
    let mut out: Vec<MenuItem> = Vec::with_capacity(items.len());
    for item in items {
        if item.separator && out.last().is_none_or(|last| last.separator) {
            continue;
        }
        out.push(item);
    }
    if out.last().is_some_and(|last| last.separator) {
        out.pop();
    }
    out
}

unsafe fn text(read: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> String {
    let mut value = PWSTR::null();
    if read(&mut value).is_err() {
        return String::new();
    }
    webview2_com::take_pwstr(value)
}

/// Converte um item nativo; submenus ficam de fora (`None`).
unsafe fn convert(item: &ICoreWebView2ContextMenuItem) -> Option<MenuItem> {
    // SAFETY: `item` é válido durante o evento; os ponteiros apontam para locais.
    unsafe {
        let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default();
        item.Kind(&mut kind).ok()?;
        if kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR {
            return Some(MenuItem::separator());
        }
        if kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND
            && kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX
            && kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_RADIO
        {
            return None;
        }
        let mut id = 0i32;
        item.CommandId(&mut id).ok()?;
        let (mut enabled, mut checked) = (BOOL(1), BOOL(0));
        let _ = item.IsEnabled(&mut enabled);
        let _ = item.IsChecked(&mut checked);
        let name = text(|out| item.Name(out));
        let label = RENAMED
            .iter()
            .find(|(known, _)| *known == name)
            .map_or_else(
                || clean_label(&text(|out| item.Label(out))),
                |(_, label)| (*label).to_owned(),
            );
        Some(MenuItem {
            id,
            label,
            shortcut: text(|out| item.ShortcutKeyDescription(out)),
            enabled: enabled.as_bool(),
            checked: checked.as_bool(),
            separator: false,
        })
    }
}

unsafe fn items(args: &ICoreWebView2ContextMenuRequestedEventArgs) -> Vec<MenuItem> {
    let mut out = Vec::new();
    // SAFETY: `args` é válido durante o evento; os ponteiros apontam para locais.
    unsafe {
        let Ok(collection) = args.MenuItems() else {
            return out;
        };
        let mut count = 0u32;
        if collection.Count(&mut count).is_err() {
            return out;
        }
        for index in 0..count {
            if let Some(item) = collection
                .GetValueAtIndex(index)
                .ok()
                .and_then(|item| convert(&item))
            {
                out.push(item);
            }
        }
    }
    trim_separators(out)
}

/// Passa a desenhar o menu de contexto desta webview. Em runtimes sem a interface, fica o nativo.
pub unsafe fn attach<R: Runtime>(core: &ICoreWebView2, app: &AppHandle<R>, id: TabId) {
    let Ok(core) = core.cast::<ICoreWebView2_11>() else {
        return;
    };
    let app = app.clone();
    let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        // SAFETY: callback na thread da UI, com os argumentos vivos; o adiamento os mantém.
        unsafe {
            let items = items(&args);
            if items.is_empty() {
                return Ok(()); // menu nativo
            }
            let deferral = args.GetDeferral()?;
            args.SetHandled(true)?;
            let previous = PENDING.with(|p| p.borrow_mut().insert(id, (args.clone(), deferral)));
            if let Some((_, deferral)) = previous {
                let _ = deferral.Complete();
            }
            let app = app.clone();
            // Mover o overlay de dentro do callback travaria a thread da UI.
            tauri::async_runtime::spawn(async move { menu::show_page(&app, id, items) });
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: `core` é válido; o WebView2 mantém uma referência ao handler.
    let _ = unsafe { core.add_ContextMenuRequested(&handler, &mut token) };
}

/// Entrega ao WebView2 a escolha (`None` = fechou sem escolher).
pub fn complete<R: Runtime>(app: &AppHandle<R>, id: TabId, command: Option<i32>) {
    let result = app.run_on_main_thread(move || {
        let Some((args, deferral)) = PENDING.with(|p| p.borrow_mut().remove(&id)) else {
            return;
        };
        // SAFETY: thread da UI, onde os objetos foram criados.
        unsafe {
            if let Some(command) = command {
                let _ = args.SetSelectedCommandId(command);
            }
            let _ = deferral.Complete();
        }
    });
    if let Err(error) = result {
        eprintln!("não consegui concluir o menu da página: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_key_markers_are_removed() {
        assert_eq!(clean_label("&Copiar"), "Copiar");
        assert_eq!(clean_label("Busca && troca"), "Busca & troca");
    }

    #[test]
    fn separators_are_collapsed() {
        let sep = MenuItem::separator;
        let out = trim_separators(vec![
            sep(),
            MenuItem::new(1, "a"),
            sep(),
            sep(),
            MenuItem::new(2, "b"),
            sep(),
        ]);
        let shape: Vec<bool> = out.iter().map(|i| i.separator).collect();
        assert_eq!(shape, [false, true, false]);
    }
}
