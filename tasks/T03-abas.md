# T03: Abas 🟦 (implementada, falta validar manualmente)

**Depende de:** T02

## Checklist
- [x] Modelo `Tab` no Rust (id, url, título, favicon, estado: ativa/background/suspensa, loading)
- [x] `TabManager`: criar, fechar, ativar, mover, duplicar
- [x] Uma webview por aba; mostrar só a ativa (mostrar/ocultar ou mover fora da tela)
- [x] Abas na sidebar: favicon, título truncado, botão fechar, "+" nova aba
- [~] Arrastar para reordenar (animado, vertical) (implementado, não testado à mão)
- [x] Atalhos: `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`, `Ctrl+1..9`, `Ctrl+Shift+T` (reabrir)
- [x] `target=_blank` / `window.open` abre nova aba
- [x] Pilha de abas fechadas recentemente
- [x] Página de nova aba mínima (relógio/atalhos), sem custo de RAM relevante
- [x] Fechar última aba: comportamento definido (fecha app ou abre nova)

## Critério de aceite
10 abas abertas, troca instantânea (<50ms), sem vazamento de webviews ao fechar.

## Notas
Fechar aba deve destruir a webview (verificar queda de RAM).

## Decisões (2026-10-12)
- Layout: abas numa **sidebar vertical à esquerda** (estilo Arc), fixa 220px ou colapsada 56px (só ícones; sem painel flutuante ao passar o mouse, a página cobre a UI). Páginas ficam à direita da sidebar e abaixo da barra de título (44px).
- Atenção: `:root` usa `font-size: 13px`, então `h-11`/`w-55` do Tailwind **não** valem 44/220px; medidas que o Rust espelha usam px explícito (`h-[44px]`, `w-[220px]`, `w-[56px]`).
- Fechar a última aba **encerra o app** (como Chrome/Edge no Windows).
- Nova aba = `kite://localhost/newtab` (no Windows `http://kite.localhost/newtab`), URL da aba fica vazia.
- Atalhos: `AcceleratorKeyPressed` do WebView2 quando a página tem o foco + `keydown` no shell; ambos usam `shortcuts::resolve`.
- Favicon via `FaviconChanged` (ICoreWebView2_15); CSP do shell liberou `img-src https: http:`.

## Pendente de validação
Troca <50 ms com 10 abas, queda de RAM/processos ao fechar, `target=_blank`, arrastar para reordenar.
