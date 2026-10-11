# T02: Webview de conteúdo e navegação

**Depende de:** T01 · **Contém o spike de multi-webview (crítico)**

## Checklist
- [ ] **Spike:** janela com webview shell + 1 webview filha de conteúdo posicionada abaixo da toolbar
- [ ] Redimensionar janela reposiciona a webview de conteúdo corretamente
- [ ] Comandos Rust: `navigate(url)`, `go_back`, `go_forward`, `reload`, `stop`
- [ ] Eventos para a UI: `loading-changed`, `title-changed`, `url-changed`, `favicon-changed`
- [ ] Botões voltar/avançar/recarregar na toolbar com estado habilitado/desabilitado
- [ ] Barra de progresso fina de carregamento
- [ ] Tratar erros de página (offline, DNS, certificado) com página de erro própria
- [ ] Bloquear/tratar novas janelas (`target=_blank`) → futura nova aba
- [ ] Documentar no ARQUITETURA se o modelo multi-webview é viável (go/no-go)

## Critério de aceite
Navegar por sites reais (YouTube, GitHub, Google) com controles funcionando e layout correto ao redimensionar.

## Plano B (se multi-webview inviável)
Janelas filhas sem borda sobrepostas, ou uma janela por aba com UI compartilhada. Avaliar custo antes de decidir.
