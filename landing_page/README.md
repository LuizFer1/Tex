# Landing do Tex 1.0

Abra `index.html` com dois cliques. Não tem build nem dependência: é HTML, CSS e JavaScript.

## Publicar na Vercel

No projeto importado deste repositório, o diretório raiz é `landing_page`, o framework é Other e o comando de build fica vazio. O `.vercelignore` deixa de fora `engine/`, `mascote/` e `tools/`, que são as fontes do motor, do desenho e dos testes.

Troque no `index.html`:

- a versão e o tamanho do instalador, em `.fine`, a cada versão;
- o endereço em `og:url` e `og:image`, se o domínio mudar;
- `222 MB`, `67 MB`, `155 MB` e `0%`, na seção `.nap`, se medir de novo em outra máquina: são o working set dos dois processos (o app e o serviço de busca), a soma deles e o uso do processador com o Tex parado.

O navegador guarda só o tema (`tex-theme`) e o idioma (`tex-lang`). O aviso de copyright do rodapé fica igual nas duas línguas.

## O que é real e o que é amostra

| Na página | De onde vem |
| --- | --- |
| Contas, datas, fusos, máscaras, geradores, nomes dos comandos, posição das janelas, ordem dos arquivos | O código Rust do Tex, compilado para WebAssembly (`js/engine.wasm.js`) |
| Lista de arquivos, apps e cópias antigas | Amostra inventada, em `js/tex.js` |
| Bloquear, desligar, encaixar janela, tema escuro | Só mexem na página |
| O que o visitante copia | Fica na memória da aba e some ao recarregar |

Se o WebAssembly não carregar, a busca na amostra continua. Sem JavaScript, aparece o retrato gravado entre `<!--js-->` e `<!--/js-->` no `index.html`.

## Refazer o motor

Precisa do alvo `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`). O `engine/` usa as crates deste repositório e compila os arquivos de comando do `tex-app`; se eles mudarem, refaça.

```sh
cd engine
cargo build --release --target wasm32-unknown-unknown
node test.mjs target/wasm32-unknown-unknown/release/tex_web.wasm
node pack.mjs target/wasm32-unknown-unknown/release/tex_web.wasm ../js/engine.wasm.js
```

## Mascote

`mascote/tex.mjs` desenha o Tex em vetor, com a geometria da arte original e um filtro de luz único para o volume. `node mascote/render.mjs` regrava `assets/mascote/*.svg` e `js/mascot.js`.

`node tools/png.mjs` gera em `mascote/png/` as mesmas poses em PNG, com os nomes e tamanhos de `crates/tex-app/ui/assets/`.

## Ferramentas

Precisam do Chrome e do `playwright-core`; se o Node não o achar, aponte `PLAYWRIGHT_DIR` para a pasta `node_modules/` que o contém.

- `node tools/testar.mjs`: confere os comandos, o histórico, o teclado e as frases em português e inglês. Imprime `ok` ou `FAIL` por linha.
- `node tools/retrato.mjs`: regrava o retrato sem JavaScript no `index.html` e a imagem `assets/og.png`. Rode depois de mudar textos ou o `js/tex.js`.
- `node tools/png.mjs`: regrava `mascote/png/`.

## Licenças

Nunito e IBM Plex Mono: SIL OFL, em `fonts/`. Ícones Phosphor: MIT, em `assets/LICENSE-phosphor.txt`. O código do Tex segue a licença do repositório.
