# T03: Abas

**Depende de:** T02

## Checklist
- [ ] Modelo `Tab` no Rust (id, url, título, favicon, estado: ativa/background/suspensa, loading)
- [ ] `TabManager`: criar, fechar, ativar, mover, duplicar
- [ ] Uma webview por aba; mostrar só a ativa (mostrar/ocultar ou mover fora da tela)
- [ ] Barra de abas na UI: favicon, título truncado, botão fechar, "+" nova aba
- [ ] Arrastar para reordenar (animado)
- [ ] Atalhos: `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`, `Ctrl+1..9`, `Ctrl+Shift+T` (reabrir)
- [ ] `target=_blank` / `window.open` abre nova aba
- [ ] Pilha de abas fechadas recentemente
- [ ] Página de nova aba mínima (relógio/atalhos), sem custo de RAM relevante
- [ ] Fechar última aba: comportamento definido (fecha app ou abre nova)

## Critério de aceite
10 abas abertas, troca instantânea (<50ms), sem vazamento de webviews ao fechar.

## Notas
Fechar aba deve destruir a webview (verificar queda de RAM).
