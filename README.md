# Kite

Navegador web **ultra rápido, leve em RAM, minimalista e com visual de app macOS**, feito com **Rust + Tauri 2**.

## Princípios
1. **Leveza primeiro**: toda feature precisa justificar seu custo em RAM/CPU/tamanho de binário.
2. **Minimalismo**: pouca UI, tudo acessível por teclado/command palette.
3. **Sensação macOS**: janelas arredondadas, vibrancy/blur, animações suaves, tipografia limpa.
4. **Incremental**: cada task entrega algo usável e testável.

## Documentação
| Arquivo | Conteúdo |
|---|---|
| [ROADMAP.md](ROADMAP.md) | Visão geral das fases e status das tasks |
| [docs/ARQUITETURA.md](docs/ARQUITETURA.md) | Stack, módulos Rust, decisões técnicas e limites |
| [docs/DESIGN.md](docs/DESIGN.md) | Diretrizes de UI/UX estilo macOS |
| [docs/PERFORMANCE.md](docs/PERFORMANCE.md) | Metas e método de medição de RAM/CPU |
| [tasks/](tasks/) | Uma task por arquivo, com checklist e critério de aceite |

## Como trabalhamos
- Uma task por vez, em ordem (ou conforme dependências no ROADMAP).
- Ao concluir: marcar checklist, atualizar status no ROADMAP, registrar decisões relevantes em `docs/ARQUITETURA.md`.
- Documentos são vivos: refine-os conforme aprendemos.
