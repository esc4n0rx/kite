# Performance

## Metas iniciais (ajustar após medir em T06)
| Métrica | Meta |
|---|---|
| Startup até janela utilizável | < 400 ms |
| RAM do shell (sem abas) | < 80 MB |
| Overhead por aba suspensa | < 5 MB |
| Tamanho do instalador | < 15 MB |
| Troca de aba | < 50 ms |

## Como medir
- Windows: Process Explorer / `Get-Process` somando o processo do app + `msedgewebview2.exe` filhos.
- Cenários fixos: (1) vazio, (2) 1 aba em página simples, (3) 10 abas, (4) 10 abas com 8 suspensas.
- Registrar resultados em `docs/benchmarks/AAAA-MM-DD.md` a cada marco.

- Automático (debug): `KITE_SELFTEST=1 npm run tauri dev` roda o cenário de abas e `scripts/measure-webview2.ps1 -log <log> -out <arquivo>` amostra RAM/processos a cada `MARK:`.

## Estratégias
- Shell leve: sem framework pesado, bundle JS < 100 KB.
- Suspender/descartar abas inativas após N minutos (configurável).
- Criar webview da aba só quando necessário (lazy), restaurar sessão sob demanda.
- Release com `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, `opt-level = "s"` ou `3` (testar).
- Evitar polling; usar eventos.
- SQLite com WAL e escritas em lote (histórico).
