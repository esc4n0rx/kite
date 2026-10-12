# Design (UI/UX estilo macOS)

> **Fonte:** extraído do app PadGaming/VynPad (`C:\Users\paulo\Documents\PadGaming\apps\desktop`, doc original em `docs/00-visao-geral/DESIGN-SYSTEM.md`). O **estilo** (formas, fontes, botões, toasts, movimento) é mantido; a **paleta de cores do Kite será diferente** (ver seção 3).

## 1. Princípios
1. **Vidro e profundidade:** fundo translúcido (Mica/Acrylic), camadas com blur e sombras suaves, sem bordas duras.
2. **Calma por padrão:** poucos elementos, bastante respiro; cor indica estado, não decora.
3. **Dark first:** escuro é o padrão, claro é opcional.
4. **Teclado primeiro:** foco visível sempre; command palette como centro.
5. **Leveza:** só animar `transform`/`opacity`; respeitar `prefers-reduced-motion`.

## 2. Janela
| Item | Especificação |
|---|---|
| Moldura | `decorations: false`, `transparent: true`, `shadow: true` |
| Cantos | Win11: arredondamento nativo do DWM. Win10/Linux: `border-radius: 12px` no container raiz sobre área transparente. Maximizada: sem arredondar |
| Material | Win11: Mica (`window-vibrancy::apply_mica`). Win10 build ≥ 17134: Acrylic com tint escuro. Sem transparência no SO ou Linux: fundo sólido |
| Detecção | Rust lê build do Windows e a preferência "efeitos de transparência" no registro; informa a UI (`data-material` = mica/acrylic/solid, `data-corners` = native/css/square no `<html>`) antes do 1º render |
| Barra de título | 44px, `data-tauri-drag-region`, duplo clique maximiza, semáforo à esquerda |
| Semáforo | 12px, 8px de espaço; fechar `#ff5f57`, minimizar `#febc2e`, maximizar `#28c840`; ícones só no hover do grupo; **cinza quando a janela perde foco** (volta cor no hover) |
| Layout Kite | Barra de título no topo (semáforo, navegação, omnibox) e **sidebar à esquerda estilo Arc** com abas, favoritos e atalhos; fixa (220px) ou colapsada (56px, só ícones). *Decisão de 2026-10-12, substitui abas horizontais + sidebar à direita.* |
| Sidebar | 220px translúcida, ou 56px só ícones em janelas estreitas; seleção em "pílula" `accent-soft` que desliza (spring) |

Limitação conhecida: Snap Layouts do Windows 11 não funciona com botões customizados.

## 3. Tokens
Os valores vivem em variáveis CSS por tema (`data-theme` no `<html>`) e são expostos como utilitários (`bg-elevated`, `text-fg-2`, `rounded-md`). **Regra: cor só entra por tokens; nenhum hex/rgb em componentes.**

### Estrutura (mantida)
| Grupo | Tokens |
|---|---|
| Accent | `--accent`, `--accent-hover` (mix 78% + branco), `--accent-soft` (18% transparente), `--on-accent`, `--knob` |
| Superfícies | `--bg-window` (translúcido), `--bg-window-solid`, `--bg-sidebar`, `--bg-elevated`, `--bg-control`, `--bg-control-hover`, `--bg-overlay`, `--separator` |
| Texto | `--text-primary`, `--text-secondary`, `--text-tertiary` (utilitários `fg`, `fg-2`, `fg-3`) |
| Estado | `--success`, `--warning`, `--danger`, `--info` (no claro usar versões mais escuras por contraste AA) |
| Semáforo | `--traffic-close/minimize/maximize/inactive/glyph` |
| Efeitos | `--blur: 24px`, `--elev-card`, `--elev-popover` |

### Paleta Kite (decidida em 2026-10-11): minimalista, carvão e branco
Accent **invertido**: branco `#f5f5f7` com `--on-accent` carvão no dark; carvão `#1d1d1f` com `--on-accent` branco no light. Janela carvão `#1a1a1c` translúcido (dark) / `#f5f5f7` translúcido (light). Cores só para estados (`success/warning/danger/info`). Mudar o accent depois = trocar `--accent`.

### Valores de referência do PadGaming (dark) → **a substituir pela paleta Kite**
```
--accent #0a84ff · --bg-window rgb(28 28 30 / .72) · --bg-sidebar rgb(44 44 46 / .45)
--bg-elevated rgb(58 58 60 / .55) · --bg-control rgb(118 118 128 / .24) · --separator rgb(84 84 88 / .45)
--text-primary rgb(255 255 255 / .92) · --text-secondary rgb(235 235 245 / .60) · --text-tertiary rgb(235 235 245 / .30)
--success #30d158 · --warning #ffd60a · --danger #ff453a · --info #64d2ff
```
Os cinzas e a opacidade são neutros e podem ficar; o que muda de identidade é sobretudo o **accent** e eventuais tintas de fundo.
Tokens específicos do gamepad (`--slot-*`, `--pad-*`) **não** serão levados.

### Geometria
Raios: `sm 6` · `md 10` · `lg 14` · `xl 20` (e 8px nos itens de segmented/menus). Cards `lg`, modais `xl`, controles `md`.

## 4. Tipografia
- **Inter Variable** (`@fontsource-variable/inter`, empacotada) com fallback `"Segoe UI Variable", system-ui, sans-serif`.
- `font-feature-settings: "cv11", "ss01"`, `-webkit-font-smoothing: antialiased`, base **13px**.
- Escala: caption 11 · body 13 · subtitle 15 · title 20 · hero 28. Pesos 400/500/600. Números em `tabular-nums`.
- `user-select: none` no app; `select-text` só em inputs.

## 5. Componentes (catálogo extraído)
| Componente | Estilo-chave |
|---|---|
| **Button** | variantes `primary` (accent), `secondary` (control), `ghost`, `destructive` (danger/15); tamanhos `sm` h-7 / `md` h-8 / `lg` h-10; `rounded-md`, `font-medium`, desabilitado opacity-40 |
| **IconButton** | quadrado (size-7/8/10), `label` obrigatório (aria-label + title), padrão `ghost` |
| **Input** | h-8, `bg-control`, hover `control-hover`, sem borda, inválido = anel `danger` |
| **Toggle** | switch macOS 38×22, thumb 18px branco, ligado = `success` |
| **SegmentedControl** | trilho `bg-control`, pílula selecionada `bg-elevated` + sombra, desliza com spring |
| **Select / ActionMenu** | popover de vidro `rounded-lg p-1`, itens h-7, **item destacado = fundo accent + texto on-accent**, submenus, separador `bg-separator` |
| **Dialog / Sheet** | vidro, modal centrado `rounded-xl p-5` (max 28rem) ou sheet à direita (24rem); overlay `bg-overlay` + `backdrop-blur-sm`; botão fechar no canto |
| **Card** | `rounded-lg p-4` + utilitário `glass` |
| **Badge** | pílula com ponto colorido, fundo `status/15` |
| **Kbd** | h-5, `bg-control`, `rounded-sm`, caption |
| **Tooltip** | vidro, atraso 400ms (skip 150ms), caption |
| **Toast** | vidro `w-80 rounded-lg px-4 py-3`, canto inferior direito, até 4 visíveis, cor do texto por tipo |
| **Skeleton / EmptyState** | pulso em `bg-control`; estado vazio com ícone num quadrado `rounded-xl` |

Utilitários globais: `glass` (fundo elevado + inset highlight + `backdrop-filter: blur(24px) saturate(1.4)`) e `focus-ring` (outline 2px accent, offset 2px).

## 6. Movimento
- Spring padrão: `{ stiffness: 380, damping: 32 }` (pílulas, seleção de sidebar/abas).
- Troca de página/conteúdo: fade + 8px de deslocamento, 180ms, ease-out.
- Dialogs/tooltips: fade (+ slide no sheet) via classes de entrada/saída.
- Redução de movimento: respeita o SO e uma opção do app (`data-reduce-motion`), zerando durações.

## 7. Ícones
**lucide**, traço 1.75, `size-4` nos botões. SVG inline.

## 8. Acessibilidade
Foco visível, `role`/aria em todos os controles, contraste AA (claro usa cores de estado mais escuras), tudo operável por teclado, componentes headless (Radix) para comportamento.

## 9. Stack de UI do PadGaming (referência para decidir a nossa)
React 19 · Tailwind CSS 4 (`@theme inline`) · Radix UI · class-variance-authority · `motion` · `sonner` · `lucide-react` · Inter. Todo o estilo é Tailwind + tokens CSS, o que o torna **portável**: tokens e classes migram 1:1 para outro framework; só a camada de componentes muda.
