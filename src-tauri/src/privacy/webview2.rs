//! Ganchos do WebView2 da privacidade: intercepta cada requisição de recurso (`WebResourceRequested`)
//! para bloquear anúncios/rastreadores e enviar `Sec-GPC`/`DNT`, e injeta `navigator.globalPrivacyControl`.

use tauri::{AppHandle, Manager, Runtime};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, ICoreWebView2,
    ICoreWebView2_2,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, WebResourceRequestedEventHandler,
    take_pwstr,
};
use windows::Win32::System::Com::IStream;
use windows_core::{Interface, PWSTR, w};

use super::Privacy;
use crate::tabs::{self, model::TabId};

/// Script que expõe o sinal de Global Privacy Control às páginas.
const GPC_SCRIPT: &str = "try{Object.defineProperty(Navigator.prototype,'globalPrivacyControl',\
{get:()=>true,configurable:true,enumerable:true})}catch(e){}";

/// Liga o filtro de requisições e o script de GPC na webview da aba `id`.
///
/// # Safety
/// Chamar na thread da UI, com `core` vivo.
pub unsafe fn attach<R: Runtime>(core: &ICoreWebView2, app: &AppHandle<R>, id: TabId) {
    let app = app.clone();
    // SAFETY: o contrato da função; o handler só toca nos argumentos que recebe.
    unsafe {
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let (Some(core), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let privacy = app.state::<Privacy>();
            let request = args.Request()?;

            if privacy.gpc_on()
                && let Ok(headers) = request.Headers()
            {
                let _ = headers.SetHeader(w!("Sec-GPC"), w!("1"));
                let _ = headers.SetHeader(w!("DNT"), w!("1"));
            }
            if !privacy.adblock_on() {
                return Ok(());
            }

            let mut uri = PWSTR::null();
            request.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            let mut source = PWSTR::null();
            core.Source(&mut source)?;
            let source = take_pwstr(source);

            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            args.ResourceContext(&mut context)?;
            // Documentos não são filtrados (ver `context_kind`).
            let kind = match context_kind(context.0) {
                Some(kind) => kind,
                None => return Ok(()),
            };
            if privacy.should_block(&uri, &source, kind)
                && let Ok(env) = core
                    .cast::<ICoreWebView2_2>()
                    .and_then(|core| core.Environment())
                && let Ok(response) =
                    env.CreateWebResourceResponse(None::<&IStream>, 403, w!("Blocked"), w!(""))
            {
                let _ = args.SetResponse(&response);
                tabs::update_tab(&app, id, |t| t.blocked = t.blocked.saturating_add(1));
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
        let _ = core.add_WebResourceRequested(&handler, &mut token);

        let script = windows_core::HSTRING::from(GPC_SCRIPT);
        let done =
            AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = core.AddScriptToExecuteOnDocumentCreated(&script, &done);
    }
}

/// Contexto do WebView2 → tipo de requisição do `adblock`. `None` = não filtrar.
///
/// Documentos (contexto 1) ficam de fora: o WebView2 não separa navegação de topo de iframe e
/// bloquear a navegação de topo quebraria páginas; o que o iframe carrega é filtrado normalmente.
fn context_kind(context: i32) -> Option<&'static str> {
    Some(match context {
        2 => "stylesheet",
        3 => "image",
        4 => "media",
        5 => "font",
        6 => "script",
        7 => "xhr",
        8 => "fetch",
        11 => "websocket",
        14 => "ping",
        9 | 10 | 12 | 13 | 15 | 16 => "other",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::context_kind;

    #[test]
    fn main_document_is_never_filtered() {
        assert_eq!(context_kind(1), None);
        assert_eq!(context_kind(6), Some("script"));
        assert_eq!(context_kind(0), None);
    }
}
