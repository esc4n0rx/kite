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

/// Servidor HTTP local de teste: `/f.bin?size=N&rate=BPS&name=arquivo.bin` devolve N bytes
/// determinísticos (`byte i = (i * 31 + 7) % 251`) com `Content-Disposition: attachment`, no ritmo
/// de BPS bytes/s, e entende `Range` (necessário para retomar).
mod test_server {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread::sleep;
    use std::time::Duration;

    pub fn byte_at(i: u64) -> u8 {
        ((i * 31 + 7) % 251) as u8
    }

    pub fn start() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("porta livre");
        let port = listener.local_addr().map_or(0, |a| a.port());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let _ = serve(stream);
                });
            }
        });
        port
    }

    fn serve(mut stream: TcpStream) -> std::io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut request_line = String::new();
        reader.read_line(&mut request_line)?;
        if request_line.contains("/reset") {
            return Ok(()); // fecha sem responder: o navegador vê a conexão cair
        }
        let mut range_start = None;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            if line.trim().is_empty() {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                range_start = value
                    .trim()
                    .trim_end_matches('-')
                    .split('-')
                    .next()
                    .and_then(|v| v.parse::<u64>().ok());
            }
        }
        let query = request_line
            .split('?')
            .nth(1)
            .unwrap_or("")
            .split(' ')
            .next()
            .unwrap_or("");
        let param = |key: &str| {
            query
                .split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
                .map(str::to_owned)
        };
        let size: u64 = param("size")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1_000_000);
        let rate: u64 = param("rate")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1_000_000);
        let name = param("name").unwrap_or_else(|| "f.bin".to_owned());
        let start = range_start.unwrap_or(0).min(size);
        let status = if range_start.is_some() {
            "206 Partial Content"
        } else {
            "200 OK"
        };
        let mut head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nAccept-Ranges: bytes\r\nConnection: close\r\n",
            size - start
        );
        if range_start.is_some() {
            head.push_str(&format!(
                "Content-Range: bytes {start}-{}/{size}\r\n",
                size - 1
            ));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        // Em pedaços de ~50 ms: `rate` bytes/s.
        let chunk = (rate / 20).max(1);
        let mut position = start;
        while position < size {
            let end = (position + chunk).min(size);
            let data: Vec<u8> = (position..end).map(byte_at).collect();
            stream.write_all(&data)?;
            position = end;
            sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

/// `KITE_SELFTEST=downloads` (com `KITE_DATA_DIR` temporário): baixa arquivos de um servidor
/// local e confere progresso, integridade, conflito de nome, pausa/retomada, cancelamento,
/// persistência e a proteção das abas.
fn run_downloads<R: Runtime>(app: AppHandle<R>) {
    use crate::downloads::model::DownloadState;
    use crate::downloads::{DownloadConfig, DownloadSettings, Downloads};
    std::thread::spawn(move || {
        let port = test_server::start();
        let dir = std::env::temp_dir().join(format!("kite-dl-test-{}", crate::storage::now_ms()));
        let _ = std::fs::create_dir_all(&dir);
        let db = app.state::<crate::storage::Db>().inner().clone();
        let _ = app.state::<DownloadSettings>().set(
            &db,
            DownloadConfig {
                dir: Some(dir.clone()),
                ask: false,
            },
        );
        sleep(Duration::from_secs(6));
        let manager = app.state::<Downloads>();
        let url = |size: u64, rate: u64, name: &str| {
            format!("http://127.0.0.1:{port}/f.bin?size={size}&rate={rate}&name={name}")
        };
        let go = |url: String| {
            if let Ok((_, webview)) = tabs::active_webview(&app)
                && let Ok(url) = url.parse()
            {
                let _ = webview.navigate(url);
            }
        };
        let wait_for = |what: &dyn Fn() -> bool, secs: u64| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(secs) {
                if what() {
                    return true;
                }
                sleep(Duration::from_millis(100));
            }
            false
        };
        let intact = |path: &std::path::Path, size: u64| {
            std::fs::read(path).is_ok_and(|bytes| {
                bytes.len() as u64 == size
                    && bytes
                        .iter()
                        .enumerate()
                        .all(|(i, b)| *b == test_server::byte_at(i as u64))
            })
        };
        let page_url = tabs::list(&app).first().map(|t| t.url.clone());

        // 1) Download completo, com progresso intermediário e velocidade.
        let size = 6_000_000u64;
        go(url(size, 2_000_000, "grande.bin"));
        let saw_speed = std::cell::Cell::new(false);
        let saw_partial = std::cell::Cell::new(false);
        wait_for(
            &|| {
                if let Some(d) = manager.snapshot().first() {
                    let fraction = d.received as f64 / size as f64;
                    saw_speed.set(saw_speed.get() || d.speed > 0);
                    saw_partial.set(
                        saw_partial.get()
                            || (d.state == DownloadState::InProgress
                                && fraction > 0.0
                                && fraction < 1.0),
                    );
                    d.state.is_final()
                } else {
                    false
                }
            },
            30,
        );
        let first = manager.snapshot().into_iter().next();
        result(format!(
            "completo: estado={:?} recebido={:?}/{size} progresso_parcial={} velocidade={}",
            first.as_ref().map(|d| d.state),
            first.as_ref().map(|d| d.received),
            saw_partial.get(),
            saw_speed.get()
        ));
        let first_path = first.as_ref().map(|d| std::path::PathBuf::from(&d.path));
        result(format!(
            "arquivo íntegro={} nome={:?}",
            first_path.as_deref().is_some_and(|p| intact(p, size)),
            first_path
                .as_ref()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        ));
        result(format!(
            "aba continua em {:?} (esperado {page_url:?}), carregando={}",
            tabs::list(&app).first().map(|t| t.url.clone()),
            tabs::list(&app).first().is_some_and(|t| t.loading)
        ));

        // 2) Mesmo nome de novo: numera.
        go(url(300_000, 3_000_000, "grande.bin"));
        wait_for(
            &|| {
                manager.snapshot().first().is_some_and(|d| {
                    d.state.is_final() && d.id != first.as_ref().map_or(0, |f| f.id)
                })
            },
            15,
        );
        let second = manager.snapshot().into_iter().next();
        result(format!(
            "conflito de nome: {:?} (esperado 'grande (1).bin')",
            second.as_ref().map(|d| d.file_name.clone())
        ));

        // 3) Pausar e retomar (o servidor entende Range).
        let size3 = 4_000_000u64;
        go(url(size3, 800_000, "pausa.bin"));
        wait_for(
            &|| {
                manager
                    .snapshot()
                    .first()
                    .is_some_and(|d| d.file_name == "pausa.bin" && d.received > 500_000)
            },
            15,
        );
        let id = manager.snapshot().first().map_or(0, |d| d.id);
        crate::downloads::pause(&app, id);
        wait_for(
            &|| {
                manager
                    .get(id)
                    .is_some_and(|d| d.state == DownloadState::Paused)
            },
            10,
        );
        let at_pause = manager.get(id).map_or(0, |d| d.received);
        sleep(Duration::from_secs(2));
        let after_wait = manager.get(id).map_or(0, |d| d.received);
        result(format!(
            "pausa: estado={:?} recebido {at_pause} -> {after_wait} depois de 2 s (esperado Paused e parado)",
            manager.get(id).map(|d| d.state)
        ));
        let busy_while_paused = crate::downloads::has_active_in_tab(
            &app,
            app.state::<tabs::TabManager>().active_id().unwrap_or(0),
        );
        result(format!(
            "aba protegida enquanto pausado: {busy_while_paused} (esperado true)"
        ));
        crate::downloads::resume(&app, id);
        wait_for(&|| manager.get(id).is_some_and(|d| d.state.is_final()), 30);
        let resumed = manager.get(id);
        result(format!(
            "retomada: estado={:?} íntegro={} (esperado Completed e true)",
            resumed.as_ref().map(|d| d.state),
            resumed
                .as_ref()
                .is_some_and(|d| intact(std::path::Path::new(&d.path), size3))
        ));
        result(format!(
            "aba liberada depois de concluir: {} (esperado false)",
            crate::downloads::has_active_in_tab(
                &app,
                app.state::<tabs::TabManager>().active_id().unwrap_or(0)
            )
        ));

        // 4) Cancelar.
        go(url(8_000_000, 500_000, "cancelado.bin"));
        wait_for(
            &|| {
                manager
                    .snapshot()
                    .first()
                    .is_some_and(|d| d.file_name == "cancelado.bin" && d.received > 300_000)
            },
            15,
        );
        let cancel_id = manager.snapshot().first().map_or(0, |d| d.id);
        crate::downloads::cancel(&app, cancel_id);
        wait_for(
            &|| manager.get(cancel_id).is_some_and(|d| d.state.is_final()),
            10,
        );
        sleep(Duration::from_secs(1));
        let cancelled = manager.get(cancel_id);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.starts_with("cancelado"))
                    .collect()
            })
            .unwrap_or_default();
        result(format!(
            "cancelar: estado={:?} sobras no disco={leftovers:?} (esperado Cancelled e nenhuma)",
            cancelled.as_ref().map(|d| d.state)
        ));

        let tab = tabs::list(&app).into_iter().next();
        result(format!(
            "aba depois de cancelar: erro={:?} carregando={:?} url={:?} (esperado sem erro, sem carregar, url={page_url:?})",
            tab.as_ref().map(|t| t.error.clone()),
            tab.as_ref().map(|t| t.loading),
            tab.as_ref().map(|t| t.url.clone())
        ));

        // Um erro de verdade (servidor que derruba a conexão) ainda precisa aparecer.
        sleep(Duration::from_secs(4));
        go(format!("http://127.0.0.1:{port}/reset"));
        sleep(Duration::from_secs(3));
        let tab = tabs::list(&app).into_iter().next();
        result(format!(
            "erro genuíno (conexão derrubada): {:?} (esperado Some)",
            tab.as_ref().map(|t| t.error.clone())
        ));

        // 5) Histórico persistido e remoção.
        let stored = db
            .with(|c| crate::storage::downloads::list(c, 10))
            .unwrap_or_default();
        result(format!(
            "banco: {:?}",
            stored
                .iter()
                .map(|d| format!("{}={:?}", d.file_name, d.state))
                .collect::<Vec<_>>()
        ));
        result(format!(
            "remover o cancelado: {:?}; lista={}",
            crate::downloads::remove(&app, cancel_id).is_ok(),
            manager.snapshot().len()
        ));
        emit("MARK:downloads-done");
        let _ = std::fs::remove_dir_all(&dir);
        app.exit(0);
    });
}

/// `KITE_SELFTEST=downloads-ui`: popula alguns downloads (concluídos, um em andamento, um
/// cancelado) e deixa o popover aberto por 2 minutos, para conferir o visual por captura.
fn run_downloads_ui<R: Runtime>(app: AppHandle<R>) {
    use crate::downloads::{DownloadConfig, DownloadSettings, Downloads};
    std::thread::spawn(move || {
        let port = test_server::start();
        let dir = std::env::temp_dir().join(format!("kite-dl-ui-{}", crate::storage::now_ms()));
        let db = app.state::<crate::storage::Db>().inner().clone();
        let _ = app.state::<DownloadSettings>().set(
            &db,
            DownloadConfig {
                dir: Some(dir),
                ask: false,
            },
        );
        sleep(Duration::from_secs(6));
        let go = |size: u64, rate: u64, name: &str| {
            let url = format!("http://127.0.0.1:{port}/f.bin?size={size}&rate={rate}&name={name}");
            if let Ok((_, webview)) = tabs::active_webview(&app)
                && let Ok(url) = url.parse()
            {
                let _ = webview.navigate(url);
            }
            sleep(Duration::from_millis(2500));
        };
        go(1_500_000, 3_000_000, "relatorio-anual.pdf");
        go(48_000_000, 6_000_000, "instalador-grande.exe");
        go(900_000, 3_000_000, "foto%20de%20ferias.jpg");
        go(9_000_000, 700_000, "video-aula-completa.mp4");
        let slow = app
            .state::<Downloads>()
            .snapshot()
            .first()
            .map_or(0, |d| d.id);
        go(30_000_000, 1_500_000, "dataset.zip");
        crate::downloads::cancel(&app, slow);
        sleep(Duration::from_secs(1));
        app.state::<crate::omnibox::popup::PopupMeta>()
            .keep_open
            .store(true, std::sync::atomic::Ordering::SeqCst);
        // `KITE_UI_VIEW=page`: em vez do popover, abre a página kite://downloads.
        if std::env::var("KITE_UI_VIEW").as_deref() == Ok("page") {
            let _ = tabs::open_tab(&app, "kite://downloads".to_owned());
        } else if let Some(window) = app.get_window("main") {
            let _ = crate::omnibox::popup::downloads_popover(app.clone(), window, 235.0, 740.0);
        }
        sleep(Duration::from_secs(3));
        let overlay = app.get_webview("overlay");
        result(format!(
            "popover: tamanho={:?} posição={:?}",
            overlay.as_ref().and_then(|o| o.size().ok()),
            overlay.as_ref().and_then(|o| o.position().ok())
        ));
        emit("MARK:downloads-ui-open");
        sleep(Duration::from_secs(120));
        app.exit(0);
    });
}

pub fn run<R: Runtime>(app: AppHandle<R>) {
    match std::env::var("KITE_SELFTEST").as_deref() {
        Ok("downloads-ui") => return run_downloads_ui(app),
        Ok("downloads") => return run_downloads(app),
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
