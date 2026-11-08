# Performance

## Metas (revisadas na T06 com dados de `docs/benchmarks/2026-10-12-t06.md`)
| Métrica | Meta original | Meta atual | Medido |
|---|---|---|---|
| Janela visível | (n/d) | < 250 ms | 85–230 ms (frio: 415–600) |
| UI pintada ("janela utilizável") | < 400 ms | < 700 ms (quente) | ≈ 600 ms; piso do WebView2 ≈ 370 ms |
| RAM do **app** (Rust, sem abas) | < 80 MB* | < 30 MB | 12,5 MB |
| RAM total do shell vazio (app + WebView2) | — | informativa | ≈ 276 MB (GPU 109, renderers 83, browser 49) |
| Aba comum (ativa) | — | informativa | ≈ 66 MB |
| Overhead por aba **descartada** | < 5 MB | < 8 MB | ≲ 7 MB |
| Aba **em espera** (`TrySuspend`) | — | só CPU/bateria | ~4 MB poupados (não é meta de RAM) |
| Tamanho do executável | < 15 MB (instalador) | < 8 MB | 4,9 MB (instalador: T12) |
| Troca de aba | < 50 ms | < 50 ms | 0,7 ms |
| JS do shell (gzip) | < 100 KB | < 100 KB | 57 KB |

\* a meta original dizia "RAM do shell < 80 MB" e misturava o app com os processos do WebView2;
o app sozinho cumpre com folga, e a infraestrutura do WebView2 não é controlável.

> ⚠️ **Pendente:** as metas acima foram medidas **antes** do adblock (T08), do wallpaper e das
> dependências `adblock`/`ureq`/`image`. Refazer o bench e registrar em `docs/benchmarks/`
> (ver `docs/PENDENCIAS.md`).

## Como medir
- **Release com harness**: `npm run tauri build -- --no-bundle --features bench`, depois
  `powershell -File scripts/bench.ps1 -Exe src-tauri/target/release/kite.exe`: roda os cenários
  (vazio, 1 aba, 10 abas, 8 em espera, 8 descartadas), amostra RAM/processos por cenário
  (`scripts/measure-webview2.ps1`) e registra startup. `-WebviewArgs "--flag"` testa uma flag do
  WebView2; `scripts/process-breakdown.ps1` detalha por tipo de processo.
- Os dados do app vão para uma pasta temporária (`KITE_DATA_DIR`); nada toca nos dados reais.
- Debug: `KITE_SELFTEST=<modo> npm run tauri dev` (`bench`, `sleep`, `persist1/2`, `history`,
  `bookmarks`, `style`, `popup`); `KITE_SELFTEST_LOG=<arquivo>` grava as linhas em arquivo.
- Registrar resultados em `docs/benchmarks/AAAA-MM-DD*.md` a cada marco.

## Estratégias
- Shell leve: sem framework pesado, bundle JS < 100 KB.
- Abas inativas: **dormir** após 5 min (`TrySuspend`: congela, volta na hora, quase não poupa RAM) e **descartar** após 30 min (destrói a webview, poupa ~55% da RAM de 10 abas). Configurável (`tab_timers`/`set_tab_timers`, `0` desliga); nunca a ativa nem aba tocando áudio.
- Criar webview da aba só quando necessário (lazy), restaurar sessão sob demanda.
- Release: `lto`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, `opt-level = "s"` (medido: −27% de tamanho sem custo de CPU mensurável).
- Flags do WebView2: nenhuma adotada por padrão (todas medidas; ver o benchmark da T06).
- Evitar polling; usar eventos.
- SQLite com WAL e escritas em lote (histórico).
