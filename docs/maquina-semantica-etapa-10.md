# Etapa 10 — rodada de perfeição do Antarctic Adventure

Rodada pedida por Gabriel em 20/12/2026: pelo menos esta ROM
funcionando, escrevendo, corrigindo e testando até fechar os
critérios mensuráveis ou provar com números onde está o teto. Ele
relatou no teste dele quatro sintomas — problemas gráficos, som
lento e falhado, lentidão geral e demora nas respostas dos
controles — e que a qualidade tinha regredido. Este relatório
responde sintoma a sintoma, com medição, e declara o que não
fechou. **Não é 60,1/s nem 100%** até os números abaixo dizerem
isso; hardware real continua sendo a prova que só Gabriel pode dar
no CGB-001 dele.

## Investigação de regressão (etapas 5, 6, 8 e 9)

Mesmo harness PyBoy CGB, alinhamento por contador de lógica
(`0xC81A/0xC81B`, presente nas quatro ROMs), mesmo roteiro
(título 360 de lógica, Start 10, partida 600):

| Etapa | Título estável | Partida (600 lógica) | Repetidas | Áudio RMS | Maior silêncio |
|---|---:|---:|---:|---:|---:|
| 5 (filmada no hardware) | 60,23/s | 786 quadros GBC = 45,59/s | 28,0% | −24,52 dBFS | 3.195 ms |
| 6 (HUD/título) | 59,73/s | 801 = 44,74/s | 30,5% | −24,54 dBFS | 3.086 ms |
| 8 (mappers) | 59,73/s | 780 = 45,94/s | 27,8% | −24,51 dBFS | 3.041 ms |
| 9 (perfis/idiomas) | 59,73/s | 780 = 45,94/s | 27,8% | −24,51 dBFS | 3.041 ms |

Etapas 8 e 9 são byte-idênticas (SHA-256 `04dd29db…`): entre elas
não há regressão possível de ROM. Nas capturas lado a lado
(título/menu/mapa/partida), a etapa 6 corrigiu o título cortado e
as cores/barras do mapa da etapa 5; etapas 6, 8 e 9 são visualmente
iguais no emulador, com HUD presente e marcando. Ou seja: **no
emulador não há regressão gráfica nem de fluidez da etapa 5 para a
9** — a fluidez até melhorou (45,59 → 45,94/s) e o áudio é o mesmo.

O que o emulador não mostra, e o teste de Gabriel mostrou, é a fase
cara sustentada da partida: no diagnóstico por quadro de lógica
(simulador interno, mesma carga de 600), os quadros 460–600 custam
em média ~295 mil T de trabalho — 2,1× o orçamento de 139.600 T —
rodando a ~28 quadros de lógica/s nessa fase, com transições de
cena de até 3,71 milhões de T (upload de VRAM byte a byte). É essa
fase que produz os quatro sintomas juntos: lentidão geral, tela
repetida (gráfico "quebrado"), fila de ticks de áudio saturando no
teto de 3 (som falhado/lento) e entrada esperando o backlog da
fila de NMI (controle demorado). A correção da etapa 10 ataca o
trabalho dessa fase, não a média.

## Equivalências nativas novas (fusão de padrões provada)

O rebaixador reconhece agora laços inteiros da IR e os emite como
rotina em bloco no runtime, com o mesmo efeito observável (registradores,
flags, memória, endereço de VRAM) e sem entrada externa no meio do
laço (alvo estático interno recusa a fusão):

- **Preencher VRAM** (`STA $2007; DEY/DEX/DEC zp; BNE`): bloco com
  sombra de nametable, marcação grosseira de sujo e avanço do
  endereço; fora de nametable ou com incremento de 32, volta ao
  caminho byte a byte.
- **Copiar RAM→VRAM** (`LDA $base,Y; STA $2007; INY; DEX; BNE`).
- **Copiar RAM→RAM** (`LDA $fonte,Y; STA $destino,Y; INY; DEC zp;
  BNE`), respeitando o espelho de 2 KiB no cruzamento.
- **Preencher indireto** (`STA ($zp),Y; INY; CPY #limite; BNE`);
  fora da RAM, byte a byte pelo `escrever_memoria`.

No Antarctic a porta de prova aprova 7 blocos fundidos
(`$C044`, `$E4E9`, `$F836`, `$C122`, `$C085`, `$E5D7`, `$E581`).
Dois defeitos da própria fusão foram achados e corrigidos por
medição durante a rodada: o pedaço de 256 bytes com restante menor
que 256 copiava além do pedido, e a cópia sobrescrevia o registrador
E, onde mora o P residente do 6502.

## Faixa HUD: cache de grupo

A faixa comprimida redesenhava os 4 grupos de uma linha suja mesmo
quando só um dígito mudava. Agora cada grupo (7 tiles de origem +
padrão CHR) tem assinatura em cache; grupo igual não redesenha, só
avança o destino. Medido no simulador, mesma carga: trabalho médio
130.336 → 124.866 T/quadro e partida 45,70 → 47,08/s só com o cache
de grupo, antes das fusões de lote.

## Rede neural local

Crate novo `rede_neural` (Rust puro, zero dependência externa): MLP
10→24→12→1 com backprop e Adam escritos do zero, semente fixa,
determinístico bit a bit. Ela classifica blocos da IR e ordena
tentativas de equivalência; a **porta de prova** é um tipo: a rede
só produz `Proposta`, e só o verificador determinístico constrói
`PropostaAprovada` — sem passar pela prova, nada entra na ROM.
Benchmark sintético com ganho não-linear conhecido: top-20 captura
92,5% do ganho do oráculo contra 72,0% da heurística custo×frequência.

Na conversão real do Antarctic, com `desempenho.rede_neural = sim`:
1.401 candidatos, treino em ~231 ms, porta aprovou os 7 blocos
fundidos e rejeitou 1.394; **a ROM saiu byte-idêntica** à gerada sem
rede. Ganho medido na conversão: zero (custo de +231 ms). Por isso
a chave nasce `nao` no perfil e fica desligada por padrão — a rede
existe, é provada no benchmark, e não finge ganho onde não há.

## Latência de controle (etapa 9, antes)

Execuções gêmeas determinísticas no PyBoy, direção apertada só numa:
a entrada aparece na RAM do jogo (`0xC815`) em 1–3 quadros GBC
(17–50 ms), a tela diverge em 3–10 quadros (50–167 ms) e o centroide
do pinguim se move em 15–18 quadros (251–301 ms, inclui a inércia do
jogo). O atraso de tela é o backlog: com a lógica atrasada na fase
cara, a apresentação espera a fila de NMI drenar. Reduzir o trabalho
da fase cara é a correção; o número depois está na validação da ROM
da etapa 10 no relatório de entrega.

## Resultado medido (PyBoy CGB, método reconstruído)

| Medição | Etapa 9 | Etapa 10 |
|---|---:|---:|
| Título total (boot→360 lógica) | 459 quadros GBC | **440** |
| Título estável (120→360) | 59,73/s | 59,73/s |
| Partida (600 lógica) | 780 quadros GBC = 45,94/s | **737 = 48,62/s** |
| Distribuição partida | {0: 217, 1: 541, 2: 12, 3: 5, 4: 5} | {0: 157, 1: 569, 2: 3, 3: 7, 4: 1} |
| Telas repetidas | 27,8% | **21,3%** |
| Áudio RMS / pico | −24,51 / −9,08 dBFS | −24,36 / −9,28 dBFS |
| Maior silêncio contínuo | 3.041 ms | 2.752 ms |
| Intervalo mediano entre ataques (últimos 5 s) | 270 ms | 270 ms |
| Latência RAM / tela / pinguim (mediana, 9 fases) | 2 / 5 / 15 quadros GBC | 2 / 7 / **13** quadros GBC |

Sintoma a sintoma:

1. **Gráfico** — capturas de título/menu/mapa/partida iguais às da
   etapa 8/9 no emulador (Konami inteiro, menu legível, mapa sem
   barra, HUD presente marcando); telas repetidas caíram de 27,8%
   para 21,3%. O logo "Antarctic Adventure" continua comprimido e
   sobreposto — perda declarada da faixa, não regressão nova.
2. **Som lento/falhado** — andamento mantido (ataques a cada 270 ms
   no trecho de jogo, igual à etapa 9), maior silêncio menor
   (3.041 → 2.752 ms). Teto de ticks 6 e 16 foi medido e piorou a
   partida (744 quadros GBC) sem mudar os ataques: fica 3.
3. **Lentidão** — 45,94 → 48,62/s na partida e título total
   459 → 440 quadros GBC. **Não fechou 60,1/s.**
4. **Controle demorado** — entrada na RAM em 1–2 quadros GBC
   (mediana 2, igual), pinguim respondendo em mediana de 13
   quadros contra 15; a divergência de tela variou 3–9 (mediana 7
   contra 5, fases diferentes do backlog). O atraso restante é o
   backlog da fila de NMI na fase cara.

Limiar do lote medido: bloco só para upload de 64+ bytes (32, 48,
96 e 128 medidos piores: 770, 745, 741 e 746 quadros GBC na
partida). Upload pequeno fica byte a byte com a lista incremental
de sujos, porque as marcas grossas do bloco forçariam recopiar
janela e faixa inteiras. Cálculo inline do atributo de sprite foi
testado e revertido por medição (737 → 746).

Soak de 36.000 quadros GBC sem entrada: a lógica avançou 14.031
quadros e parou em 14.401 sem recuperar com Start — o mesmo
comportamento da etapa 9 (parou em 19.960, tela vermelha), em fase
diferente pela velocidade maior. Declarado, não escondido: partida
sem entrada não é prova de congelamento nem de saúde; o roteiro de
reteste no hardware pede partida jogada.

## O teto, com número

Trabalho médio medido no simulador: 117.793 T/quadro de lógica,
abaixo do orçamento de 139.600 T; espera média de 56.390 T/quadro
nas fases baratas. O que falta para 60,1/s não é média, é
distribuição: a fase cara sustentada e as transições ainda estouram
o período, a fila de NMI satura (pendente 31–32 em 248 das 744
amostras de VBlank) e o catch-up não repõe o tempo perdido porque a
tela do GBC anda a 59,73 Hz e a amostragem do joypad prende a
lógica ao presente. Próximo ataque concreto: marcas finas no lote
(só tiles que mudaram, sem recopiar janela/faixa), apresentação
incremental de OAM e alocação entre blocos no caminho quente do
jogo — cada um com a mesma régua: medir, e só fica se ganhar.
