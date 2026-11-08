# T09: UX polish

**Depende de:** T03, T04

## Checklist
- [ ] Command palette (`Ctrl+K`): abas, favoritos, histórico, ações, configurações
- [ ] Sistema central de atalhos, configurável _(atalhos existem, fixos)_
- [x] Sidebar vertical de abas (recolhível, alternável)
- [ ] Animações: abrir/fechar aba, troca de aba, popovers (transform/opacity)
- [ ] Temas claro/escuro/automático; cor de destaque _(só `system` aplicado; falta seletor e cor)_
- [ ] Barra de favoritos opcional
- [ ] Menus de contexto estilizados (abas, links, página)
- [ ] Tela cheia, modo foco (esconder chrome)
- [x] Toasts/notificações internas minimalistas
- [ ] Gestos: scroll horizontal para voltar/avançar (se viável)
- [ ] Revisão de acessibilidade e `prefers-reduced-motion`

## Critério de aceite
Uso diário confortável apenas com teclado; animações a 60fps; sem regressão de RAM (conferir com benchmark de T06).

## Feito além da checklist
- Identidade visual do modo privado (página de abertura, linha roxa, selo, contorno, aba em roxo).
- Tela inicial desenhada pelo shell (relógio, data, sites mais visitados, entrada animada).
- Wallpaper com painel (escurecer, desfoque da barra lateral) e barra lateral em vidro fosco.
- Mensagens de erro HTTP próprias (403/404/5xx).

Pendências e verificações manuais: [`docs/PENDENCIAS.md`](../docs/PENDENCIAS.md).
