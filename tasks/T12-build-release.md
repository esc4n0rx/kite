# T12: Build e release

**Depende de:** todas as anteriores

## Checklist
- [ ] Ícones finais e nome definitivo
- [ ] Bundles: Windows (MSI/NSIS), depois macOS (dmg) e Linux (AppImage/deb)
- [ ] Instalador pequeno; checar bootstrapper do WebView2
- [ ] Assinatura de código (Windows; notarização no macOS)
- [ ] Auto-update com `tauri-plugin-updater` (chave de assinatura, manifesto de releases)
- [ ] CI/CD: build por tag, artefatos publicados em GitHub Releases
- [ ] Suíte de testes e smoke test antes do release
- [ ] Benchmark final e registro em `docs/benchmarks/`
- [ ] README final, changelog (`CHANGELOG.md`), licença
- [ ] Política de privacidade simples (sem telemetria por padrão)

## Critério de aceite
Instalar em máquina limpa, usar, e atualizar para nova versão automaticamente.
