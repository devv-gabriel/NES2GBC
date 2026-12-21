# Perfis de configuração

[Português](perfis.md) | [English](en/profiles.md) | [Español](es/perfiles.md)

Um perfil é o conjunto de decisões de conversão que variam por ROM:
espelhamento que a placa manda contra o cabeçalho, política de tela,
tick de som, tetos de desempenho. Em vez de exceções espalhadas pelo
código, cada decisão é um **dado nomeado, com origem declarada**,
resolvido no PC em tempo de compilação. Nada de perfil é interpretado
na ROM gerada — o rebaixador recebe valores finais e emite constantes,
então perfil não custa desempenho no GBC.

Sem perfil informado, o comportamento é o de sempre: a resolução
automática (padrão → mapper → jogo) reproduz o comportamento anterior
à etapa 9, e a ROM do Antarctic Adventure sai **byte-idêntica** à da
etapa 8.

## Precedência

Da menor para a maior — cada camada só declara o que muda, e o resto
herda da camada anterior:

1. **Padrão genérico** — os valores de fábrica (tabela abaixo).
2. **Perfil do mapper** — camada embutida por mapper (0/NROM,
   1/MMC1, 2/UxROM, 3/CNROM). Hoje herda o genérico; o MMC1 declara
   o limite de ainda não gerar `.gbc`.
3. **Perfil do jogo** — identificado pelo **CRC32 de PRG+CHR** do ROM.
   Hoje há um: o **Antarctic Adventure**, que força
   `espelhamento = vertical` porque a placa KONAMI-NROM-128 usa
   espelhamento vertical mesmo quando o cabeçalho da tradução diz
   horizontal. É dado declarado, não exceção escondida no oráculo
   nem no gerador.
4. **Perfil escolhido** — `--perfil <nome-ou-arquivo>` na CLI, ou o
   seletor de perfil na GUI. Nomes embutidos: `automatico`,
   `generico`, `mapper-0`, `mapper-1`, `mapper-2`, `mapper-3`,
   `antarctic-adventure`; qualquer outro valor é tratado como caminho
   de um arquivo `.perfil`.
   - `automatico` (o padrão quando nada é informado) não força nada:
     valem as camadas de mapper e jogo.
   - `generico` **pula** as camadas de mapper e jogo — é como se
     testa "e se não houvesse exceção?". No Antarctic, isso significa
     voltar ao espelhamento do cabeçalho.
5. **Ajustes manuais** — `--ajuste chave=valor`, repetível, maior
   precedência de todas. Mesma validação do arquivo `.perfil`.

Toda conversão declara o resultado: nome do perfil, CRC32, camadas
aplicadas e a **origem de cada decisão**, mais os limites declarados.
Se um número ou uma política surpreender, o relatório diz de qual
camada veio.

## Formato do arquivo `.perfil`

Texto simples, uma decisão por linha, `chave = valor`. `#` comenta
(linha inteira ou depois do valor), linhas em branco são ignoradas.
Chaves e valores são em pt-BR sem acento, como os identificadores do
código. Exemplo completo:

```ini
# Meu perfil para um jogo mapper 0 com HUD teimoso
nome = meu-jogo
espelhamento = vertical
tela.politica = faixa-window
apresentacao.faixa_hud = sim
som.tick_desacoplado = automatico
desempenho.teto_fila_nmi = 32
desempenho.teto_ticks_audio = 3
desempenho.rede_neural = nao
descoberta.quadros_trace = 1800
limite = texto livre declarando um limite conhecido
```

Um arquivo parcial é válido: declare só o que muda e o resto herda
das camadas anteriores. `limite` pode repetir — cada linha vira um
limite declarado no relatório (limites repetidos idênticos são
deduplicados na resolução).

## Chaves

| Chave | Valores | Padrão | O que decide |
|---|---|---|---|
| `nome` | texto não vazio | `generico` | nome do perfil no relatório |
| `espelhamento` | `cabecalho`, `horizontal`, `vertical`, `quatro-telas` | `cabecalho` | espelhamento de nametables: seguir o cabeçalho iNES ou forçar |
| `tela.politica` | `faixa-window`, `corte`, `camera` | `faixa-window` | política de adaptação 256×240 → 160×144 (ver abaixo) |
| `apresentacao.faixa_hud` | `sim`, `nao` | `sim` | faixa comprimida de HUD/logo na camada Window ligada ou não |
| `som.tick_desacoplado` | `automatico`, `ligado`, `desligado` | `automatico` | tick do driver de som desacoplado da lógica (ver abaixo) |
| `desempenho.teto_fila_nmi` | inteiro de 1 a 63 | `32` | teto da fila de NMI pendentes no runtime |
| `desempenho.teto_ticks_audio` | inteiro de 1 a 16 | `3` | teto de ticks de áudio enfileirados |
| `desempenho.rede_neural` | `sim`, `nao` | `nao` | rede neural local ordena tentativas de equivalência no PC (ver abaixo) |
| `descoberta.quadros_trace` | inteiro de 60 a 360000 | `1800` | quadros do roteiro do oráculo que guiam a descoberta/IR |
| `limite` | texto não vazio, repetível | — | limite declarado, impresso no relatório |

Notas por chave:

- **`espelhamento = cabecalho`** confia no cabeçalho iNES. Forçar
  `vertical`/`horizontal`/`quatro-telas` é para placa que discorda do
  cabeçalho (o caso do Antarctic) ou ROM com cabeçalho errado.
- **`tela.politica`**: só `faixa-window` está implementada e medida
  (faixa comprimida em Window + janela da cena, ver
  [`apresentacao-grafica.md`](apresentacao-grafica.md)). `corte`
  (corte direto da janela visível) e `camera` (câmera seguindo o
  sprite principal) são reconhecidas no formato como políticas
  futuras declaradas: pedir uma delas é **erro claro** na conversão,
  nunca silêncio nem queda silenciosa para outra política.
- **`apresentacao.faixa_hud = nao`** desliga a faixa de HUD/logo.
  Serve para jogo sem HUD fixo ou para comparar; o HUD do jogo, se
  existir, deixa de ser apresentado pela faixa.
- **`som.tick_desacoplado`** (ver [`som.md`](som.md)):
  `automatico` liga o tick na taxa da tela só se a análise da IR
  provar o padrão do driver (chamador único no NMI, comando atômico,
  rascunho exclusivo, um leitor externo); sem a prova, o tick segue
  por quadro de lógica como no original. `ligado` **exige** a prova —
  sem ela, a conversão recusa com o motivo. `desligado` nunca
  desacopla: o andamento acompanha a lógica.
- **`desempenho.teto_fila_nmi`** acima de 63 é recusado porque os
  bits do tick de áudio colidiriam. Teto menor descarta NMI pendente
  mais cedo sob carga; maior segura mais trabalho atrasado.
- **`desempenho.teto_ticks_audio`** é o teto da fila de ticks do
  driver de som; sob carga a fila satura no teto (custo declarado em
  [`som.md`](som.md)).
- **`desempenho.rede_neural = sim`** liga a rede neural local
  (crate `rede_neural`, Rust puro, sem dependência externa): ela
  classifica os blocos da IR e ordena as tentativas de equivalência
  nativa no PC. Regra dura: a rede só propõe; quem dispõe é a porta
  de prova determinística (reconhecimento exato do padrão), e nada
  que ela ordena muda a ROM sem passar pela prova. Medido na etapa
  10 no Antarctic: treino de ~231 ms, ROM byte-idêntica com e sem
  rede — ganho zero na conversão, por isso o padrão é `nao`.
- **`descoberta.quadros_trace`** maior cobre mais do jogo no roteiro
  do oráculo (mais endereços executados e elevados, ver
  [`ir-semantica.md`](ir-semantica.md)), ao custo de tempo de
  conversão no PC. Não muda o desempenho da ROM gerada.

`apresentacao.faixa_hud` também aceita `true`/`false`, `1`/`0` e
`ligado`/`desligado`; a forma canônica exportada é `sim`/`nao`.

## Comandos

```bash
# Mostra o perfil detectado/resolvido de um ROM, sem converter:
# camadas, cada decisão com origem, limites declarados.
./target/release/nes2gbc perfil jogo.nes

# Exporta o perfil resolvido como .perfil editável (reimportável
# sem perda):
./target/release/nes2gbc perfil exportar jogo.nes jogo.perfil

# Converte com perfil escolhido e ajustes manuais:
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --perfil meu-jogo.perfil
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --perfil generico
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --ajuste espelhamento=vertical --ajuste desempenho.teto_fila_nmi=16
```

`perfil` e `perfil exportar` também aceitam `--perfil` e `--ajuste`,
para ver/exportar exatamente o que uma conversão usaria. Na GUI há
seletor de perfil (automático, genérico, por mapper, jogo conhecido
ou arquivo `.perfil`), botão para ver o perfil detectado com a origem
de cada decisão e exportação para arquivo; a GUI também tem seletor
de idioma pt/en/es.

Fluxo típico para um jogo novo: `perfil jogo.nes` para ver o que foi
detectado → `perfil exportar` → editar o `.perfil` → converter com
`--perfil jogo.perfil` → se funcionar, o arquivo é a receita
reproduzível daquela conversão.

## Erros

Erro de perfil é claro, em pt-BR, e para a conversão — nada é
ignorado em silêncio:

- **Chave desconhecida** — lista as chaves válidas.
- **Valor inválido** — diz o valor recebido e os aceitos
  (ex.: `espelhamento invalido: diagonal (use cabecalho, horizontal, vertical ou quatro-telas)`).
- **Fora da faixa** — diz a faixa (ex.: `desempenho.teto_fila_nmi fora da faixa: 99 (use de 1 a 63; ...)`).
- **Linha sem `=`** — `esperado 'chave = valor'`, com o conteúdo.
- No arquivo, todo erro traz o **número da linha**:
  `perfil invalido na linha 2: chave desconhecida: ...`.
- **Nome embutido desconhecido** em `--perfil` que também não é
  arquivo legível: lista os nomes embutidos e o caminho tentado.
- **`--ajuste` sem `=`**: pede o formato `chave=valor` com exemplo.
- **Política de tela não implementada** (`corte`/`camera`): erro
  claro na conversão, sem gerar ROM com outra política no lugar.
- **`som.tick_desacoplado = ligado` sem a prova na IR**: a conversão
  recusa declarando o motivo, em vez de desacoplar no escuro.

## Limites declarados

- Perfil de jogo hoje só para o Antarctic Adventure (CRC32
  conhecidos); outros jogos usam padrão + mapper até ganharem perfil
  próprio — cobertura e limites continuam declarados por jogo.
- `tela.politica` só tem `faixa-window` implementada; `corte` e
  `camera` são formato reservado, não recurso.
- Perfil não conserta o que é limite de hardware ou de descoberta:
  geometria 256×240→160×144, sprites 64→40 e salto para código não
  descoberto continuam o que são (ver
  [`faq-limitacoes.md`](faq-limitacoes.md)).

## Apresentação (etapa 12)

| Chave | Valores | Padrão genérico |
|---|---|---|
| `apresentacao.hud` | `automatico`, `refluxo`, `compacto`, `faixa-comprimida`, `desligado` | `automatico` |
| `apresentacao.hud_fonte` | `original`, `propria-se-provada`, `propria` | `original` |
| `apresentacao.hud_linhas_max` | inteiro 1–6 | `3` |
| `apresentacao.hud_posicao` | `original`, `topo`, `base` | `original` |
| `apresentacao.hud_confianca_minima` | `provado`, `provavel` | `provado` |
| `apresentacao.logo` | `automatico`, `recompor`, `comprimido`, `original` | `automatico` |
| `apresentacao.texto_tela_cheia` | `nao`, `refluxo` | `nao` |
| `apresentacao.paleta` | `viva-lcd`, `fiel`, `legada` | `viva-lcd` |
| `apresentacao.hud_campo` | repetível: `linha=3 colunas=2-10 destino=0,0` | — |
| `descoberta.quadros_apresentacao` | inteiro 60–360000 | herda `descoberta.quadros_trace` |

Automático sem prova cai para `faixa-comprimida` declarando no
relatório; `refluxo` exigido sem prova recusa com motivo.
`apresentacao.faixa_hud = nao` continua aceito e equivale a
`apresentacao.hud = desligado`; declarar as duas na mesma camada é
erro de conflito. Antarctic declara `hud = refluxo`,
`logo = recompor` e `hud_linhas_max = 4`. Ver
[`maquina-semantica-etapa-12.md`](maquina-semantica-etapa-12.md).

Cor (etapa 13): `apresentacao.paleta = viva-lcd` (padrão) compensa o
LCD reflexivo do GBC para a cor vista no hardware real chegar perto
da referência NES — no emulador parece saturada demais; `fiel` é o
RGB555 mais próximo da referência (monitor); `legada` é a tabela das
etapas até a 12. Com `desempenho.rede_neural = sim`, a rede de cor
propõe entradas da tabela e só entra sugestão com erro de cor exato
menor (porta de prova); desligada por padrão. Ver
[`maquina-semantica-etapa-13.md`](maquina-semantica-etapa-13.md).

## Rede neural por jogo e relato (etapa 15)

O perfil aceita 13 chaves `rede.<frente> = sim|nao` (7 da etapa 14 +
`ilegais`, `mapper_irq`, `camera_jogador`, `audio_detalhe`,
`sram_bateria`, `especiais`), todas `nao` por padrão; ligar frente
nova nunca recusa a conversão. O estado de treino por ROM (CRC)
mora no companheiro `<perfil>.rede` (ou `<rom>.perfil.rede`), texto
versionado local com precisão/regra/confiança/pesos/contraexemplos
por frente e relatos de problema; `rede treinar|estado|exportar|
importar` e `relato registrar|listar|estado` são o contrato com a
GUI. Precisão abaixo da regra determinística desliga a frente e
declara a volta ao determinístico. Detalhes e números em
[`rede-neural-curriculo.md`](rede-neural-curriculo.md).
