# T08: Privacidade e segurança

**Depende de:** T03

## Checklist
- [ ] Bloqueador de anúncios/trackers em Rust (crate `adblock` do Brave, listas EasyList/EasyPrivacy) com listas embutidas e atualização
- [ ] Contador de bloqueios por página
- [ ] Upgrade automático para HTTPS; aviso em sites HTTP
- [ ] Indicador de segurança no omnibox + painel do site (permissões, cookies)
- [ ] Gerenciamento de permissões por site (câmera, mic, localização, notificações)
- [ ] Modo privado (janela/aba com data directory efêmero)
- [ ] Limpar dados ao sair (opcional)
- [ ] Do Not Track / Global Privacy Control
- [ ] CSP restritiva e capabilities mínimas do Tauri na UI do shell (nunca expor `invoke` às páginas web)
- [ ] Revisão de segurança: isolamento entre shell e conteúdo remoto

## Critério de aceite
Sites com muitos anúncios carregam sem eles, sem quebrar sites comuns; páginas externas não conseguem chamar comandos do app.

## Atenção
O isolamento shell ↔ conteúdo remoto é crítico: webviews de conteúdo **não** podem ter acesso à IPC do Tauri.
