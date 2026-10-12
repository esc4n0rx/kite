# T07: Downloads ✅ (concluída em 2026-10-12; acelerador de downloads fica como T07b, ver abaixo)

**Depende de:** T03, T05

## Checklist
- [x] Interceptar downloads da webview (evento nativo de download)
- [x] Pasta padrão configurável; opção "perguntar onde salvar"
- [x] Tabela `downloads` (nome, origem, caminho, tamanho, estado)
- [x] Popover estilo macOS com lista, progresso, pausar/cancelar, abrir pasta/arquivo
- [x] Notificação ao concluir (aviso na barra de título + sidebar; toast nativo do Windows fica para depois)
- [x] Nome de arquivo seguro (sanitização, conflitos `arquivo (1).ext`)
- [x] Página `kite://downloads`

## Critério de aceite
Baixar arquivos grandes com progresso correto; cancelar funciona; histórico persiste.

## Decisões e resultado (2026-10-12)
- **API nativa do WebView2** (`DownloadStarting` + `DownloadOperation`), não o hook simples do Tauri (que não dá progresso, pausa nem cancelamento). As operações são objetos COM presos à thread da UI: ficam num registro local da thread e os controles chegam por `run_on_main_thread`.
- **Quem escolhe o destino:** por padrão o Kite (pasta configurada ou Downloads do sistema, com nome sanitizado e conflitos `arquivo (1).ext`, inclusive entre downloads simultâneos); com "perguntar onde salvar", o WebView2 mostra o diálogo dele e o Kite só acompanha.
- **Segurança do nome:** só o último componente do caminho, sem caracteres proibidos, sem nomes reservados do Windows (`CON`, `NUL`...), sem espaços/pontos no fim, até 200 caracteres preservando a extensão.
- **"Abrir" nunca executa programas:** para `.exe`, `.msi`, `.bat`, `.ps1`, `.lnk` etc. mostra o arquivo na pasta.
- **Estado:** em memória durante a sessão (progresso com velocidade por média móvel e tempo restante, avisos limitados a 4 por segundo) e no SQLite no início e no fim (`downloads`, migration 2). Ao abrir o app, o que ficou "em andamento" vira "interrompido".
- **UI:** botão na sidebar com andamento ("Baixando (n)" + barra), popover no overlay (pausar, retomar, cancelar, abrir, mostrar na pasta, remover, limpar), página `kite://downloads` (`Ctrl+J`) com busca e configurações (pasta via diálogo nativo, perguntar onde salvar). A página usa a API interna com token, como histórico e favoritos.
- **Suspensão de abas (T06):** aba com download em andamento ou pausado não dorme nem é descartada.
- **Bug encontrado nos testes:** uma navegação que vira download é abortada pelo WebView2 e chega como "conexão perdida" (no início, ao pausar e ao cancelar), o que trocava a página da aba pela página de erro. Agora esse tipo de erro espera 400 ms e só aparece se nenhum download começou ou parou na aba nos últimos 3 s; a aba também volta ao endereço anterior (`Tab::undo_navigation`). Um erro de verdade continua aparecendo (testado).
- **Validado no app real** (`KITE_SELFTEST=downloads`, servidor local com limite de velocidade e `Range`): progresso parcial e velocidade, arquivo de 6 MB íntegro, conflito de nome, pausa (para de receber), retomada via `Range` (arquivo íntegro), cancelamento (sem sobras no disco), persistência, aba protegida enquanto pausado.
- **Não automatizado:** o diálogo "perguntar onde salvar", o seletor nativo de pasta e o fechar-ao-clicar-fora do popover (exigem a janela em primeiro plano).

## T07b: acelerador de downloads (proposta, não implementado)
É viável com um motor próprio atrás do ponto de troca de `downloads/mod.rs`: interceptar o `DownloadStarting`, cancelar o do WebView2 e baixar com N conexões `Range` em paralelo. Só vale quando: método GET, `http(s)` (não `blob:`/`data:`), tamanho conhecido e grande, servidor com `Accept-Ranges: bytes`, e o ganho depende de o servidor/CDN limitar a velocidade **por conexão** (muitos não limitam; nesse caso não há ganho). Exige repassar cookies, `Referer` e `User-Agent` da sessão (o `CookieManager` do WebView2 dá os cookies), tratar URLs assinadas que expiram, gravar em partes e juntar, e retomar. Prova de valor: medir contra um servidor local com limite por conexão antes de ligar por padrão; opt-in na configuração, com queda automática para o download normal.
