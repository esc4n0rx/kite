# T08: Privacidade e segurança

**Depende de:** T03

## Checklist
- [x] Bloqueador de anúncios/trackers em Rust (crate `adblock` do Brave, listas EasyList/EasyPrivacy) com listas embutidas e atualização _(atualiza sozinha a cada 7 dias)_
- [x] Contador de bloqueios por página
- [x] Upgrade automático para HTTPS; aviso em sites HTTP _("Não seguro" no omnibox)_
- [x] Indicador de segurança no omnibox + painel do site _(painel = `kite://privacy`, Ctrl+Shift+P)_
- [x] Gerenciamento de permissões por site (câmera, mic, localização, notificações)
- [x] Modo privado _(aba InPrivate, Ctrl+Shift+N)_
- [x] Limpar dados ao sair (opcional) _(aplicado na abertura seguinte)_
- [x] Do Not Track / Global Privacy Control
- [x] CSP restritiva e capabilities mínimas do Tauri na UI do shell (nunca expor `invoke` às páginas web)
- [x] Revisão de segurança: isolamento entre shell e conteúdo remoto

## Critério de aceite
Sites com muitos anúncios carregam sem eles, sem quebrar sites comuns; páginas externas não conseguem chamar comandos do app.

## Atenção
O isolamento shell ↔ conteúdo remoto é crítico: webviews de conteúdo **não** podem ter acesso à IPC do Tauri.

## Estado (implementado)
Tudo da checklist está no código; **falta validar com o app aberto** (ver `docs/PERFORMANCE.md` para a medição de RAM com o adblock).
- Privacidade: `src-tauri/src/privacy/` (motor, listas, permissões) · API/página: `tabs/privacy_api.rs`, `tabs/privacy_page.rs`.
- Isolamento: ACL explícita em `build.rs` + `capabilities/default.json` (só `shell`/`overlay` chamam comandos).
- Ao registrar um comando novo em `lib.rs`, incluir também em `build.rs` (`COMMANDS`) e na capability.
