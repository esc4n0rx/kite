# Arquitetura

## Stack
- **Backend**: Rust (Tauri 2). Estado do browser, abas, persistência, downloads, bloqueio de rede.
- **Engine de renderização**: WebView do sistema (WebView2/Chromium no Windows, WKWebView no macOS, WebKitGTK no Linux). **Não** embutimos Chromium → binário pequeno e RAM menor.
- **UI do browser (chrome)**: webview própria, leve. Preferência: **Svelte + Vite + TypeScript** (sem runtime pesado) ou HTML/CSS/JS vanilla.
- **Persistência**: SQLite via `rusqlite` (ou `sqlx` se async compensar).

## Decisão-chave: como fazer abas
Tauri 2 permite **múltiplas webviews numa janela** (feature `unstable`). Modelo:
- 1 webview "shell" (UI: barra de abas, omnibox, sidebar) no topo/lateral.
- 1 webview filha por aba, posicionada na área de conteúdo; só a aba ativa fica visível.

**Riscos/limites a validar cedo (T02/T03):**
- API de multi-webview é instável; pode mudar entre versões. Fixar versão do Tauri.
- Controle limitado sobre processos/memória do WebView2 (compartilha processos entre webviews do mesmo ambiente). Suspensão de abas depende do que a API permite (ex.: `TrySuspend` no WebView2 via `windows` crate / acesso ao controller nativo).
- Sem suporte nativo a extensões Chrome.
- Diferenças de comportamento entre plataformas; **foco inicial: Windows**, depois macOS/Linux.

Spike de validação em T02/T03 antes de investir nas demais features.

## Módulos Rust (`src-tauri/src/`)
```
main.rs / lib.rs     bootstrap, registro de comandos
window/              criação da janela, efeitos (blur/mica), layout shell + conteúdo
tabs/                modelo de aba, ciclo de vida, suspensão, ordem/grupos
nav/                 navegação, normalização de URL, eventos (título, favicon, loading)
omnibox/             parsing URL vs busca, sugestões
storage/             SQLite, migrations, repositórios (history, bookmarks, settings, session)
downloads/           fila, progresso, persistência
privacy/             adblock, HTTPS upgrade, permissões, modo privado
shortcuts/           atalhos globais e da janela
settings/            leitura/escrita tipada de configurações
updater/             auto-update
```

## Comunicação
- UI → Rust: `invoke` (commands Tauri) tipados.
- Rust → UI: eventos (`tab-updated`, `download-progress`...).
- Estado de verdade fica **no Rust**; a UI só reflete. Evita duplicação e economiza memória.

## Convenções
- `cargo clippy` e `cargo fmt` obrigatórios. Erros com `thiserror`/`anyhow`; sem `unwrap` fora de testes.
- Commits pequenos por task. Uma migration SQLite por mudança de schema.
- Dependências: adicionar só com justificativa (impacto em binário/RAM).

## Log de decisões
| Data | Decisão | Motivo |
|---|---|---|
| 2026-10-11 | Tauri 2 + webview do sistema | Leveza e RAM |
| 2026-10-11 | Alvos principais: Windows e macOS; Linux secundário | WebKitGTK tem suporte pior e segurança atrasada |
| 2026-10-11 | Reavaliar Servo em ~1 ano (out/2027) | Hoje imaturo para uso diário |

## Alternativas avaliadas (UI/UX, desempenho, segurança)
| Opção | UI/UX | Desempenho | Segurança | Veredito |
|---|---|---|---|---|
| Tauri 2 (webview do sistema) | Boa, shell em HTML/CSS | Melhor opção realista | Motor atualizado pelo SO (exceto WebKitGTK) | **Escolhida** |
| wry + tao direto | Igual | Um pouco melhor, sem IPC/plugins do Tauri | Menos superfície de ataque | **Plano B** |
| Electron | Ótima | Pior (150 MB+ de base) | Atualizar Chromium é ônus nosso | Descartada |
| CEF (`cef-rs`) | Boa | Chromium embutido, binário 100 MB+ | Patches de Chromium por nossa conta | Descartada |
| Nativo por plataforma | A melhor | Muito boa | Igual ao Tauri | Descartada: 2–3 bases de UI |
| Servo | Possível | Promissor | Imaturo | Reavaliar depois |

## Critério go/no-go do multi-webview (decidir na T02)
- **GO:** shell + webview filha reposicionam sem flicker ao redimensionar; várias webviews coexistem; fechar aba libera a webview; `target=_blank` e downloads são interceptáveis.
- **NO-GO:** artefatos graves de resize/transparência, vazamento de memória ao destruir webviews ou API instável demais entre versões. Nesse caso migrar para **wry/tao direto**; se ainda inviável, plano B da T02.

## Versões (T00)
Tauri 2.12.3 (feature `unstable`) · wry 0.57.0 · Rust 1.98.1 · Node 24.21.0 · Svelte + Vite (SvelteKit estático) · identifier `com.kite.browser`

## Decisões de UI
| Data | Decisão | Motivo |
|---|---|---|
| 2026-10-11 | Frontend do shell em **Svelte** (não React) | Menor peso/RAM no shell; estilo do PadGaming é Tailwind + tokens CSS, portável. Equivalentes: `bits-ui`, `svelte-sonner` |
| 2026-10-11 | Estilo visual baseado no PadGaming (ver `docs/DESIGN.md`), paleta própria | Estilo desejado já validado |
