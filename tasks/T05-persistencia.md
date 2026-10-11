# T05: Persistência

**Depende de:** T02

## Checklist
- [ ] SQLite (WAL) no diretório de dados do app; sistema de migrations
- [ ] Tabelas: `history`, `bookmarks`, `settings`, `sessions`, `favicons`
- [ ] Repositórios Rust com API tipada
- [ ] Histórico: registrar visitas (escrita em lote/debounce), página de histórico com busca
- [ ] Favoritos: adicionar/remover (`Ctrl+D`), pastas, barra opcional
- [ ] Restaurar sessão (abas abertas) ao iniciar, restaurando de forma lazy
- [ ] Cache de favicons em disco com limite
- [ ] Limpar dados (por período) 
- [ ] Testes de migrations e repositórios

## Critério de aceite
Fechar e reabrir o app restaura abas; histórico e favoritos persistem; sem queda de startup (<400ms).
