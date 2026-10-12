# T05: Persistência ✅ (concluída em 2026-10-12; só a tela de limpeza geral fica para a T11)

**Depende de:** T02

## Checklist
- [x] SQLite (WAL) no diretório de dados do app; sistema de migrations
- [x] Tabelas: `history`, `bookmarks`, `settings`, `sessions`, `favicons`
- [x] Repositórios Rust com API tipada
- [x] Histórico: registrar visitas (escrita em lote/debounce), página de histórico com busca
- [x] Favoritos: `Ctrl+D`, estrela no omnibox, **barra na sidebar (até 10 entradas, com pastas e subpastas)** e **painel de gerenciamento** `kite://bookmarks` (`Ctrl+Shift+O`; clicar em "Favoritos" também abre). Barra horizontal sob a barra de título não existe: a barra é a seção da sidebar.
- [x] Restaurar sessão (abas abertas) ao iniciar, restaurando de forma lazy
- [x] Cache de favicons em disco com limite
- [~] Limpar dados (por período): comando `clear_browsing_data` (hora/dia/semana/tudo) **feito**; a tela é da T11
- [x] Testes de migrations e repositórios

## Critério de aceite
Fechar e reabrir o app restaura abas; histórico e favoritos persistem; sem queda de startup (<400ms).

## Decisões (2026-10-12)
- **rusqlite (bundled)**, uma conexão atrás de `Mutex`, WAL + `synchronous=NORMAL`, `foreign_keys=ON`. Migrations por `PRAGMA user_version`, cada uma em transação (nunca editar uma publicada).
- **Escritor em segundo plano** (`storage/writer.rs`): visitas, títulos, favicons e o instantâneo da sessão esperam até 1 s (ou 50 itens) e vão numa transação; sessão = última vence; `flush` na saída (`RunEvent::Exit`) e ao fechar a última aba.
- **Sessão lazy**: abas restauradas ficam `Suspended` (sem webview); só a ativa carrega. Ativar uma suspensa cria a webview (por isso `activate` só roda fora da thread principal).
- **Favicons**: `GetFavicon` (PNG) do WebView2 → `data:` URI na aba + cache por host (≤64 KB cada, ≤4 MB, ≤500 entradas, despeja o menos usado).
- **Histórico** só de http(s); páginas internas (`kite://`, erro, `about:`) nunca entram. `www.` é ignorado ao agrupar por host.
- **Página de histórico** `kite://history` (`Ctrl+H`, reaproveita a aba se já aberta): agrupada por dia (Hoje, Ontem, dias da semana, datas), busca ao digitar, filtros de período (tudo/hoje/ontem/7/30 dias), ordenação (recentes/mais visitados), filtro por site, seleção múltipla, remover item, "Limpar dados…" por período (hora/hoje/7 dias/tudo, com confirmação em dois cliques) e "Carregar mais". Lista por **URL** (última visita), não por visita individual.
- **Segurança da página**: a webview de conteúdo não tem IPC, então ela fala com a API `/history/api/*` do protocolo interno. Leitura (`GET list`) é aberta (outra origem não lê a resposta). Escrita (`POST delete`/`clear`) exige o cabeçalho `x-kite-token` (token aleatório por execução, embutido só no HTML da página) **e** `Origin` interna; `clear` exige período ou `all:true` explícitos (corpo vazio nunca apaga tudo). O DOM é montado só com `textContent` (sem `innerHTML`; um teste garante isso).
- Sugestões do omnibox agora incluem favoritos e histórico; autocomplete inline do domínio mais visitado (só ao inserir texto, nunca ao apagar).
- Preferências (sidebar colapsada, mecanismo de busca) saíram do `localStorage`/memória para a tabela `settings`.
- Debug: `KITE_DATA_DIR` troca o diretório de dados (testes não tocam nos dados reais); `KITE_SELFTEST=persist1|persist2` valida a restauração.
- Pendente para modo privado (T08): o escritor precisa ser ignorado em janelas privadas.

- **Favoritos** (2026-10-12): a barra mostra as **10 primeiras entradas da raiz** (pastas primeiro, depois favoritos; cada grupo na ordem escolhida). Pastas abrem inline na sidebar, em qualquer profundidade. Com a raiz cheia, `Ctrl+D` salva em **"Outros favoritos"** (criada sob demanda) e avisa. Mover/reordenar por arrastar-e-soltar (antes/depois/dentro) ou pelo seletor "Mover para…"; mover pasta para dentro dela mesma ou de uma filha é recusado (testado). Apagar pasta apaga o conteúdo (cascata), com confirmação em dois cliques.
- **Aviso temporário** (`bookmark-toast`): pílula na barra de título, pois o `Toaster` do shell fica atrás das páginas.
- **APIs internas** compartilham `tabs/internal_api.rs` (token por execução, `Origin`, JSON); histórico e favoritos só diferem nas rotas.

## Resultado
Ver `docs/benchmarks/2026-10-12-persistencia.md`.
