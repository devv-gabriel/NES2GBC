# Sonido: conversión APU → canales del GBC

Conversión canal a canal, con lo que el juego realmente usa medido
en el oráculo — no presumido. En el Antarctic Adventure: pulso 1,
pulso 2 y triángulo; ruido y DMC nunca, sweep nunca habilitado. El
ruido está implementado de forma genérica de todos modos.

## Mapa de canales

| NES (APU) | GBC | Conversión |
|---|---|---|
| Pulso 1 | CH1 | duty directo, volumen constante y envelope decay (`$F0\|pace`), frecuencia exacta `2048 − round(1,171742·(t+1))` |
| Pulso 2 | CH2 | ídem |
| Triángulo | CH3 (wave) | onda triangular cuantizada en la wave RAM, NR32=100%, linear counter → NR31 |
| Ruido | CH4 | tabla NR43 desde el período del NES |
| DMC | — | no implementado (declarado) |

Detalles que ya fueron defecto: el shim antiguo silenciaba la música
de la partida (envelope mal convertido); pausa/`$4015` tiene
gate-off inmediato; escritura en el timer-lo actualiza el pitch
**sin retrigger** (glissandos); master volume encendido una vez en
el arranque. Validación por captura de audio en PyBoy con FFT
contra las notas esperadas (ej.: 523→524 Hz, triángulo 164→164 Hz),
decay y rests revisados. La música de la partida salió de 0,02% de
muestras no-cero (prácticamente muda) a sonando de verdad.

Aproximaciones declaradas: envelope/length son aproximaciones de
duración (~75–94% de la del NES), sin sweep, sin DMC, triángulo sin
el length counter del `$400B`.

## El reloj del sonido: tick desacoplado

El driver de sonido del juego avanza un tick por NMI, es decir, por
cuadro de lógica. Con la lógica a ~45–49/s contra los 60,1/s del
NES, cada nota duraba 26–33% más: andamento medido a ~79% del
original y música desincronizada de la acción — el síntoma que
Gabriel relató en hardware.

La máquina semántica lo resolvió clasificando el driver en la IR:
tick con llamador único dentro del NMI, comando atómico entre
fronteras, borrador exclusivo, un único lector externo del estado.
Con la prueba cerrada (la detección solo se enciende si cada
condición se verifica en la IR; si no, el tick sigue por cuadro de
lógica como en el original):

- El VBlank del GBC encola ticks en la **tasa fija de la pantalla**
  (techo 3, solo cuando el original tickaría).
- La frontera de cabeza de bucle entrega el tick fuera del flujo de
  la lógica — nunca en medio de opcode/shim/comando, con guarda de
  reentrada y estado residente guardado. Llamar el tick directo
  desde la IRQ fue refutado: rasgaría código reducido e instalación
  de comando.
- La llamada original se suprime; el lector externo se vuelve
  leer-y-limpiar un latch, para que la lógica más lenta no pierda
  valor.

Medido: efecto de 13 ticks en el oráculo duraba 24–28 cuadros GBC
(etapa 4) y dura 12–13 (etapa 5) — **~99% del andamento original**,
confirmado en hardware por el bucle de 25,7 s igual al del emulador
en el video de Gabriel. Costo declarado: la fila de ticks satura en
el techo bajo carga y el tick en la tasa de la pantalla cuesta
trabajo por cuadro (ver [`rendimiento.md`](rendimiento.md)). Música
de 3 canales y pausa no fueron ejercitadas por el guion de
medición; quedan declaradas, no presumidas.
