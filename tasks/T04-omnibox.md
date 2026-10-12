# T04: Omnibox ✅ (concluída em 2026-10-12; histórico e autocomplete inline ficam para a T05)

**Depende de:** T03 (T05 para sugestões de histórico)

## Checklist
- [x] Campo único: URL ou busca
- [x] Normalização: `exemplo.com` → https, `localhost:3000`, IPs, `about:`
- [x] Mecanismo de busca padrão configurável (DuckDuckGo/Google/Brave…)
- [x] Mostrar domínio destacado e ícone de segurança (cadeado); URL completa ao focar
- [x] `Ctrl+L` / `Ctrl+K` foca e seleciona tudo
- [~] Dropdown de sugestões: **feito** com o que existe hoje (digitado, busca, abas abertas, sem rede); histórico e favoritos entram com a T05
- [x] Navegação por setas + Enter; `Esc` restaura URL
- [ ] Autocomplete inline de domínios mais visitados — **adiado para a T05** (precisa do histórico)
- [x] Testes unitários do parser de URL (Rust)

## Critério de aceite
Digitar e navegar é fluido; casos de borda do parser cobertos por testes.

## Decisões (2026-10-12)
- **Dropdown em webview de overlay** (`overlay`), não na UI do shell: as páginas ficam por cima do shell e esconderiam a lista. O overlay é criado no `setup`, trazido à frente com `SetWindowPos(HWND_TOP)` a cada exibição e recortado com `SetWindowRgn` (cantos arredondados). No Windows cada webview filha é um HWND opaco, então o dropdown é opaco e sem sombra. Foco e teclado ficam no campo do shell; o overlay só desenha e recebe `pointerdown`. Serve de base aos menus da T09.
- Mecanismo de busca: DuckDuckGo (padrão), Google, Brave e Bing; comandos `search_engines` / `set_search_engine`. Em memória até a T05; a tela é da T11.
- Sugestões 100% locais (nada é enviado a terceiros).
- `localhost`, `*.local`, IPv4 e IPv6 usam **http**; domínios usam https; TLD precisa ser alfabético (`3.14`, `v1.2` viram busca).
- `Ctrl+K` e `Ctrl+L` focam o campo.

## Validado à mão
Setas, Enter, Esc, clique no dropdown, `Ctrl+L`/`Ctrl+K` com a página em foco.
