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
| Etapa 6 (vídeo/hardware) | **49,4/s** | título ~56/s; variante D 49,4/s; método histórico |
| Etapa 7 (desempenho) | **45,94/s** | método reconstruído; etapa 6 no mesmo método: 44,74/s; título 59,73/s |
| Etapa 8 (mappers) | **45,94/s** | mesmo método, idêntico à etapa 7 (780 quadros GBC, mesma distribuição); sintética CNROM ~58,2/s trocando CHR a cada 32 quadros |
| Etapa 9 (perfis/idiomas) | **45,94/s** | ROM byte-idêntica à etapa 8 |
| Etapa 10 (perfeição) | **48,62/s** | 737 quadros GBC, distribuição {0: 157, 1: 569, 2: 3, 3: 7, 4: 1}, 21,3% repetidas; fusão de laços em bloco + cache de grupo da faixa |
| Etapa 11 (perfeição) | **61,05/s** | 587 quadros GBC, distribuição {0: 27, 1: 522, 2: 36, 3: 1, 4: 1}, 4,6% repetidas; sprite 0 por equivalência, fusões multi-bloco, OAM exato, faixa adiada sob backlog; fase sustentada 130.204 T/quadro |
| Etapa 12 (legibilidade) | **60,84/s** | 589 quadros GBC; refluxo de HUD/logo sem esmagar |
| Etapa 13 (cores) | **60,95/s** | 588 quadros GBC; paleta viva-lcd, ênfase/cinza do $2001 |
| Etapa 14 (currículo da rede) | **60,95/s** | ROM byte-idêntica à etapa 13 |
| Etapa 15 (cor/mapa, estado atual) | **60,43/s** | 593 quadros GBC; atributo da troca de cena corrigido, mapa centrado, paleta refinada (ΔE 9,94→8,69); soak 36.000 quadros sem congelar |

Meta: 60,1/s — fechada nesta carga na etapa 11 (61,05/s, 4,6% de
telas repetidas, contra 21,3% na etapa 10 e 27,8% na etapa 7) e
mantida na etapa 15 (60,43/s, estado atual). O número histórico da etapa 6
(49,4/s) e o da etapa 7 (45,94/s) usam métodos/alinhamentos
diferentes; pelo mesmo método reconstruído, a etapa 6 mede 44,74/s. Pacing de passo fixo (1 NMI/VBlank)
foi testado e **rejeitado por medição**: não melhorou a distribuição
e derrubou o título. Janela longa (3.600 quadros) roda mais lenta
que a carga de 600 — declarado nos relatórios, não escondido.

## Onde o tempo vai

Na etapa 7, o simulador interno mediu trabalho médio de 130.337
T/quadro, abaixo do orçamento de 139.600 T, mas tempo decorrido de
183.556 T/quadro: espera de 53.218 T/quadro em fases baratas e
saturação da fila de NMI nas caras. São 319/600 intervalos acima do
período GBC de 140.448 T, excesso de 31.484.868 T contra folga de
5.620.256 T; piores intervalos de 3.710.124 T e 2.128.212 T em
transições de cena com upload de VRAM. O gargalo é a distribuição,
não a média: 60,1/s exige trabalho dentro do orçamento em
praticamente todo quadro, sem stalls de transição. Fusões de
latch/laço de cópia e alocação entre blocos seguem sem prova fechada
suficiente para entrar. Espaçar o preparo da apresentação de forma
agressiva foi medido, piorou a carga longa e foi revertido: neste
projeto, otimização sem medição não entra.
