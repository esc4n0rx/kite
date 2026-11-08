# Roadmap

Legenda: ⬜ pendente · 🟦 em andamento · ✅ concluída

## Fase 0: Fundação
> 📝 Decisões de UI/UX da T01 registradas em `tasks/T01-janela-macos.md` (paleta carvão/branco, semáforo à esquerda, abas no topo + atalhos à direita).
| # | Task | Entrega | Status |
|---|---|---|---|
| [T00](tasks/T00-setup.md) | Setup do projeto | Repo, Tauri 2 + frontend, CI básico, lint | ✅ |
| [T01](tasks/T01-janela-macos.md) | Janela estilo macOS | Frameless, cantos arredondados, traffic lights, blur | ✅ |

## Fase 1: Navegação básica (MVP)
| # | Task | Entrega | Status |
|---|---|---|---|
| [T02](tasks/T02-webview-navegacao.md) | Webview de conteúdo | Carregar páginas, voltar/avançar/recarregar | ✅ |
| [T03](tasks/T03-abas.md) | Abas | Multi-webview, criar/fechar/trocar, ciclo de vida | ✅ |
| [T04](tasks/T04-omnibox.md) | Omnibox | Barra de URL + busca + sugestões | ✅ |

## Fase 2: Dados e performance
| # | Task | Entrega | Status |
|---|---|---|---|
| [T05](tasks/T05-persistencia.md) | Persistência | SQLite: histórico, favoritos, configurações, sessão | ✅ |
| [T06](tasks/T06-performance-ram.md) | Performance e RAM | Suspensão de abas, benchmarks, orçamento de memória | ✅ |

## Fase 3: Recursos essenciais
| # | Task | Entrega | Status |
|---|---|---|---|
| [T07](tasks/T07-downloads.md) | Downloads | Gerenciador, progresso, pasta padrão | ✅ |
| [T08](tasks/T08-privacidade-seguranca.md) | Privacidade e segurança | Adblock, HTTPS, permissões, modo privado | ✅ |
| [T09](tasks/T09-ux-polish.md) | UX polish | Atalhos, command palette, temas, animações, sidebar | 🟦 |

## Fase 4: Extras e distribuição
| # | Task | Entrega | Status |
|---|---|---|---|
| [T10](tasks/T10-extras.md) | Recursos extras | Find in page, zoom, devtools, modo leitura | ⬜ |
| [T11](tasks/T11-configuracoes-import.md) | Configurações e importação | Página de settings, importar de outros browsers | ⬜ |
| [T12](tasks/T12-build-release.md) | Build e release | Instaladores, auto-update, assinatura, CI/CD | ⬜ |

> 📌 Pendências e roteiro de retomada em [`docs/PENDENCIAS.md`](docs/PENDENCIAS.md).

## Dependências
```
T00 → T01 → T02 → T03 → T04
                   T03 → T06
              T02 → T05 → T04 (sugestões)
T03 → T07, T08, T09, T10
T05 → T11
Tudo → T12
```

## Ideias futuras (backlog, sem compromisso)
- Extensões (subset WebExtensions, se viável) · Sync criptografado · Grupos de abas / workspaces · Sidebar vertical de abas · Tradução · Picture-in-Picture · Port macOS/Linux de primeira classe
