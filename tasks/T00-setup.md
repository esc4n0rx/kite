# T00: Setup do projeto

**Objetivo:** projeto Tauri 2 compilando e rodando uma janela vazia, com tooling pronto.

## Checklist
- [x] Instalar pré-requisitos: Rust (stable), Node LTS, WebView2 Runtime, MSVC Build Tools
- [x] `git init`, `.gitignore` (target, node_modules, dist)
- [x] Criar app Tauri 2 + Vite + Svelte + TS (`npm create tauri-app`)
- [x] Habilitar feature `unstable` do Tauri (multi-webview) e fixar versão
- [x] Nome Kite, identifier `com.kite.browser` (ícones ainda são os padrão do Tauri)
- [x] `cargo fmt`, `clippy`, ESLint e Prettier configurados (`npm run lint`, `npm run format:check`)
- [x] Profile release otimizado (ver `docs/PERFORMANCE.md`)
- [x] CI básico (GitHub Actions): fmt + clippy + build
- [x] Estrutura de pastas dos módulos Rust (vazios, conforme ARQUITETURA)

## Critério de aceite
`npm run tauri dev` abre janela (conferido: `kite.exe` iniciou e o frontend carregou); `cargo clippy` sem warnings; CI verde (ainda não rodou no GitHub).

## Notas
Registrar versões usadas (Tauri, Rust, Node) em `docs/ARQUITETURA.md`.
