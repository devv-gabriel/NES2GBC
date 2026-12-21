# Presentación gráfica

El problema geométrico es insoluble sin pérdida: el NES dibuja
256×240, el GBC muestra 160×144. Cortar, comprimir franja, mover el
HUD a la capa Window y seguir al personaje con cámara son ports
diferentes, con pérdidas diferentes. Este documento declara qué
política está en uso, qué pierde y qué es defecto corregible — las
dos cosas nunca se mezclan.

## Conversión de formato (no de bytes)

- CHR planar del NES → tiles intercalados del GBC, dos pattern
  tables en los bancos de VRAM; escritura en CHR RAM soportada.
- Atributos gruesos del NES (rejilla 32×32 px) expandidos a atributo
  por tile del GBC.
- Paletas NES → RGB555, con orden de bytes revisado en cuadro
  renderizado (canal cambiado pasa en prueba unitaria y solo aparece
  en el ojo: ya sucedió, logo azul saliendo rojo en la 0.5.0).
- OAM convertida con selección: 64 sprites del NES → 40 del GBC, 10
  por línea; sprites enteramente bajo la franja del HUD se descartan
  en la selección, liberando lugares. En el juego de referencia el
  oráculo cuenta 43 visibles en la escena y máximo de 8–9 por línea
  — el límite por línea no es el cuello de botella, el total sí.
- El truco de sprite 0 + reset de scroll (HUD fijo del NES) se
  vuelve estructura del destino: franja en la capa Window, sin
  depender de temporización de sprite.

## Política actual

- **Escena principal**: ventana visible recortada de la nametable
  sombreada, con scroll copiado y split de scroll en medio del
  cuadro (HUD fijo + pista rodando), SCX/SCY limitados a la holgura
  de la ventana cuando la franja está activa.
- **Franja comprimida (HUD y logo)**: líneas de texto de arriba
  (marcador/HI/STAGE/TIME/REST/SPEED; logo y menú en el título) van
  a la capa Window, comprimidas de 28→20 columnas descartando
  columnas de tile vacías en vez de apretar 256→160 — fue lo que
  volvió SPEED, km y los campos legibles y separados. Precio
  declarado: logo sin espacio entre las palabras, REST/SPEED
  apretados.
- **Título recompuesto** (etapa 6): Konami® entero encima de la
  franja, franja del logo en WY=16 con cambio de pattern table por
  raster (STAT LY=16/40), copyright y menú (que son sprites) con
  desplazamiento propio, cursor alineado al nivel seleccionado.
- **Variante D** (ventana de la pista más alta, más cielo, pingüino
  más bajo) generada como ROM separada para comparación en hardware,
  porque la elección de política es de Gabriel. La ROM principal
  mantiene el origen actual.

Pérdidas restantes, declaradas: cielo de la pista cortado (61→4
líneas en la escena medida), TIME OVER fuera de la ventana en la
política principal, laterales de título/mapa cortadas, sprites
64→40. Opciones comparativas con capturas (corte por arriba, squash
vertical, ventana más alta, cámara siguiendo al pingüino) fueron
preparadas en la etapa 5 como simulación offline declarada, no ROM.

## ISR de VBlank y el plazo de 4.560 dots

La presentación entera necesita caber en el VBlank. El orden actual
(etapa 5 gráfica): OAM DMA → franja (tiles + mapa/atributos) →
paletas solo-sucias (sombra RGB555 precomputada, máscara de slots)
→ ventana GDMA solo si el buffer cambió y el LY lo permite →
atributos de la ventana. El trabajo que no cabe **se rearma** para
el VBlank siguiente en vez de perderse; GDMA que cruzaba al modo 3
era la causa de letras faltando y atributos viejos. La franja solo
se enciende con transferencia garantizada, con histéresis de fallo
de 3 VBlanks y handshake para que la ISR no consuma pendiente en
medio de la copia del HUD.

## Lo que el hardware real enseñó

En el emulador el HUD era legible; en el CGB-001 desaparecía y el
título se degradaba (video de Gabriel, etapa 5). Causa raíz (etapa
6): la expiración de la histéresis leía la variable errada
(`APRESENTAR_ORCAMENTO` en vez de `FAIXA_FALHA_DESDE`, escrita y
nunca leída) — la gracia de 3 VBlanks no existía, y la fase del
split en hardware hacía que la decisión fallara y matara la franja
sin recuperación. Corrección aplicada y validada en PyBoy (HUD
presente, inyección de fallo no derriba el HUD de forma permanente);
**la prueba final es la nueva prueba en el aparato**. Lección
permanente: presentación aprobada solo en el emulador no está
aprobada.

Defectos gráficos ya corregidos con conteo antes/después: franja
negra intermitente en la pista (170/948 cuadros → 0/952, etapa 4),
barra negra del mapa ANTARCTICA (48/207 → 3/183 → residuo de 2
cuadros, etapas 5–6), OAM truncada perdiendo pingüino/foca, «E»
deformado en el título por split en pantalla estática.

## Etapa 15: color y mapa

Defecto de atributo dependiente de fase corregido (atributo/paleta
sucios del cambio de escena ya no se descartan; el mapa ANTARCTICA
recupera el continente naranja), escena estática sin franja con
corte centrado (mapa centrado) y paleta `viva-lcd`/`fiel` refinada
por el óptimo perceptual en la PC (ΔE medio 9,94→8,69 en los 64
colores, contra la referencia declarada). Partida a 60,43/s en el
método reproducible. El color exacto solo lo confirma el CGB-001;
laterales del mapa cortados y SOUTHPOLE pequeño siguen pérdidas
declaradas; huecos de la pista y progresión de fase aguardan
prueba en hardware. Detalles en
[`maquina-semantica-etapa-15.md`](maquina-semantica-etapa-15.md).
