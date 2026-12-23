# prao-search

Procura referências como substrings em ficheiros de texto, percorrendo cada ficheiro linha a linha. Para cada linha com correspondências, escreve a linha uma vez no ficheiro `<nome-original>.FIX` e cria um registo CSV por referência encontrada.

## Utilização

```sh
cargo run --release
```

Na pasta de onde o programa é executado têm de existir `refs.txt` e a pasta `input`. O programa procura todos os ficheiros dentro de `input`, incluindo subpastas. O relatório CSV é criado automaticamente na pasta de execução, com o nome `prao-search-YYYYMMDD_HH-mm-ss.csv`; usa `;` como separador e contém as colunas `referencia`, `ficheiro`, `linha` e `numero_linha`. Os ficheiros `.FIX` são criados na pasta `output`. Cada um mantém o nome do original com `.FIX` acrescentado e inclui as linhas correspondentes, mantendo o conteúdo original.

A pesquisa distingue maiúsculas de minúsculas. As referências são lidas como UTF-8, uma por linha; linhas vazias são ignoradas e referências repetidas são consolidadas.

## Windows 11

Depois de descarregar e extrair `prao-search-windows-x64.zip`, coloca `refs.txt` e a pasta `input` junto de `prao-search.exe`. Abre o PowerShell nessa pasta e executa:

```powershell
.\prao-search.exe
```

Os ficheiros `.FIX` ficam em `output`; o relatório CSV é criado na pasta atual. O nome usa hífen em `HH-mm-ss`, porque o Windows não permite dois-pontos (`:`) em nomes de ficheiro.

## Gerar o executável no GitHub

A Action em `.github/workflows/windows-build.yml` compila o executável para Windows x64. No GitHub, abre **Actions → Build Windows executable → Run workflow**. No fim, descarrega `prao-search-windows-x64` na secção **Artifacts** da execução. Também compila automaticamente quando é enviada uma tag cujo nome começa por `v`.
