# T06: Performance e RAM ✅ (concluída em 2026-10-12)

**Depende de:** T03, T05

## Checklist
- [x] Script de benchmark (startup, RAM nos 4 cenários de `docs/PERFORMANCE.md`)
- [x] Baseline registrada em `docs/benchmarks/`
- [x] Suspensão de abas inativas (WebView2 `TrySuspend` ou descarte da webview + restauração de URL/scroll)
- [x] Timer configurável (ex.: suspender após 5 min); nunca suspender aba com áudio, download ou chamada
- [x] Indicador visual de aba suspensa; reativa ao selecionar
- [x] Lazy-load de webviews de abas restauradas
- [x] Flags do WebView2 para reduzir memória (testar `--disable-features`, `--js-flags=--max-old-space-size` etc., medindo cada uma)
- [x] Medir e reduzir bundle da UI e tempo de boot
- [x] Otimizar profile release (LTO, strip, opt-level) e comparar tamanho/velocidade
- [ ] Opcional: modo "economia de memória" agressivo

## Critério de aceite
Metas de `docs/PERFORMANCE.md` atingidas ou justificadas com dados; nova baseline publicada.

## Resultado (2026-10-12; dados em `docs/benchmarks/2026-10-12-t06.md`)
- **Suspensão em duas camadas**: dormir (5 min, `TrySuspend`) e descartar (30 min, webview destruída; a aba vira `Suspended` e recarrega ao ser ativada, já com a infraestrutura de sessão da T05). Medido: dormir poupa só ~4% da RAM (vale por CPU/bateria); **descartar poupa 55%** (10 abas: 832 → 372 MB). Política pura e testada em `tabs/model.rs` (`due`); ações e timers em `tabs/lifecycle.rs`. Limites em `settings` (`tabs.sleep_minutes`/`tabs.discard_minutes`, `0` desliga; a tela é da T11).
- **Proteções**: nunca a aba ativa; aba tocando áudio (`IsDocumentPlayingAudio`) recomeça a contar. **Não protegido**: chamada com câmera/microfone (o WebView2 não informa) e downloads (T07 ainda não existe: ligar quando existir).
- **Indicador**: aba em espera/descartada aparece esmaecida, com explicação no tooltip.
- **Startup**: a primeira aba e o overlay saíram do `setup` (criados em segundo plano depois do shell). UI pintada ≈ 600 ms (quente); o piso é a criação do primeiro controller do WebView2 (~370 ms), então a meta de 400 ms foi reajustada para 700 ms.
- **RAM**: o app em si usa 12,5 MB; os 276 MB do shell vazio são a infraestrutura do WebView2 (GPU 109 MB). Meta passou a medir o app.
- **Flags**: 8 medidas, nenhuma adotada (sem ganho, ou ganho com risco de robustez). `--in-process-gpu` e `--process-per-site` ficam como candidatas ao modo "economia" (item opcional, não feito).
- **Release**: `opt-level = "s"` (−27% de tamanho, CPU igual). **Bundle**: página `/dev` e fontes não usadas removidas (498 → 391 KB).
- O default de descarte (30 min) foi aprovado antes dos dados; como dormir quase não poupa RAM e descartar poupa muito, vale reconsiderar um descarte mais cedo (ex.: 10–15 min) quando houver a tela de configurações.
