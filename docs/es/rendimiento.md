# Rendimiento y presupuesto de ciclos

## El presupuesto

- NES (NTSC): 1.789.773 Hz, 29.780,67 ciclos por cuadro a 60,0988
  cuadros/s.
- GBC en velocidad doble: 8.388.608 ciclos T/s, es decir ~139.600
  ciclos T por cuadro del NES.
- Razón: **~4,69 ciclos T del GBC por ciclo del NES**. Con
  instrucción 6502 media de 3,5 ciclos, el tiempo real integral
  pide **~16,4 ciclos T por instrucción 6502** — incluyendo PPU,
  APU y presentación en ese presupuesto.

## La medición que descartó emulador dentro del GBC

Prototipo mínimo de intérprete 6502 en SM83 con la mejor chance
honesta (estado residente en registros, PC mapeado en el SP,
despacho por tabla inline, flags perezosas, memoria mapeada
directo, 45 opcodes con flags correctas), medido en PyBoy en modo
CGB con velocidad doble verificada:

| Bucle 6502 | Instrucciones/s | Ciclos T/instrucción |
|---|---:|---:|
| Representativo (mezcla calibrada por el juego) | 79.492 | 105,5 |
| Apretado INX/BNE | 77.723 | 107,9 |

El tiempo real pide ~511 mil instrucciones/s. El intérprete entrega
el **15,5% de la CPU del NES, solo el núcleo** — sin
PPU/APU/mapper/interrupciones. Faltan **6,4×**; solo el despacho
(60 T) ya revienta el presupuesto de 16,4 T. Ninguna
micro-optimización cierra eso. Conclusión: la máquina semántica vive
en la PC y el GBC recibe código nativo, como Gabriel definió. El
intérprete sobrevive como máximo como red de seguridad rara para
salto indirecto no resuelto.

## Método de medición (carga fija)

Los números de cuadros/s solo son comparables con el mismo método:
PyBoy en modo CGB, contador de cuadros de lógica del runtime;
**partida = tiempo para ejecutar 600 cuadros de lógica desde el
Start**; título en ventana después de estabilizar. Ventanas de
escena y fase del Start cambian el número — cuando un informe
declara otro método, dice cuál. La estimación del modelo de costo de
la máquina GBC no es medición: apunta dónde optimizar, quien promete
es el emulador y el hardware.

## Evolución medida (partida, carga fija)

| Versión | Partida | Observación |
|---|---:|---|
| 0.5.3 (opcode a opcode) | ~22/s | título ~62/s |
| 0.5.5 (opcode a opcode) | 32,3/s | gráficos+sonido+rendimiento integrados |
| Etapa 3 (IR reducida) | 44,9/s | +39% en la misma carga |
| Etapa 4 (costo guiado) | 47,5/s | ventana incremental, fila de NMI |
| Etapa 5 integrada | 48,4/s | tick de audio en la tasa de la pantalla cuesta trabajo |
| Etapa 6 (video/hardware) | **49,4/s** | título ~56/s; variante D 49,4/s; método histórico |
| Etapa 7 (rendimiento) | **45,94/s** | método reconstruido; etapa 6 en el mismo método: 44,74/s; título 59,73/s |
| Etapa 8 (mappers) | **45,94/s** | mismo método, idéntico a la etapa 7 (780 cuadros GBC, misma distribución); sintética CNROM ~58,2/s cambiando CHR cada 32 cuadros |
| Etapa 9 (perfiles/idiomas) | **45,94/s** | ROM byte-idéntica a la etapa 8 |
| Etapa 10 (perfección) | **48,62/s** | 737 cuadros GBC, distribución {0: 157, 1: 569, 2: 3, 3: 7, 4: 1}, 21,3% repetidas; fusión de bucles en bloque + caché de grupo de la franja |
| Etapa 11 (perfección) | **61,05/s** | 587 cuadros GBC, distribución {0: 27, 1: 522, 2: 36, 3: 1, 4: 1}, 4,6% repetidas; sprite 0 por equivalencia, fusiones multi-bloque, OAM exacto, franja diferida bajo backlog; fase sostenida 130.204 T/cuadro |
| Etapa 12 (legibilidad) | **60,84/s** | 589 cuadros GBC; reflujo de HUD/logo sin aplastar |
| Etapa 13 (colores) | **60,95/s** | 588 cuadros GBC; paleta viva-lcd, énfasis/gris del $2001 |
| Etapa 14 (currículo de la red) | **60,95/s** | ROM byte-idéntica a la etapa 13 |
| Etapa 15 (color/mapa, estado actual) | **60,43/s** | 593 cuadros GBC; atributo del cambio de escena corregido, mapa centrado, paleta refinada (ΔE 9,94→8,69); soak de 36.000 cuadros sin congelar |

Meta: 60,1/s — cerrada en esta carga en la etapa 11 (61,05/s, 4,6%
de pantallas repetidas, contra 21,3% en la etapa 10 y 27,8% en la
etapa 7).
cuadro anterior en el método reconstruido (217/780 cuadros GBC sin
avance de lógica), lo que se siente como fluidez irregular. El
número histórico de la etapa 6 (49,4/s) y el de la etapa 7
(45,94/s) usan métodos/alineaciones diferentes; por el mismo método
reconstruido, la etapa 6 mide 44,74/s. El pacing de paso fijo (1
NMI/VBlank) fue probado y **rechazado por medición**: no mejoró la
distribución y derribó el título. Una ventana larga (3.600 cuadros)
corre más lenta que la carga de 600 — declarado en los informes, no
escondido.

## Dónde va el tiempo

En la etapa 7, el simulador interno midió trabajo medio de 130.337
T/cuadro, debajo del presupuesto de 139.600 T, pero tiempo
transcurrido de 183.556 T/cuadro: espera de 53.218 T/cuadro en fases
baratas y saturación de la fila de NMI en las caras. Son 319/600
intervalos por encima del período GBC de 140.448 T, exceso de
31.484.868 T contra holgura de 5.620.256 T; peores intervalos de
3.710.124 T y 2.128.212 T en transiciones de escena con upload de
VRAM. El cuello de botella es la distribución, no el promedio:
60,1/s exige trabajo dentro del presupuesto en prácticamente todo
cuadro, sin stalls de transición. Fusiones de latch/bucle de copia
y asignación entre bloques siguen sin prueba cerrada suficiente para
entrar. Espaciar la preparación de la presentación de forma agresiva
fue medido, empeoró la carga larga y fue revertido: en este
proyecto, optimización sin medición no entra.
