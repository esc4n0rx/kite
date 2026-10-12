# Benchmark T05: persistência (2026-10-12)

**Build:** debug, Windows 11. Banco com **20 000 linhas de histórico** em arquivo (WAL), medido por `cargo test bench_large_history -- --ignored --nocapture` (`src-tauri/src/storage/mod.rs`).

| Operação | Tempo |
|---|---|
| Abrir o banco (migrations em dia) | 1,8 ms |
| Busca por URL/título (8 itens) | 6,8 ms |
| Autocomplete de domínio | 4,5 ms |
| Histórico recente (200 itens) | 0,3 ms |
| Carregar a sessão | 0,04 ms |

O custo do banco no startup é desprezível frente à meta de < 400 ms; abrir é uma operação de milissegundos mesmo com histórico grande. O `setup` completo em **debug** (banco + janela + webviews shell/overlay + 1ª aba) levou ~1,3 s; o valor de **release** ainda precisa ser medido (T06/T12).

## Restauração de sessão (app real, 2 execuções com o mesmo banco)
- Execução 1: 4 abas abertas, favorito criado, app encerrado (flush na saída).
- Execução 2: **4 abas restauradas com 1 webview** (3 `Suspended`, ordem e aba ativa preservadas); ativar uma suspensa criou a webview dela (1 → 2).
- Favicons das abas restauradas vieram do cache; histórico, favorito e autocomplete persistiram.
