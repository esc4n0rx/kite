# T06: Performance e RAM

**Depende de:** T03, T05

## Checklist
- [ ] Script de benchmark (startup, RAM nos 4 cenários de `docs/PERFORMANCE.md`)
- [ ] Baseline registrada em `docs/benchmarks/`
- [ ] Suspensão de abas inativas (WebView2 `TrySuspend` ou descarte da webview + restauração de URL/scroll)
- [ ] Timer configurável (ex.: suspender após 5 min); nunca suspender aba com áudio, download ou chamada
- [ ] Indicador visual de aba suspensa; reativa ao selecionar
- [ ] Lazy-load de webviews de abas restauradas
- [ ] Flags do WebView2 para reduzir memória (testar `--disable-features`, `--js-flags=--max-old-space-size` etc., medindo cada uma)
- [ ] Medir e reduzir bundle da UI e tempo de boot
- [ ] Otimizar profile release (LTO, strip, opt-level) e comparar tamanho/velocidade
- [ ] Opcional: modo "economia de memória" agressivo

## Critério de aceite
Metas de `docs/PERFORMANCE.md` atingidas ou justificadas com dados; nova baseline publicada.
