# Som: conversão APU → canais do GBC

Conversão canal a canal, com o que o jogo realmente usa medido no
oráculo — não presumido. No Antarctic Adventure: pulso 1, pulso 2 e
triângulo; ruído e DMC nunca, sweep nunca habilitado. Ruído está
implementado de forma genérica mesmo assim.

## Mapa de canais

| NES (APU) | GBC | Conversão |
|---|---|---|
| Pulso 1 | CH1 | duty direto, volume constante e envelope decay (`$F0\|pace`), frequência exata `2048 − round(1,171742·(t+1))` |
| Pulso 2 | CH2 | idem |
| Triângulo | CH3 (wave) | onda triangular quantizada na wave RAM, NR32=100%, linear counter → NR31 |
| Ruído | CH4 | tabela NR43 a partir do período do NES |
| DMC | — | não implementado (declarado) |

Detalhes que já foram defeito: o shim antigo silenciava a música da
partida (envelope mal convertido); pausa/`$4015` tem gate-off
imediato; escrita no timer-lo atualiza o pitch **sem retrigger**
(glissandos); master volume ligado uma vez no boot. Validação por
captura de áudio no PyBoy com FFT contra as notas esperadas
(ex.: 523→524 Hz, triângulo 164→164 Hz), decay e rests conferidos.
A música da partida saiu de 0,02% de amostras não-zero (praticamente
muda) para tocando de verdade.

Aproximações declaradas: envelope/length são aproximações de duração
(~75–94% da do NES), sem sweep, sem DMC, triângulo sem o length
counter do `$400B`.

## O relógio do som: tick desacoplado

O driver de som do jogo avança um tick por NMI, ou seja, por quadro
de lógica. Com a lógica a ~45–49/s contra 60,1/s do NES, cada nota
durava 26–33% a mais: andamento medido a ~79% do original e música
dessincronizada da ação — o sintoma que Gabriel relatou no hardware.

A máquina semântica resolveu classificando o driver na IR: tick com
chamador único dentro do NMI, comando atômico entre fronteiras,
rascunho exclusivo, um único leitor externo do estado. Com a prova
fechada (a detecção só liga se cada condição se verificar na IR;
senão o tick segue por quadro de lógica como no original):

- O VBlank do GBC enfileira ticks na **taxa fixa da tela** (teto 3,
  só quando o original tickaria).
- A fronteira de cabeça de laço entrega o tick fora do fluxo da
  lógica — nunca no meio de opcode/shim/comando, com guarda de
  reentrância e estado residente salvo. Chamar o tick direto da IRQ
  foi refutado: rasgaria código rebaixado e instalação de comando.
- A chamada original é suprimida; o leitor externo vira
  ler-e-limpar um latch, para a lógica mais lenta não perder valor.

Medido: efeito de 13 ticks no oráculo durava 24–28 quadros GBC
(etapa 4) e dura 12–13 (etapa 5) — **~99% do andamento original**,
confirmado no hardware pelo loop de 25,7 s igual ao do emulador no
vídeo de Gabriel. Custo declarado: a fila de ticks satura no teto
sob carga e o tick na taxa da tela custa trabalho por quadro (ver
[`desempenho.md`](desempenho.md)). Música de 3 canais e pausa não
foram exercitadas pelo roteiro de medição; ficam declaradas, não
presumidas.
