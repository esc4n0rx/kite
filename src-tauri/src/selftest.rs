//! Autoteste e benchmarks, **só em builds de debug ou com a feature `bench`** e só com
//! `KITE_SELFTEST` definida. Com `KITE_SELFTEST_LOG=<arquivo>` as linhas também vão para o arquivo
//! (release não tem console).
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

/// Escreve a linha no stderr e, se `KITE_SELFTEST_LOG` existir, no arquivo.
fn emit(line: &str) {
    use std::io::Write;
    eprintln!("{line}");
    if let Some(path) = std::env::var_os("KITE_SELFTEST_LOG")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

fn mark(name: &str) {
    emit(&format!("MARK:{name}"));
    // Tempo para o medidor externo amostrar.
    sleep(Duration::from_secs(4));
}

fn result(text: String) {
    emit(&format!("RESULT:{text}"));
}

/// Uma fase do startup, com o tempo desde o início do processo.
pub fn note_phase(name: &str, elapsed: Duration) {
    result(format!("fase {name}: {elapsed:?}"));
}

/// Fim do `setup` (janela, banco e primeira aba criados).
pub fn note_setup(elapsed: Duration) {
    result(format!("setup concluído em {elapsed:?}"));
}

/// Primeira vez que a UI pintou: registra o tempo desde o início do processo.
pub fn note_shell_ready(elapsed: Duration) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| result(format!("shell pronto em {elapsed:?}")));
}

/// `KITE_SELFTEST=bench`: os cenários de memória do `docs/PERFORMANCE.md` numa execução só
/// (vazio, 1 aba em página simples, 10 abas), com um `MARK` por cenário para o medidor externo.
fn run_bench<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        sleep(Duration::from_secs(8));
        mark("s1-vazio");

        if let Ok((_, webview)) = tabs::active_webview(&app)
            && let Ok(url) = "https://example.com/".parse()
        {
            let _ = webview.navigate(url);
        }
        sleep(Duration::from_secs(8));
        mark("s2-1-aba");

        for url in SITES {
            let _ = tabs::open_tab(&app, url.to_owned());
            sleep(Duration::from_millis(400));
        }
        sleep(Duration::from_secs(20));
        result(format!("abas={}", webview_count(&app)));
        mark("s3-10-abas");

        // s4: 10 abas com 8 em espera (TrySuspend); a ativa e mais uma ficam acordadas.
        let ids = app.state::<tabs::TabManager>().list_ids();
        let sleepers: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| Some(*id) != app.state::<tabs::TabManager>().active_id())
            .take(8)
            .collect();
        for id in &sleepers {
            tabs::lifecycle::sleep_tab(&app, *id);
        }
        sleep(Duration::from_secs(10));
        let sleeping = tabs::list(&app)
            .iter()
            .filter(|t| format!("{:?}", t.state) == "Sleeping")
            .count();
        result(format!("em espera={sleeping} (esperado 8)"));
        mark("s4-8-em-espera");

        // s5: as mesmas 8 descartadas (webview destruída).
        for id in &sleepers {
            tabs::lifecycle::discard_tab(&app, *id);
        }
        sleep(Duration::from_secs(8));
        result(format!("webviews vivas={}", webview_count(&app)));
        mark("s5-8-descartadas");

        emit("MARK:DONE");
        app.exit(0);
    });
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
        let shown =
            crate::omnibox::popup::omnibox_update(app.clone(), window, "git".to_owned(), 1, anchor);
        result(format!("popup: {shown:?}"));
        eprintln!("MARK:popup-shown");
        sleep(Duration::from_secs(90));
    });
}

/// `KITE_SELFTEST=persist1`: abre abas, cria um favorito e encerra o app (grava no banco).
fn run_persist1<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        sleep(Duration::from_secs(5));
        for url in [
            "https://example.com/",
            "https://www.wikipedia.org/",
            "https://github.com/",
        ] {
            let _ = tabs::open_tab(&app, url.to_owned());
            sleep(Duration::from_secs(6));
        }
        let ids = app.state::<tabs::TabManager>().list_ids();
        tabs::activate(&app, ids[1]); // a ativa salva é a do meio
        sleep(Duration::from_secs(3));
        result(format!(
            "favorito: {:?}",
            crate::favorites::toggle_active(&app)
        ));
        result(format!(
            "abas={} webviews={}",
            ids.len(),
            webview_count(&app)
        ));
        sleep(Duration::from_secs(2));
        eprintln!("MARK:persist1-done");
        app.exit(0);
    });
}

/// `KITE_SELFTEST=persist2`: confere o que `persist1` deixou no banco.
fn run_persist2<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        sleep(Duration::from_secs(4));
        let list = tabs::list(&app);
        let states: Vec<String> = list.iter().map(|t| format!("{:?}", t.state)).collect();
        result(format!(
            "restaurou abas={} webviews={} estados={states:?}",
            list.len(),
            webview_count(&app)
        ));
        result(format!(
            "urls={:?}",
            list.iter().map(|t| t.url.as_str()).collect::<Vec<_>>()
        ));
        result(format!(
            "favicons nas abas: {:?}",
            list.iter().map(|t| t.favicon.is_some()).collect::<Vec<_>>()
        ));

        let bar = crate::favorites::bookmarks_bar(app.clone());
        result(format!(
            "favoritos={} entradas_na_barra={} fora_da_barra={}",
            bar.urls.len(),
            bar.entries.len(),
            bar.hidden
        ));

        let db = app.state::<crate::storage::Db>();
        let found = db
            .with(|c| crate::storage::history::search(c, "wikipedia", 5))
            .unwrap_or_default();
        result(format!("historico wikipedia: {} item(ns)", found.len()));
        result(format!(
            "autocomplete 'wiki' -> {:?}, 'exa' -> {:?}",
            db.with(|c| crate::storage::history::complete_host(c, "wiki"))
                .ok()
                .flatten(),
            db.with(|c| crate::storage::history::complete_host(c, "exa"))
                .ok()
                .flatten()
        ));

        // Ativar uma aba suspensa cria a webview dela agora.
        if let Some(sleeping) = list
            .iter()
            .find(|t| format!("{:?}", t.state) == "Suspended")
        {
            let before = webview_count(&app);
            tabs::activate(&app, sleeping.id);
            sleep(Duration::from_secs(3));
            result(format!(
                "ativar suspensa: webviews {before} -> {}",
                webview_count(&app)
            ));
        }
        eprintln!("MARK:persist2-done");
        app.exit(0);
    });
}

/// `KITE_SELFTEST=history` (com `KITE_DATA_DIR` temporário): clica nos botões da página de
/// histórico (apagar um item, apagar selecionados, limpar tudo) e confere o banco; também
/// confere que um `POST` sem token é recusado.
fn run_history<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        let db = app.state::<crate::storage::Db>().inner().clone();
        let total = || {
            db.with(|c| {
                crate::storage::history::query(c, &crate::storage::history::Filter::default(), 1, 0)
            })
            .map_or(0, |(_, n)| n)
        };
        let now = crate::storage::now_ms();
        db.with(|c| {
            for i in 0..30 {
                crate::storage::history::record_visit(
                    c,
                    &format!("https://site{i}.example.com/p"),
                    &format!("Página {i}"),
                    now - i64::from(i) * 86_400_000 / 2,
                )?;
            }
            Ok(())
        })
        .ok();
        sleep(Duration::from_secs(5));
        let _ = tabs::open_tab(&app, "kite://history".to_owned());
        sleep(Duration::from_secs(4));
        let eval = |js: &str| {
            if let Ok((_, webview)) = tabs::active_webview(&app) {
                let _ = webview.eval(js);
            }
            sleep(Duration::from_secs(2));
        };
        result(format!("inicial: {} itens", total()));

        eval("document.querySelector('li .x').click()");
        result(format!("apagar um item: {} (esperado 29)", total()));

        eval(
            "document.querySelectorAll('li input[type=checkbox]').forEach((c, i) => { if (i < 2) c.click(); });              document.getElementById('selection-delete').click()",
        );
        result(format!("apagar 2 selecionados: {} (esperado 27)", total()));

        eval(
            "fetch('/history/api/clear', {method:'POST', headers:{'content-type':'application/json'},              body: JSON.stringify({all:true})}).then(r => { document.title = 'sem-token:' + r.status; })",
        );
        let title = tabs::list(&app)
            .into_iter()
            .find(|t| t.title.starts_with("sem-token"))
            .map(|t| t.title);
        result(format!(
            "POST sem token: {title:?}, itens {} (esperado 403 e 27)",
            total()
        ));

        eval(
            "document.getElementById('site-clear'); document.querySelector('.chip[data-period=\"today\"]').click()",
        );
        eval(
            "document.getElementById('clear-toggle').click();              document.querySelector('input[name=clear][value=\"today\"]').click();              document.getElementById('clear-go').click();              setTimeout(() => document.getElementById('clear-go').click(), 300)",
        );
        result(format!("limpar 'hoje': {} itens restam", total()));

        eval(
            "document.getElementById('clear-toggle').click();              document.querySelector('input[name=clear][value=\"all\"]').click();              document.getElementById('clear-go').click();              setTimeout(() => document.getElementById('clear-go').click(), 300)",
        );
        result(format!("limpar tudo: {} (esperado 0)", total()));
        eprintln!("MARK:history-done");
        app.exit(0);
    });
}

/// `KITE_SELFTEST=bookmarks` (com `KITE_DATA_DIR` temporário): barra de 10, `Ctrl+D` com a barra
/// cheia, e o gerenciador (criar pasta, arrastar, mover por seletor, apagar pasta) clicando na
/// página de verdade.
fn run_bookmarks<R: Runtime>(app: AppHandle<R>) {
    use crate::storage::bookmarks as store;
    std::thread::spawn(move || {
        let db = app.state::<crate::storage::Db>().inner().clone();
        let tree = || db.with(store::tree).unwrap_or_default();
        db.with(|c| {
            for i in 0..12 {
                store::add(
                    c,
                    &format!("https://site{i}.example.com/"),
                    &format!("Site {i}"),
                    None,
                    i64::from(i),
                )?;
            }
            Ok(())
        })
        .ok();
        sleep(Duration::from_secs(5));
        let bar = crate::favorites::bookmarks_bar(app.clone());
        result(format!(
            "barra: entradas={} fora={} urls={} (esperado 10, 2, 12)",
            bar.entries.len(),
            bar.hidden,
            bar.urls.len()
        ));

        let _ = tabs::open_tab(&app, "https://example.com/".to_owned());
        sleep(Duration::from_secs(3));
        let toggled = crate::favorites::toggle_active(&app);
        let t = tree();
        let other = t.folders.iter().find(|f| f.name == store::OTHER_FOLDER);
        result(format!(
            "Ctrl+D com a barra cheia: {toggled:?}; pasta Outros={} com {} favorito(s) (esperado true, 1)",
            other.is_some(),
            other.map_or(0, |f| f.bookmarks.len())
        ));

        let _ = tabs::open_tab(&app, "kite://bookmarks".to_owned());
        sleep(Duration::from_secs(4));
        let eval = |js: &str| {
            if let Ok((_, webview)) = tabs::active_webview(&app) {
                let _ = webview.eval(js);
            }
            sleep(Duration::from_secs(2));
        };

        eval(
            "document.getElementById('new-folder').click(); \
             document.getElementById('folder-name').value = 'Teste'; \
             document.getElementById('folder-form').requestSubmit()",
        );
        result(format!(
            "criar pasta pelo formulário: {:?} (esperado Teste)",
            tree()
                .folders
                .iter()
                .map(|f| f.name.clone())
                .collect::<Vec<_>>()
        ));

        let before = tree().bookmarks.len();
        eval(
            "(() => { \
               const src = [...document.querySelectorAll('#tree > ul > li > .row')].find(r => r.dataset.kind === 'bookmark'); \
               const dst = [...document.querySelectorAll('.folder > .row')].find(r => r.querySelector('.t').textContent === 'Teste'); \
               const dt = new DataTransfer(); \
               const fire = (el, type, x, y) => el.dispatchEvent(new DragEvent(type, {bubbles: true, cancelable: true, dataTransfer: dt, clientX: x, clientY: y})); \
               const s = src.getBoundingClientRect(), d = dst.getBoundingClientRect(); \
               fire(src, 'dragstart', s.x + 5, s.y + 5); \
               fire(dst, 'dragover', d.x + 50, d.y + d.height / 2); \
               fire(dst, 'drop', d.x + 50, d.y + d.height / 2); \
               fire(src, 'dragend', 0, 0); \
             })()",
        );
        let t = tree();
        let test = t.folders.iter().find(|f| f.name == "Teste");
        result(format!(
            "arrastar para a pasta: Teste tem {} favorito(s), raiz foi de {before} para {} (esperado 1 e 11)",
            test.map_or(0, |f| f.bookmarks.len()),
            t.bookmarks.len()
        ));

        eval(
            "(() => { \
               const folder = [...document.querySelectorAll('.folder > .row')].find(r => r.querySelector('.t').textContent === 'Teste'); \
               const id = folder.parentElement.dataset.folderId; \
               const row = [...document.querySelectorAll('#tree > ul > li > .row')].find(r => r.dataset.kind === 'bookmark'); \
               const select = row.querySelector('select'); \
               select.value = id; \
               select.dispatchEvent(new Event('change')); \
             })()",
        );
        let t = tree();
        result(format!(
            "mover pelo seletor: Teste tem {} favorito(s) (esperado 2)",
            t.folders
                .iter()
                .find(|f| f.name == "Teste")
                .map_or(0, |f| f.bookmarks.len())
        ));

        eval(
            "fetch('/bookmarks/api/create_folder', {method:'POST', headers:{'content-type':'application/json'}, \
             body: JSON.stringify({name:'Invasor'})}).then(r => { document.title = 'sem-token:' + r.status; })",
        );
        let title = tabs::list(&app)
            .into_iter()
            .find(|t| t.title.starts_with("sem-token"))
            .map(|t| t.title);
        result(format!(
            "POST sem token: {title:?}, pasta Invasor existe={} (esperado 403 e false)",
            tree().folders.iter().any(|f| f.name == "Invasor")
        ));

        let total_before = {
            fn count(folders: &[store::FolderNode]) -> usize {
                folders
                    .iter()
                    .map(|f| f.bookmarks.len() + count(&f.folders))
                    .sum()
            }
            let t = tree();
            t.bookmarks.len() + count(&t.folders)
        };
        eval(
            "(() => { \
               const folder = [...document.querySelectorAll('.folder > .row')].find(r => r.querySelector('.t').textContent === 'Teste'); \
               const del = folder.querySelector('button.danger'); \
               del.click(); del.click(); \
             })()",
        );
        let t = tree();
        result(format!(
            "apagar pasta (dois cliques): existe={} ; favoritos {total_before} -> {} (esperado false e -2)",
            t.folders.iter().any(|f| f.name == "Teste"),
            {
                fn count(folders: &[store::FolderNode]) -> usize {
                    folders
                        .iter()
                        .map(|f| f.bookmarks.len() + count(&f.folders))
                        .sum()
                }
                t.bookmarks.len() + count(&t.folders)
            }
        ));
        eprintln!("MARK:bookmarks-done");
        app.exit(0);
    });
}

/// `KITE_SELFTEST=style` (com `KITE_DATA_DIR` temporário): lê, de dentro das páginas internas, a
/// fonte carregada e as cores dos controles nativos (dropdowns brancos no tema escuro).
fn run_style<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        let db = app.state::<crate::storage::Db>().inner().clone();
        db.with(|c| {
            crate::storage::bookmarks::create_folder(c, "Pasta", None)?;
            crate::storage::bookmarks::add(c, "https://a.example.com/", "A", None, 1)?;
            crate::storage::history::record_visit(c, "https://a.example.com/", "A", 1)?;
            Ok(())
        })
        .ok();
        sleep(Duration::from_secs(5));
        let probe = "(async () => { await document.fonts.ready; \
            const s = document.querySelector('select'); \
            const o = s && s.querySelector('option'); \
            const cs = (el) => el ? getComputedStyle(el) : null; \
            document.title = 'P|' + JSON.stringify({ \
              inter: document.fonts.check('13px \"Inter Variable\"'), \
              loaded: [...document.fonts].map(f => f.family + ':' + f.status), \
              body: cs(document.body).fontFamily.split(',')[0], \
              bodyBg: cs(document.body).backgroundColor, \
              selectBg: s ? cs(s).backgroundColor : null, \
              selectColor: s ? cs(s).color : null, \
              optionBg: o ? cs(o).backgroundColor : null, \
            }); })()";
        for url in [
            "kite://bookmarks",
            "kite://history",
            "",
            "http://localhost:1/",
        ] {
            let _ = tabs::open_tab(&app, url.to_owned());
            sleep(Duration::from_secs(4));
            if let Ok((_, webview)) = tabs::active_webview(&app) {
                let _ = webview.eval(probe);
            }
            sleep(Duration::from_secs(3));
            let title = tabs::list(&app)
                .into_iter()
                .rev()
                .find(|t| t.title.starts_with("P|"))
                .map(|t| t.title);
            result(format!("{url:?}: {title:?}"));
            if let Ok((id, _)) = tabs::active_webview(&app) {
                tabs::update_tab(&app, id, |t| t.title.clear());
            }
        }
        eprintln!("MARK:style-done");
        app.exit(0);
    });
}

/// `KITE_SELFTEST=sleep`: confere o ciclo de vida das abas (dormir, retomar, descartar,
/// recarregar) e a varredura automática com limites curtos
/// (`KITE_TAB_SLEEP_SECS`/`KITE_TAB_DISCARD_SECS`/`KITE_TAB_SWEEP_MS`).
fn run_sleep<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        let state_of = |id| {
            tabs::list(&app)
                .into_iter()
                .find(|t| t.id == id)
                .map_or_else(|| "nenhuma".to_owned(), |t| format!("{:?}", t.state))
        };
        sleep(Duration::from_secs(6));
        let first = app
            .state::<tabs::TabManager>()
            .active_id()
            .unwrap_or_default();
        let second = tabs::open_tab(&app, "https://example.com/".to_owned()).unwrap_or_default();
        let third =
            tabs::open_tab(&app, "https://www.wikipedia.org/".to_owned()).unwrap_or_default();
        sleep(Duration::from_secs(8));

        // 1) Dormir e retomar (com o harness sem timers automáticos aqui: chamada direta).
        tabs::lifecycle::sleep_tab(&app, second);
        sleep(Duration::from_secs(3));
        result(format!("dormir: {} (esperado Sleeping)", state_of(second)));
        tabs::activate(&app, second);
        sleep(Duration::from_secs(2));
        result(format!(
            "retomar ao ativar: {} (esperado Active)",
            state_of(second)
        ));

        // 2) A ativa nunca dorme nem é descartada.
        tabs::lifecycle::sleep_tab(&app, second);
        tabs::lifecycle::discard_tab(&app, second);
        sleep(Duration::from_secs(2));
        result(format!(
            "a ativa é poupada: {} (esperado Active)",
            state_of(second)
        ));

        // 3) Descartar libera a webview; ativar recria e recarrega.
        let before = webview_count(&app);
        tabs::lifecycle::discard_tab(&app, third);
        sleep(Duration::from_secs(2));
        result(format!(
            "descartar: {} e webviews {before} -> {} (esperado Suspended e -1)",
            state_of(third),
            webview_count(&app)
        ));
        tabs::activate(&app, third);
        sleep(Duration::from_secs(6));
        let title = tabs::list(&app)
            .into_iter()
            .find(|t| t.id == third)
            .map(|t| t.title);
        result(format!(
            "reativar descartada: {} e webviews {} ; título={title:?} (esperado Active, de volta e com título)",
            state_of(third),
            webview_count(&app)
        ));

        // 4) Varredura automática: com limites curtos, as abas ociosas dormem e depois somem.
        tabs::activate(&app, first);
        sleep(Duration::from_secs(10));
        result(format!(
            "varredura: segunda={} terceira={} (esperado Sleeping ou Suspended)",
            state_of(second),
            state_of(third)
        ));
        sleep(Duration::from_secs(12));
        result(format!(
            "varredura depois: segunda={} terceira={} (esperado Suspended)",
            state_of(second),
            state_of(third)
        ));
        emit("MARK:sleep-done");
        app.exit(0);
    });
}

pub fn run<R: Runtime>(app: AppHandle<R>) {
    match std::env::var("KITE_SELFTEST").as_deref() {
        Ok("sleep") => return run_sleep(app),
        Ok("bench") => return run_bench(app),
        Ok("style") => return run_style(app),
        Ok("bookmarks") => return run_bookmarks(app),
        Ok("history") => return run_history(app),
        Ok("popup") => return run_popup(app),
        Ok("persist1") => return run_persist1(app),
        Ok("persist2") => return run_persist2(app),
        _ => {}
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
        emit("MARK:DONE");
    });
}
