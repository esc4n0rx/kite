# T09: UX polish

**Depende de:** T03, T04

## Checklist
- [x] Command palette (`Ctrl+K`): abas, favoritos, histórico, ações, configurações
- [x] Sistema central de atalhos, configurável (`kite://settings`)
- [x] Sidebar vertical de abas (recolhível, alternável)
- [x] Animações: abrir/fechar aba, popovers (transform/opacity); a troca de aba é instantânea
- [x] Temas claro/escuro/automático; cor de destaque
- [x] Barra de favoritos opcional (`Ctrl+Shift+B`)
- [x] Menus de contexto estilizados (abas, links, página); submenus nativos ficam de fora
- [x] Tela cheia (`F11`), modo foco (`Ctrl+Shift+F`), tela cheia pedida pela página
- [x] Toasts/notificações internas minimalistas
- [x] Gestos: scroll horizontal para voltar/avançar (nativo do WebView2; **não testado**)
- [x] Revisão de acessibilidade e `prefers-reduced-motion` (teclado nas abas e menus, contraste
  das configurações, animação da sidebar respeita o Windows; **sem teste com leitor de tela**)

Para fechar a task faltam as medições do critério de aceite (abaixo) e a validação manual.

## Critério de aceite
Uso diário confortável apenas com teclado; animações a 60fps; sem regressão de RAM (conferir com benchmark de T06).

## Feito além da checklist
- Identidade visual do modo privado (página de abertura, linha roxa, selo, contorno, aba em roxo).
- Tela inicial desenhada pelo shell (relógio, data, sites mais visitados, entrada animada).
- Wallpaper com painel (escurecer, desfoque da barra lateral) e barra lateral em vidro fosco.
- Mensagens de erro HTTP próprias (403/404/5xx).

Pendências e verificações manuais: [`docs/PENDENCIAS.md`](../docs/PENDENCIAS.md).
