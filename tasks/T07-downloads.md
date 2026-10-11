# T07: Downloads

**Depende de:** T03, T05

## Checklist
- [ ] Interceptar downloads da webview (evento nativo de download)
- [ ] Pasta padrão configurável; opção "perguntar onde salvar"
- [ ] Tabela `downloads` (nome, origem, caminho, tamanho, estado)
- [ ] Popover estilo macOS com lista, progresso, pausar/cancelar, abrir pasta/arquivo
- [ ] Notificação ao concluir
- [ ] Nome de arquivo seguro (sanitização, conflitos `arquivo (1).ext`)
- [ ] Página `about:downloads`

## Critério de aceite
Baixar arquivos grandes com progresso correto; cancelar funciona; histórico persiste.
