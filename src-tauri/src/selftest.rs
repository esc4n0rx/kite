//! Autoteste das abas, **só em builds de debug** e só com `KITE_SELFTEST=1`.
//!
//! Percorre o critério de aceite da T03 (10 abas, troca rápida, `window.open`, fechar sem vazar
//! webviews) e imprime `MARK:<fase>` / `RESULT:<texto>` no stderr. Quem mede RAM e processos é
//! um script externo que espera cada `MARK` (ver `docs/PERFORMANCE.md`).

use std::thread::sleep;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};

use crate::tabs::{self, TAB_PREFIX};

const SITES: [&str; 9] = [
    "https://example.com/",
    "https://example.org/",
    "https://www.wikipedia.org/",
    "https://github.com/",
    "https://www.google.com/",
    "https://developer.mozilla.org/",
    "https://news.ycombinator.com/",
    "https://www.rust-lang.org/",
    "https://duckduckgo.com/",
];

/// Quantas webviews de aba existem de fato (não o que o modelo diz).
fn webview_count<R: Runtime>(app: &AppHandle<R>) -> usize {
    app.webviews()
        .keys()
        .filter(|label| label.starts_with(TAB_PREFIX))
        .count()
}

fn mark(name: &str) {
    eprintln!("MARK:{name}");
    // Tempo para o medidor externo amostrar.
    sleep(Duration::from_secs(4));
}

fn result(text: String) {
    eprintln!("RESULT:{text}");
}

/// `KITE_SELFTEST=popup`: abre um site e mostra o dropdown do omnibox por cima dele, para conferir
/// (por captura de tela) a ordem das janelas e os cantos do overlay.
fn run_popup<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        sleep(Duration::from_secs(6));
        let _ = tabs::open_tab(&app, "https://github.com/".to_owned());
        sleep(Duration::from_secs(10));
        let Some(window) = app.get_window("main") else {
            return;
        };
        let anchor = crate::omnibox::popup::Anchor {
            x: 400.0,
            y: 40.0,
            width: 560.0,
        };
        let shown = crate::omnibox::popup::omnibox_update(
            app.clone(),
            window,
            "git".to_owned(),
            1,
            anchor,
        );
        result(format!("popup: {shown:?}"));
        eprintln!("MARK:popup-shown");
        sleep(Duration::from_secs(90));
    });
}

pub fn run<R: Runtime>(app: AppHandle<R>) {
    if std::env::var("KITE_SELFTEST").as_deref() == Ok("popup") {
        return run_popup(app);
    }
    std::thread::spawn(move || {
        sleep(Duration::from_secs(8));
        mark("baseline-1-aba");
        result(format!("webviews={}", webview_count(&app)));

        for url in SITES {
            if let Err(error) = tabs::open_tab(&app, url.to_owned()) {
                result(format!("erro ao abrir {url}: {error}"));
            }
            sleep(Duration::from_millis(400));
        }
        sleep(Duration::from_secs(20)); // deixa as páginas carregarem
        mark("10-abas");
        result(format!("webviews={}", webview_count(&app)));

        // Troca de abas: custo de `activate` (mostrar/ocultar + foco + evento).
        let ids: Vec<_> = app.state::<tabs::TabManager>().list_ids();
        let mut samples = Vec::new();
        for _ in 0..5 {
            for id in &ids {
                let start = Instant::now();
                tabs::activate(&app, *id);
                samples.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        samples.sort_by(f64::total_cmp);
        let avg = samples.iter().sum::<f64>() / samples.len() as f64;
        let p95 = samples[(samples.len() as f64 * 0.95) as usize - 1];
        result(format!(
            "troca: n={} media={avg:.1}ms p95={p95:.1}ms max={:.1}ms",
            samples.len(),
            samples.last().copied().unwrap_or_default()
        ));

        // `window.open` deve virar uma nova aba.
        let before = webview_count(&app);
        if let Ok((_, webview)) = tabs::active_webview(&app) {
            let _ = webview.eval("window.open('https://example.net/', '_blank')");
        }
        sleep(Duration::from_secs(5));
        result(format!(
            "window.open: webviews {before} -> {}",
            webview_count(&app)
        ));
        mark("apos-window-open");

        // Fecha tudo menos uma aba; as webviews precisam sumir de verdade.
        while app.state::<tabs::TabManager>().list_ids().len() > 1 {
            tabs::close_active(&app);
            sleep(Duration::from_millis(300));
        }
        sleep(Duration::from_secs(6));
        result(format!(
            "apos fechar: webviews={} (esperado 1)",
            webview_count(&app)
        ));
        mark("1-aba-final");
        eprintln!("MARK:DONE");
    });
}
