# T01: Janela estilo macOS ✅ (aprovada em 2026-10-11; toast ampliado a pedido)

**Depende de:** T00

## Checklist
- [x] Janela sem decorações (`decorations: false`), `transparent: true`
- [x] Cantos arredondados + sombra
- [x] Efeito de fundo: Mica/Acrylic (Windows 11) via `window-vibrancy`; vibrancy no macOS; fallback sólido
- [x] Traffic lights customizados (fechar/min/max) com hover mostrando ícones
- [x] Região de arrasto (`data-tauri-drag-region`), duplo clique maximiza
- [x] Redimensionar pelas bordas (frameless no Windows exige tratamento)
- [x] Snap layouts / maximizar sem perder cantos (cantos retos quando maximizada)
- [x] Tema claro/escuro seguindo o sistema
- [x] Tokens CSS de `docs/DESIGN.md` aplicados

## Critério de aceite
Janela visualmente parecida com app macOS, arrastável, redimensionável, min/max/fechar funcionando, sem flicker ao redimensionar.

## Riscos
Transparência + resize no Windows pode ter artefatos; testar com Windows 10 e 11.

## ⚠️ Discussão de UI/UX antes de implementar
O dono do projeto quer **discutir pontos de UI/UX antes de começar esta task**. Não implementar visual sem essa conversa. Registrar abaixo as decisões tomadas:

| Tema | Decisão |
|---|---|
| Framework | Svelte; estilo extraído do PadGaming (`docs/DESIGN.md`) |
| Paleta / accent | Monocromática: carvão + branco; accent invertido (branco no dark, carvão no light); cores só para estados |
| Semáforo no Windows | Sempre à esquerda (estilo macOS) |
| Layout | Abas horizontais no topo (estilo Safari) + barra lateral de atalhos à direita (estilo Arc), recolhível; impacta T03/T09 |

## Referência a reaproveitar (PadGaming)
- **Rust:** `apps/desktop/src-tauri/src/window.rs` (em `C:\Users\paulo\Documents\PadGaming`): escolha de material (Mica/Acrylic/sólido) e cantos (native/css/square) a partir do build do Windows e da preferência de transparência; `window-vibrancy 0.6` + `winreg`; comando `window_chrome` consultado antes do 1º render.
- **UI:** `TitleBar.tsx` (semáforo com hover/foco), `useWindowState.ts` (foco/maximizado → `data-maximized`), `windowChrome.ts`, e o bloco "A janela é transparente" de `index.css`.
- Detalhes do estilo em [docs/DESIGN.md](../docs/DESIGN.md).
