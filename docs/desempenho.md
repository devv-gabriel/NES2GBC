# Desempenho e orçamento de ciclos

## O orçamento

- NES (NTSC): 1.789.773 Hz, 29.780,67 ciclos por quadro a
  60,0988 quadros/s.
- GBC em velocidade dupla: 8.388.608 ciclos T/s, ou seja ~139.600
  ciclos T por quadro do NES.
- Razão: **~4,69 ciclos T do GBC por ciclo do NES**. Com instrução
  6502 média de 3,5 ciclos, tempo real integral pede **~16,4 ciclos
  T por instrução 6502** — incluindo PPU, APU e apresentação nesse
  orçamento.

## A medição que descartou emulador dentro do GBC

Protótipo mínimo de interpretador 6502 em SM83 com a melhor chance
honesta (estado residente em registradores, PC mapeado no SP,
despacho por tabela inline, flags preguiçosas, memória mapeada
direto, 45 opcodes com flags corretas), medido no PyBoy em modo CGB
com velocidade dupla verificada:

| Laço 6502 | Instruções/s | Ciclos T/instrução |
|---|---:|---:|
| Representativo (mistura calibrada pelo jogo) | 79.492 | 105,5 |
| Apertado INX/BNE | 77.723 | 107,9 |

Tempo real pede ~511 mil instruções/s. O interpretador entrega
**15,5% da CPU do NES, só o núcleo** — sem PPU/APU/mapper/
interrupções. Faltam **6,4×**; só o despacho (60 T) já estoura o
orçamento de 16,4 T. Nenhuma micro-otimização fecha isso. Conclusão:
a máquina semântica vive no PC e o GBC recebe código nativo, como
Gabriel definiu. O interpretador sobrevive no máximo como rede de
segurança rara para salto indireto não resolvido.

## Método de medição (carga fixa)

Números de quadros/s só são comparáveis com o mesmo método:
PyBoy em modo CGB, contador de quadros de lógica do runtime;
**partida = tempo para executar 600 quadros de lógica desde o
Start**; título em janela após estabilizar. Janelas de cena e fase
do Start mudam o número — quando um relatório declara outro método,
ele diz qual. Estimativa do modelo de custo da máquina GBC não é
medição: ela mira onde otimizar, quem promete é o emulador e o
hardware.

## Evolução medida (partida, carga fixa)

| Versão | Partida | Observação |
|---|---:|---|
| 0.5.3 (opcode a opcode) | ~22/s | título ~62/s |
| 0.5.5 (opcode a opcode) | 32,3/s | gráficos+som+desempenho integrados |
| Etapa 3 (IR rebaixada) | 44,9/s | +39% na mesma carga |
| Etapa 4 (custo guiado) | 47,5/s | janela incremental, fila de NMI |
| Etapa 5 integrada | 48,4/s | tick de áudio na taxa da tela custa trabalho |
| Etapa 6 (vídeo/hardware) | **49,4/s** | título ~56/s; variante D 49,4/s |

Meta: 60,1/s. Hoje ~27% das telas repetem o quadro anterior
(distribuição de lógica por VBlank medida: padrão 0/1/2), o que se
sente como fluidez irregular. Pacing de passo fixo (1 NMI/VBlank)
foi testado e **rejeitado por medição**: não melhorou a distribuição
e derrubou o título. Janela longa (3.600 quadros) roda mais lenta
que a carga de 600 — declarado nos relatórios, não escondido.

## Onde o tempo vai

Custo estimado recalibrado (etapa 4): código ~110 mil T +
apresentação ~28 mil T por quadro de lógica, contra orçamento de
139,6 mil T de trabalho — mas o tempo decorrido medido é maior, e a
diferença é espera/pacing. A cura continua sendo trabalho por quadro
abaixo do orçamento com folga, via otimizações semânticas com prova
(fusões de latch/laço de cópia e alocação entre blocos seguem
propostas sem prova fechada). Espaçar o preparo da apresentação de
forma agressiva foi medido, piorou a carga longa e foi revertido:
neste projeto, otimização sem medição não entra.
