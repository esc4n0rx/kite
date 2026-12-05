# Publicar uma versão

O pipeline `.woodpecker/release.yaml` roda em tags `v*`: gera o instalador NSIS num agente
Linux, assina, monta o `latest.json` e cria um **rascunho** de release em
`github.com/esc4n0rx/kite`.

## Preparação (uma vez)
1. Criar o repositório `esc4n0rx/kite`. O atualizador baixa de
   `releases/latest/download/latest.json` sem autenticação, então as releases precisam ser
   **públicas**. Para manter o código privado, use um repositório separado só de releases e troque
   o endereço em `src-tauri/tauri.conf.json`, em `scripts/latest-json.mjs` e no passo `release`.
2. Ativar o repositório no Woodpecker.
3. Cadastrar os segredos, **somente para o evento `tag`**:

   | Segredo | Conteúdo | Restringir à imagem |
   |---|---|---|
   | `tauri_signing_private_key` | conteúdo de `~/.tauri/kite.key` | `node:24-trixie` |
   | `tauri_signing_private_key_password` | a senha da chave | `node:24-trixie` |
   | `github_token` | token com escrita em releases do repositório | `woodpeckerci/plugin-release` |

Guarde cópia de `kite.key` e da senha: sem elas, quem já instalou não recebe mais atualizações.

## Cada versão
1. Mudar a versão em `src-tauri/tauri.conf.json` **e** em `src-tauri/Cargo.toml`.
2. Commit, `git tag vX.Y.Z`, `git push --tags`.
3. Testar o instalador do rascunho no Windows e publicar. Só depois de publicada a versão é
   oferecida a quem já usa o Kite.

## Limites
- Sem certificado de assinatura de código, o Windows (SmartScreen) alerta na primeira instalação.
  A assinatura do atualizador é outra coisa e não evita esse alerta.
- O pipeline não roda os testes do Rust (não dá para executar binários Windows no Linux): rode
  `cargo test` antes de criar a tag.
