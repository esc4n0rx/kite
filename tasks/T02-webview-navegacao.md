# T02: Webview de conteúdo e navegação ✅ (concluída em 2026-10-11)

**Depende de:** T01 · **Contém o spike de multi-webview (crítico)**

## Checklist
- [x] **Spike:** janela com webview shell + 1 webview filha de conteúdo posicionada abaixo da toolbar
- [x] Redimensionar janela reposiciona a webview de conteúdo corretamente
- [x] Comandos Rust: `navigate(url)`, `go_back`, `go_forward`, `reload`, `stop`
- [x] Eventos para a UI (evento único `nav-changed`: url, título, loading, histórico, erro). **Favicon fica para a T03** (WebView2 `FaviconChanged`, já disponível via `webview2-com`)
- [x] Botões voltar/avançar/recarregar na toolbar com estado habilitado/desabilitado
- [x] Barra de progresso fina de carregamento
- [x] Tratar erros de página (offline, DNS, certificado) com página de erro própria
- [x] Bloquear/tratar novas janelas (`target=_blank`) → futura nova aba
- [x] Documentar no ARQUITETURA se o modelo multi-webview é viável (go/no-go)

## Resultado do spike: **GO** (ver `docs/ARQUITETURA.md`)
Shell transparente + webview de conteúdo funcionam bem em Windows 11, com redimensionamento correto, navegação e histórico nativos.

## Critério de aceite
Navegar por sites reais (YouTube, GitHub, Google) com controles funcionando e layout correto ao redimensionar.

## Plano B (se multi-webview inviável)
Janelas filhas sem borda sobrepostas, ou uma janela por aba com UI compartilhada. Avaliar custo antes de decidir.
