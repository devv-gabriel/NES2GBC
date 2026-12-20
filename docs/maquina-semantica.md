# nes2gbc — arquitetura da máquina semântica

Documento de arquitetura a partir da proposta de Gabriel (19/12/2026):

> "Criar uma máquina semântica de NES (uma espécie de emulador bem fiel) e
> uma máquina semântica de GBC (muito fiel ao hardware). Isso sim criaria um
> port completo da ROM de NES para o GBC... aqui não trabalhamos mais
> tradução código por código, já que as diferenças fazem com que tudo fique
> inviável, mas uma máquina semântica sim."

E a confirmação dele sobre onde isso roda:

> "A máquina semântica roda num PC e gera o intermediário e depois gera
> outra ROM GBC... as máquinas conversam entre si, mas é uma coisa só."

Ou seja: **nada de emulador dentro do GBC**. As duas máquinas semânticas
rodam no PC, como um sistema único, conversando entre si. A máquina do NES
produz significado (efeitos, intenção, estado); a máquina do GBC consome
esse significado e o materializa no hardware alvo; entre elas há
verificação contínua. O produto é uma representação intermediária (IR)
explícita e, dela, uma ROM `.gbc` nativa em SM83.

Este documento traz: o diagnóstico de por que a tradução opcode a opcode
(estado 0.5.5) ficou ruim, a medição que descarta o emulador dentro do GBC,
o desenho do sistema único no PC, um protótipo de elevação semântica sobre
um recorte real do Antarctic Adventure com teste diferencial, o que se
reaproveita da 0.5.5, o plano em etapas e os riscos. Não promete o port
completo: cada etapa tem um critério de medição.

---

## 1. Diagnóstico: por que opcode a opcode falhou

A 0.5.5 traduz cada instrução 6502 para uma sequência SM83 equivalente e
deixa um runtime genérico no GBC interpretar em tempo de execução tudo o
que não é CPU: escritas em registradores da PPU/APU, rolagem, DMA de OAM,
paletas. O resultado medido: título ~60 e partida ~33–36 quadros de
lógica/s no PyBoy, HUD e logo comprimidos para caber, som convertido mas
esticável. Gabriel avaliou: "está muito ruim". O diagnóstico técnico:

1. **O significado fica espalhado.** Uma escrita em `$2007` não é um
   significado; é um byte. O que ela significa (tile, atributo, paleta,
   em que janela do quadro, com qual rolagem vigente) só existe na soma
   de dezenas de instruções vizinhas e do estado da PPU. Traduzindo
   opcode a opcode, esse significado nunca é representado: ele é
   redescoberto, mal, pelo shim genérico em tempo de execução, quadro a
   quadro, pagando ciclos do GBC por isso.
2. **Apresentação vira remendo.** A geometria 256×240 → 160×144, o HUD,
   os 64 sprites do NES contra 40 do GBC: nada disso é problema de
   instrução, é problema de política de apresentação. Sem uma camada que
   enxergue "isto é o HUD, isto é o logo, isto é a pista", cada solução
   (faixa Window comprimida, corte lateral) é um remendo local que briga
   com os outros.
3. **Temporização implícita.** No NES, *quando* a escrita acontece (dentro
   ou fora do VBlank, antes ou depois do sprite 0) faz parte do
   significado. A tradução local preserva a ordem das instruções, mas não
   o orçamento de tempo; com a partida a ~35 quadros/s, tudo o que dependia
   de tempo (música, rolagem, splits) estica ou quebra.
4. **Desempenho gasto simulando a máquina, não o jogo.** Flags preguiçosas,
   estado do 6502 em registradores, despachante: a 0.5.4/0.5.5 gastou o
   esforço otimizando a *simulação da CPU*, porque a tradução local obriga
   o código gerado a manter o estado do 6502 fiel instrução a instrução,
   mesmo onde o jogo só queria "some 1 na velocidade". Sem elevação, não
   há onde aplicar otimização semântica (eliminar flag morta, fundir
   escrita de par $2006, transformar laço de cópia em HDMA).
5. **Correção sem oráculo.** Cada defeito (espelhamento vertical contra o
   cabeçalho, OAM truncada, "E" deformado no título) foi achado por
   inspeção visual e corrigido localmente. Não existe uma referência
   executável do que o jogo *deveria* fazer para comparar automaticamente,
   quadro a quadro. Sem oráculo, "100% funcional" é opinião.

A ideia de Gabriel ataca os cinco pontos: representar o significado uma
vez, no PC, com as duas máquinas fiéis conversando — e gerar código nativo
a partir do significado, não da forma.

## 2. Orçamento de ciclos e a medição do interpretador

Antes do desenho, a pergunta que decide onde a máquina semântica pode
viver: ela caberia *dentro* do GBC, como emulador em tempo de execução?

**Orçamento.** O NES (NTSC) roda a 1.789.773 Hz, com 29.780,67 ciclos por
quadro a 60,0988 quadros/s. O GBC em velocidade dupla roda a 8.388.608
ciclos T/s, ou seja ~139,6 mil ciclos T por quadro do NES. Razão:
**~4,69 ciclos T do GBC por ciclo do NES**. Com instrução 6502 média de
3,5 ciclos, o orçamento para tempo real integral é **~16,4 ciclos T por
instrução 6502** — incluindo aí PPU, APU e apresentação.

**Medição.** Construímos um protótipo mínimo de interpretador 6502 em SM83
dando a ele a melhor chance honesta: estado do 6502 residente em
registradores, PC mapeado no SP do SM83 (busca de opcode+operando em 12T),
despacho por tabela de saltos inline, flags preguiçosas, memória mapeada
direto sem tradução de endereço cara, 45 opcodes com flags corretas
(16/16 no teste de flags/ramos). Rodando no PyBoy em modo CGB, velocidade
dupla verificada (KEY1 lido de volta e razão dupla/simples = 2,000):

| Laço 6502 | Instruções 6502/s (dupla) | Ciclos T/instrução |
|---|---:|---:|
| Representativo (52 instr./volta, mistura calibrada pelo PRG do Antarctic) | **79.492** | **105,5** |
| Apertado INX/BNE | **77.723** | **107,9** |

Tempo real integral pede ~511 mil instruções/s (instrução média de 3,5
ciclos). O interpretador entrega **15,5% da CPU do NES, só o núcleo** —
sem PPU, sem APU, sem mapper, sem interrupções, sem JSR/RTS (o Antarctic
usa JSR intensamente e o laço de teste nem incluiu, o que favorece o
interpretador). Faltam **6,4×**. Pior: só o despacho custa 60 ciclos
T/instrução contra um orçamento de 16,4 — mesmo com handlers de custo
zero, o teto seria 27% da CPU do NES. Nenhuma micro-otimização fecha
isso. Em quadros de lógica/s, só CPU: jogo usando 100% da CPU do NES →
9,3; 50% → 18,7; 30% → 31,1. A tradução nativa atual já faz ~33–36
*incluindo* gráficos e som.

**Conclusão medida:** emulador dentro do GBC está descartado, exatamente
como Gabriel definiu. A máquina semântica vive no PC, em tempo de
compilação, e o GBC recebe código nativo. O interpretador sobrevive, no
máximo, como rede de segurança rara para saltos indiretos não resolvidos
— nunca como caminho principal. Protótipo e método em
`interpretador/` (README, gerador, script de medição, ROMs de teste sem
conteúdo do jogo).

## 3. O sistema único no PC: duas máquinas conversando

```
                        PC — um sistema só
 ┌──────────────────────────────────────────────────────────────┐
 │                                                              │
 │  ROM .nes                                                    │
 │     │                                                        │
 │     ▼                                                        │
 │  ┌────────────────────┐   efeitos, estado,   ┌────────────┐  │
 │  │ MÁQUINA SEMÂNTICA  │   perguntas de custo │ MÁQUINA    │  │
 │  │ DO NES             │ ───────────────────► │ SEMÂNTICA  │  │
 │  │ (oráculo fiel:     │                      │ DO GBC     │  │
 │  │  CPU+PPU+APU+      │ ◄─────────────────── │ (hardware  │  │
 │  │  mapper, execução  │   capacidades,       │  alvo fiel:│  │
 │  │  concreta e        │   custos, políticas  │  BG/Window/│  │
 │  │  simbólica, traces)│   de apresentação    │  sprites/  │  │
 │  └─────────┬──────────┘                      │  HDMA/som) │  │
 │            │                                 └─────┬──────┘  │
 │            ▼                                       ▼         │
 │     ┌───────────────────────────────────────────────────┐    │
 │     │ IR SEMÂNTICA (o intermediário explícito)          │    │
 │     │ blocos · variáveis · efeitos tipados · contratos  │    │
 │     │ de chamada · orçamento de tempo · apresentação    │    │
 │     └──────────────────────┬────────────────────────────┘    │
 │                            ▼                                 │
 │              rebaixamento para SM83 nativo                   │
 │              (alocação de registradores, layout de bancos,   │
 │               shims gerados específicos, runtime mínimo)     │
 │                            │                                 │
 │     verificação diferencial│ (contínua, entre as máquinas)   │
 │     oráculo NES × IR × SM83 simulado/PyBoy, quadro a quadro  │
 └────────────────────────────┼─────────────────────────────────┘
                              ▼
                         ROM .gbc nativa
```

"As máquinas conversam" é literal no desenho: não são dois programas em
sequência, é um protocolo dentro de um sistema só.

- A máquina do NES **pergunta**: "este efeito de vídeo precisa acontecer
  nesta janela do quadro; quanto custa materializar?" "Este laço copia
  256 bytes para a VRAM; há transferência em bloco?"
- A máquina do GBC **responde com capacidade e custo**: HDMA transfere
  16 bytes em 8 ciclos T no VBlank; Window cobre o HUD sem split; sprites
  são 40, não 64 — este efeito precisa de política de corte.
- Onde o custo não cabe no orçamento do quadro, a conversa volta: a IR é
  reescrita (fundir escritas, pré-computar tabela, mudar a política de
  apresentação) **antes** de gerar código — não remendada depois, no GBC,
  em tempo de execução.
- A verificação é parte da conversa: cada rebaixamento é conferido contra
  o oráculo do NES. Divergência é defeito do compilador, achado no PC,
  não sintoma visual no emulador do Gabriel.

### 3.1 Máquina semântica do NES (especificação/oráculo)

Modelo executável fiel de CPU 6502 + PPU + APU + mapper, rodando no PC
sem limite de tempo real. Papéis:

1. **Oráculo de comportamento.** Executa o jogo de verdade (entradas
   gravadas/reproduzidas) e produz a verdade de referência: RAM por
   quadro, sequência de efeitos de vídeo/áudio, OAM, paletas, rolagem.
   É contra isso que tudo o mais é verificado. Para não confiar só no
   modelo próprio, o oráculo é validado contra emulador NES fiel de
   referência fora do projeto (ex.: Mesen/FCEUX em modo headless) e
   ROMs de teste de CPU (nestest e afins) — seção 5.
2. **Motor de descoberta guiada.** A descoberta de código deixa de ser
   só estática: traces do oráculo dizem o que executou, com que banco e
   para onde saltou cada salto indireto. Código não alcançado continua
   marcado como desconhecido, nunca chutado.
3. **Elevador.** Transforma o código descoberto em IR semântica (3.3):
   blocos básicos, variáveis nomeadas quando a análise prova o papel
   (sombra de máscara, rolagem_x), efeitos classificados por domínio,
   contratos de chamada (o que cada rotina preserva/destrói), e o
   orçamento de tempo de cada trecho (ciclos do NES por quadro, janelas
   de VBlank/sprite 0).

### 3.2 Máquina semântica do GBC (alvo fiel)

Modelo do hardware alvo como **catálogo de capacidades com custo**, não
como lista de instruções:

- **Vídeo:** BG 32×32 com atributos por tile (VRAM banco 1), Window,
  40 sprites (10/linha), paletas RGB555 (8 BG + 8 OBJ), HDMA/GDMA,
  interrupções VBlank/LYC/STAT, velocidade dupla.
- **Som:** CH1 (pulso+sweep), CH2 (pulso), CH3 (wave), CH4 (ruído),
  envelopes e length counters com os passos reais do hardware.
- **Memória e bancos:** MBC5, WRAM em bancos, HRAM, VRAM em bancos;
  layout decidido com custo (troca de banco não é grátis).
- **Custo em ciclos T** de cada materialização, para a conversa da
  seção 3 decidir com número, não com esperança.

Ela também é o **rebaixador**: IR → SM83 nativo com alocação de
registradores sobre blocos (não instrução a instrução), seleção de
instruções por padrão semântico (laço de cópia → HDMA ou `ld [hl+],a`
desenrolado; escrita de par → registrador de 16 bits), e **shims gerados
específicos** para os efeitos daquele jogo — em vez do shim genérico que
interpreta registradores da PPU em tempo de execução.

### 3.3 A IR semântica (o intermediário)

O intermediário que Gabriel pediu é explícito, inspecionável e em pt-BR.
Ele expressa efeitos e intenção:

- **Blocos básicos** com arestas tipadas (queda, desvio, chamada, retorno,
  salto indireto resolvido/não resolvido).
- **Estado nomeado:** variáveis de página zero/RAM com papel provado pela
  análise; onde o papel não é provado, endereço cru marcado como tal.
- **Efeitos tipados por domínio**, por exemplo:
  `DefinirMascaraPPU(valor)`, `DefinirControlePPU(valor)`,
  `TransferirOAM(pagina)`, `DefinirRolagem(x, y)`,
  `EscreverVRAM(endereco, bytes, janela)`, `EscritaAPU(registrador, valor)`,
  `LerJoypad()`. Cada efeito carrega sua janela de tempo permitida.
- **Contratos de chamada:** preserva/destrói registradores e flags,
  efeitos possíveis, custo em ciclos do NES.
- **Apresentação separada da lógica:** a IR diz "HUD com estes campos";
  *como* isso vira Window comprimida, fonte redesenhada ou área
  redesenhada é política da máquina do GBC, trocável sem tocar na lógica
  do jogo. É aqui que o problema geométrico 256×240 → 160×144 é tratado
  como o que ele é: decisão de apresentação com custo, não defeito de
  tradução.
- **Orçamento de tempo por quadro:** ciclos do NES gastos pela lógica e
  janelas obrigatórias (VBlank para VRAM/OAM), para o rebaixador provar
  que o código SM83 cabe — ou declarar onde não cabe.

## 4. Protótipo: elevação da rotina de NMI do Antarctic Adventure

Para provar que a elevação funciona num recorte real — não em exemplo de
brinquedo — elevamos a **rotina de NMI inteira** do ROM de Gabriel
($F294–$F347, vetor $FFFA conferido, CRC32 PRG+CHR `36024195`). Ela
concentra num só lugar: guarda de reentrada, máscara/controle da PPU,
DMA de OAM, endereço de VRAM, rolagem, som, joypad e uma máquina de
estados sobre página zero. As 7 rotinas chamadas (8 chamadas) viraram
efeitos nomeados com contrato explícito, sem embutir os corpos.

**Estatísticas:** 85 instruções 6502 (180 bytes) → **39 nós de IR em 14
blocos básicos** → **90 instruções SM83** no corpo + 134 nos shims
gerados. A IR encolhe por fusões semânticas (salvar/restaurar
registradores, par $2006, AND+escrita de máscara/controle); o SM83
cresce porque efeito sem correspondente direto custa código real — preço
que no opcode a opcode ficava escondido no runtime genérico, pago todo
quadro sem ser visto.

Exemplos de efeito classificado:

- `LDA $54 / AND #$E7 / STA $2001` →
  `DefinirMascaraPPU(sombra_mascara & ~0x18)` → shim traduz os bits 3/4
  para LCDC preservando o tamanho de sprite vindo do controle.
- DMA `$4014` → `TransferirOAM(pagina 2)` → código gerado convertendo o
  formato NES [Y, tile, atributo, X] para GBC [Y, X, tile, atributo],
  com Y+17 (escondido se Y≥$EF), X+8 (fora se X≥$F8), prioridade e
  flips remapeados.
- Chamada cuja inspeção do corpo provou ser rolagem →
  `DefinirRolagem(rolagem_x, rolagem_y)` → SCX/SCY, com a parte grossa
  (nametable) e a geometria marcadas como política de apresentação.
- `AND #$7F / STA $2000` → controle sem bit 7 → NMI desligado durante
  som/joypad: janela intencional do jogo que **sobrevive ao port** porque
  virou significado, não coincidência de ordem de instruções.

**Teste diferencial:** interpretador 6502 mínimo (só os opcodes do
recorte) contra simulador SM83 mínimo executando o assembly gerado,
chamadas externas interceptadas dos dois lados com o mesmo stub
determinístico. **2.570 casos, 0 divergências** — grade nos limiares da
máquina de estados (5/6/8), trava de reentrada (0/1/2/255), bordas de
OAM e 2.500 casos aleatórios enviesados para as guardas. Comparado por
caso: variáveis de página zero, registradores restaurados, sequência de
chamadas com argumentos, LCDC/IE derivados, SCX/SCY, sombras e OAM GBC
convertida dos 64 sprites.

**O que o protótipo prova:** neste recorte real, elevar para efeitos e
rebaixar com shims explícitos preserva estado e efeitos sob contrato
declarado — e a IR expõe estrutura que a tradução local escondia (trava
protegendo duas seções com granularidade diferente; apagar/restaurar
máscara assimétrico; truque de rolagem repetido todo quadro).

**O que não prova:** descoberta de código (recorte escolhido pelo vetor;
saltos indiretos como `JMP ($0082)` dentro de outras rotinas seguem
exigindo análise e traces); comportamento das 7 rotinas chamadas (stub,
não elevação); código automodificável ou em RAM (ausente no recorte);
temporização fina (DMA de ~513 ciclos no NES vira código imediato;
splits de rolagem e sprite 0 não modelados); geometria/apresentação —
que continua sendo a camada sofrida na 0.5.5, agora com fronteira
explícita em vez de implícita. Arquivos em `elevacao/` (desmontagem,
IR, SM83 gerado, teste e saída).

## 5. Verificação diferencial contra referência fiel

A verificação é o que transforma "parece certo" em número:

1. **Oráculo validado:** a máquina do NES é conferida contra emulador
   fiel de referência fora do GBC (Mesen/FCEUX headless) e ROMs de teste
   (CPU, PPU, APU), reproduzindo as mesmas entradas nos dois. Sem isso,
   o oráculo é só outra opinião.
2. **IR contra oráculo:** interpretador da IR executando os mesmos
   quadros; RAM, efeitos e OAM comparados quadro a quadro.
3. **SM83 contra IR:** código gerado executado em simulador SM83 mínimo
   (por bloco/rotina, como no protótipo) e no PyBoy em modo CGB (jogo
   inteiro); mesmo estado inicial, mesmo estado final e mesma sequência
   de efeitos materializados.
4. **Fuzz de estados:** casos aleatórios enviesados para guardas e
   limiares, como os 2.570 do protótipo, por rotina elevada.
5. **Critério de aceite por etapa:** divergência zero nos casos
   executados e cobertura declarada (o que foi exercitado, o que não
   foi). Cobertura não exercitada é risco declarado, não sucesso
   presumido.

## 6. O que se reaproveita da 0.5.5

O pivô não joga fora o trabalho; muda onde ele mora:

- **Descoberta de código e tabela de opcodes** (crates `descobrir` e
  `mos6502`): viram a entrada do elevador, agora guiados por traces do
  oráculo.
- **Montador SM83 e layout de bancos** (crates `gerar`/`sm83`): o
  rebaixador emite para a mesma infraestrutura.
- **Conversões já provadas:** paleta NES→RGB555, tiles 2bpp planar→
  intercalado, atributos 2×2→por tile, APU→canais do GBC (pulsos
  CH1/CH2, triângulo→wave CH3, ruído→CH4, com frequências exatas e
  validação por captura de áudio), formato de OAM. Na arquitetura nova
  elas deixam de ser shim genérico em tempo de execução e viram
  materialização decidida no PC.
- **Conhecimento do Antarctic Adventure:** espelhamento vertical contra
  o cabeçalho, uso real da APU (pulsos+triângulo; ruído/DMC/sweep nunca),
  estrutura do HUD e do logo, guardas da NMI. Isso vira dado do elevador
  e das políticas de apresentação, não remendo.
- **GUI Qt, CLI e suíte de testes:** a interface continua; a suíte ganha
  os testes diferenciais como camada principal.
- **O que morre:** a tradução instrução a instrução como caminho
  principal e o runtime genérico que interpreta registradores da PPU/APU
  em tempo de execução. O interpretador 6502 medido na seção 2 fica, no
  máximo, como rede de segurança para salto indireto não resolvido —
  sabendo que ele custa 105 ciclos T por instrução.

## 7. Plano em etapas, com critério de medição

Cada etapa só avança com o número dela na mesa. Sem promessa de port
completo antes da etapa 4.

| Etapa | Entrega | Critério |
|---|---|---|
| 1. Oráculo NES mínimo | CPU+PPU+APU+mapper 0 executando o Antarctic no PC, validado contra referência externa e ROMs de teste | RAM/efeitos por quadro batendo com a referência nos trechos reproduzidos |
| 2. IR + elevador | Elevação do jogo inteiro (mapper 0) para IR semântica, guiada por traces; relatório de cobertura e de saltos não resolvidos | % de código alcançado elevado; todo efeito classificado ou declarado desconhecido |
| 3. Máquina GBC + rebaixador | Catálogo de capacidades com custo; rebaixamento com alocação de registradores e shims gerados; runtime mínimo | Custo estimado por quadro dentro do orçamento, ou declaração exata de onde estoura |
| 4. Diferencial de ponta a ponta | Oráculo × IR × PyBoy, quadro a quadro, entradas reproduzidas (título, partida, game over) | Divergência zero de RAM/efeitos/OAM nos quadros exercitados; cobertura declarada |
| 5. Apresentação | Políticas de geometria/HUD/sprites decididas na máquina do GBC, com custo medido | Capturas comparadas com o NES; decisão registrada, não remendo |
| 6. Desempenho | Otimização semântica guiada pelo orçamento (fusão, HDMA, pré-cômputo) | Quadros de lógica/s medidos no PyBoy; meta declarada antes, número depois |
| 7. Generalização | Outros mappers e jogos, um de cada vez, pelo mesmo pipeline | Mesmo critério diferencial por jogo; sem "suporte total" genérico |

## 8. Riscos honestos

- **Descoberta continua indecidível no geral.** Traces + análise estática
  cobrem o que o jogo executa nos trechos reproduzidos; código escondido
  (fases não alcançadas, saltos indiretos raros) pode aparecer depois. A
  rede de segurança existe, mas é lenta (seção 2) — por isso cobertura é
  número declarado, não detalhe.
- **Geometria não tem solução mágica.** 256×240 em 160×144 sempre perde
  ou aperta alguma coisa. A arquitetura nova não elimina a perda; ela a
  transforma em política explícita, escolhida com custo e captura
  comparada — em vez de corte lateral descoberto pelo Gabriel.
- **Sprites: 64 contra 40.** Cenas cheias exigem política de corte por
  prioridade; a IR torna isso visível, não gratuito.
- **Temporização fina** (sprite 0, splits no meio do quadro, IRQ de
  mapper) é o ponto onde "efeito com janela de tempo" pode não bastar e
  exigir modelagem por scanline. O Antarctic é benigno; jogos com MMC3
  não serão.
- **Velocidade nativa ainda é o gargalo final.** A tradução atual faz
  ~33–36 quadros/s; a elevação abre otimizações que o opcode a opcode
  não permitia, mas ninguém mediu ainda o teto do código rebaixado da
  IR. A etapa 6 existe para medir antes de prometer 60.
- **Esforço.** Isto é um compilador com oráculo, não um ajuste. O
  protótipo da NMI prova o mecanismo num recorte; escalar para o jogo
  inteiro e depois para outros jogos é trabalho de muitas rodadas, com
  o combinado de sempre: Gabriel só recebe versão quando estiver
  concluída e funcional, com os limites declarados.

## 9. Conclusão

A ideia de Gabriel está certa na direção e a medição confirma o desenho
dele: a máquina semântica **não** cabe dentro do GBC (15,5% da CPU do
NES, só o núcleo do interpretador; faltam 6,4×), e **cabe** como sistema
único no PC — máquina do NES produzindo significado, máquina do GBC
materializando com custo conhecido, IR explícita no meio, verificação
diferencial entre elas e ROM nativa no fim. O protótipo sobre a NMI real
do Antarctic Adventure (85 instruções → 39 nós de IR → SM83, 2.570
casos diferenciais sem divergência) prova o mecanismo no recorte. O que
falta é escala e medição por etapa — não outra ideia.
