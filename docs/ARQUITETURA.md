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

## Decisões da fase de privacidade e polimento (2026-11)
| Data | Decisão | Motivo |
|---|---|---|
| 2026-11-08 | Comandos do app com **ACL explícita** (`build.rs` `COMMANDS` + `capabilities/default.json`), só `shell`/`overlay` | Não depender do comportamento padrão do Tauri para páginas remotas; falha segura (comando novo é negado até ser liberado) |
| 2026-11-08 | Adblock com a crate `adblock`, **só regras de rede**, motor montado em thread de fundo; listas embutidas + cópia atualizada em disco (7 dias) | RAM e startup: regras cosméticas custam parse e memória; nunca atrasa a primeira página |
| 2026-11-08 | `ureq` com `native-tls` e **raízes do sistema** | O padrão `rustls` não está compilado (pânico) e as raízes embutidas do `ureq` são recusadas pelo Schannel |
| 2026-11-08 | Modo privado = **aba** InPrivate (`incognito(true)`), nunca descartada, fora da sessão e do histórico | Mais simples que janela separada; ainda falta validar isolamento de cookies |
| 2026-11-08 | Permissões de site guardadas no SQLite (`site_permissions`); em aba privada só na memória | Decisão explícita do usuário vale entre sessões, mas aba privada não deixa rastro |
| 2026-11-08 | **Tela inicial desenhada pelo shell**; a webview da aba em branco fica escondida (`Tab::shows_shell_page`) | O wallpaper precisa ser uma camada única atrás da barra lateral (que o desfoca); a barra lateral e a webview da aba são HWNDs distintos e a webview filha não compõe transparência sobre o shell |
| 2026-11-08 | Wallpaper reduzido a 2560×1600 e regravado como JPEG; servido só com token | Limita disco e a RAM da imagem decodificada; páginas web não leem a imagem |
| 2026-11-08 | Erros HTTP 4xx/5xx tratados como erro de navegação com texto próprio | O WebView2 os reporta como falha "desconhecida" (código 0) e a tela genérica enganava |

## Resultado do spike multi-webview (T02, 2026-10-11): **GO**
Validado no Windows 11 (WebView2): a janela é criada em Rust (`WindowBuilder`), com a webview `shell` (UI, transparente, cobre a janela inteira) e a `content` (páginas) por cima no retângulo abaixo da barra. `Resized` → `relayout` reposiciona as duas sem flicker perceptível; histórico, título, carregamento e falhas de navegação chegam por eventos.

**Aprendizados / restrições**
- `add_child` **trava no Windows se chamado em comando síncrono**: criar webviews só no `setup` ou em comandos `async` (vale para as abas na T03).
- O Tauri não expõe histórico (`CanGoBack`) nem falha de navegação: usamos `webview2-com` (`HistoryChanged`, `NavigationCompleted`) via `with_webview`. Versão fixada: `webview2-com 0.39` + `windows-core 0.62` (as mesmas do `wry 0.57`; **devem acompanhar o wry** ao atualizar). Isso é código só-Windows; macOS (WKWebView) e Linux terão equivalentes depois.
- A webview de conteúdo **não tem IPC**: a capability vale só para `webviews: ["shell"]`. Revalidar em T08.
- O duplo clique em `data-tauri-drag-region` já maximiza (script interno do Tauri): não repetir handler (corrigido um bug da T01 em que alternava duas vezes).
- **Risco para a T04/T09:** a `content` fica **por cima** da `shell`, então popovers/menus/sugestões da UI que passem da barra superior ficam escondidos atrás das páginas. Opções: janela/webview overlay própria para popovers, ou encolher temporariamente a `content`. **Resolvido na T04:** webview de overlay (`omnibox/popup.rs`), trazida à frente com `SetWindowPos` e recortada com `SetWindowRgn`; opaca no Windows (HWNDs filhos não têm transparência uns sobre os outros).
- Cantos arredondados via CSS (Windows 10 / `data-corners="css"`) não recortam a webview filha; no Windows 11 o DWM recorta tudo. Aceitável: Windows 10 usa cantos retos (acrylic).
- Página de erro própria usa `NavigateToString` (vira `data:`/`about:blank` no histórico): ao voltar para ela o endereço original se perde. Resolver com protocolo interno (`kite://`) junto com a página de nova aba (T03).
- Erros de navegação mapeados: DNS, offline, timeout, certificado, conexão perdida (`nav/error_page.rs`, testado).
- Variável `KITE_START_URL` (só builds de debug) troca a página inicial para testes.

**Ferramenta de teste:** capturas e cliques automatizados via PowerShell exigem `SetProcessDPIAware`, senão as coordenadas saem erradas em telas com escala > 100%.
