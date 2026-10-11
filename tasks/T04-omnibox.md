# T04: Omnibox

**Depende de:** T03 (T05 para sugestões de histórico)

## Checklist
- [ ] Campo único: URL ou busca
- [ ] Normalização: `exemplo.com` → https, `localhost:3000`, IPs, `about:`
- [ ] Mecanismo de busca padrão configurável (DuckDuckGo/Google/Brave…)
- [ ] Mostrar domínio destacado e ícone de segurança (cadeado); URL completa ao focar
- [ ] `Ctrl+L` / `Ctrl+K` foca e seleciona tudo
- [ ] Dropdown de sugestões: histórico, favoritos, busca (sem enviar dados a terceiros por padrão)
- [ ] Navegação por setas + Enter; `Esc` restaura URL
- [ ] Autocomplete inline de domínios mais visitados
- [ ] Testes unitários do parser de URL (Rust)

## Critério de aceite
Digitar e navegar é fluido; casos de borda do parser cobertos por testes.
