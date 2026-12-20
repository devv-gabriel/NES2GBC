# Máquina semântica — etapa 5 (tick de áudio, barra do mapa, fila)

Continuação da etapa 4. Três itens, só com prova medida; relatório
completo com números em `relatorio-etapa-5.md` dos entregáveis da
etapa. **Não é 100% nem 60/s.**

## 1. Tick de áudio desacoplado da lógica

O driver de som do Antarctic Adventure foi classificado na IR e no
oráculo: tick em $FB5C com um único chamador (JSR $F320 dentro do
NMI, 1 tick por NMI), comando em $FA9F atômico entre fronteiras
(sem cabeça de laço interna), rascunho $F0–$F7 exclusivo e um único
leitor externo do estado do driver ($E233 lê o contador do
triângulo $32). A detecção (`detectar_audio_desacoplado` no
rebaixador) só liga se cada condição se verificar na IR; senão o
tick segue por quadro de lógica como no original.

Com a prova fechada: o VBlank do GBC enfileira ticks na taxa fixa
da tela (teto 3, só quando o original tickaria) e a fronteira de
cabeça de laço entrega o tick fora do fluxo da lógica — fronteira
de instrução válida, nunca no meio de opcode/shim/comando, com
guarda de reentrância e estado residente salvo. A chamada original
é suprimida, o RTS final do tick volta pela rotina de restauração
e o leitor $E233 vira ler-e-limpar um latch de "contador chegou a
1", para a lógica amostrando mais devagar não perder o valor.
Chamar o tick direto da IRQ, no meio do código rebaixado, foi
refutado: rasgaria opcode, `aplicar_apu` e instalação de comando.

Medido no PyBoy CGB: o efeito id $02, que no oráculo dura 13 ticks,
durava 24–28 quadros GBC na etapa 4 e dura 12–13 na etapa 5. A
música de 3 canais e a pausa não foram exercitadas pelo roteiro;
ficam declaradas, não presumidas.

## 2. Barra preta do mapa ANTARCTICA

Causa medida com hooks: a 2ª escrita em $2006 do endereçamento de
VRAM da atualização da rota (máscara $06, BG desligado) era aplicada
na hora como split de rolagem (SCY 0→146 em LY=28), e as linhas
seguintes liam as linhas vazias do mapa da janela. Correção em
`aplicar_rolagem_imediata`: com BG desligado, $2006 é
endereçamento, não split; e SCY limitado à folga da janela (0–8)
em qualquer cena. SCX continua livre sem faixa (split horizontal
legítimo, coberto por teste). Contagem de quadros com barra no
mapa: 48/207 → 3/183 (transições), pelo critério declarado no
relatório.

## 3. Desempenho

Teto da fila de NMI 8→32 (menos quadros de lógica descartados nos
picos; entrega continua um por vez na fronteira) e fronteira de
cabeça de laço com um byte HRAM só para NMI+tick (mesmo custo da
etapa 4 quando nada pende). Método oficial: título 57,14→55,15/s,
partida 47,53→50,26/s — mas o número oficial depende da fase em
que o Start cai; pelo método alinhado, 45,08→45,25/s em 600
quadros e 35,95→34,05/s na janela longa de 3.600, com distribuição
de lógica por VBlank mais em rajada. O custo do tick na taxa da
tela é real e está declarado; a cura continua sendo trabalho por
quadro abaixo do orçamento.
