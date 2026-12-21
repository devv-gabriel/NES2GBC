# FAQ y limitaciones

## ¿Qué genera el nes2gbc: emulador o port?

Port. Las máquinas semánticas corren en la PC, en tiempo de
compilación, y la ROM `.gbc` generada es código SM83 nativo. Un
emulador fiel dentro del GBC fue medido y descartado: 15,5% de la
CPU del NES, faltan 6,4× (ver [`rendimiento.md`](rendimiento.md)).

## ¿Qué juegos convierten hoy?

Por el camino semántico: **mapper 0 (NROM)**, PRG de 16 o 32 KiB;
**mapper 2 (UxROM)**, PRG de 32–256 KiB con CHR RAM; y **mapper 3
(CNROM)**, PRG de 16/32 KiB con CHR ROM de 16–64 KiB. UxROM/CNROM
fueron probados con ROMs sintéticas propias (diferencial oráculo ×
IR, ROM generada en PyBoy, soak) — ningún juego comercial de esos
mappers fue convertido todavía, y un juego real puede ejercitar
caminos que la sintética no ejercita. Cada juego sale con cobertura
declarada en número; cobertura baja aparece como riesgo en el
`analisar`.

## ¿Y MMC1/MMC3, los juegos famosos?

MMC1 (mapper 1) está **parcial**: oráculo con registro serial,
modos PRG/CHR y espejado dinámico, descubrimiento e IR probados por
diferencial con ROM sintética — pero la ROM `.gbc` del MMC1 aún no
se genera, y el pedido se rechaza con error claro. MMC3 (IRQ de
barrido) no empezó. Cualquier lista mayor que «0, 2 y 3 generando;
1 en oráculo/IR» está errada. Ver el informe de la etapa 8 (solo en
portugués):
[`../maquina-semantica-etapa-8.md`](../maquina-semantica-etapa-8.md).

## ¿Por qué la pantalla no es igual a la del NES?

Geometría: 256×240 no cabe en 160×144 sin perder algo. La política
actual recorta la escena, comprime la franja de HUD/logo descartando
columnas vacías y recompone el título; las pérdidas declaradas
incluyen cielo cortado, laterales cortadas, logo sin espacio entre
palabras y sprites 64→40. Las opciones (corte, squash, ventana más
alta, cámara) son elección de quien juega, con capturas
comparativas — ver
[`presentacion-grafica.md`](presentacion-grafica.md).

## ¿La fluidez cerró?

En la carga medida del Antarctic Adventure, sí: la lógica corre a
**60,43 cuadros/s** por el método reproducible (etapa 15; 600
cuadros de lógica en 593 cuadros GBC), por encima de los 60,1/s
del NES en esta carga. Historial rotulado: 48,62/s en la etapa 10,
61,05/s en la 11, 60,84/s en la 12, 60,95/s en las 13–14. Eso no
es precisión de ciclos del NES: la temporización es por
cuadro/efecto, sprite 0 es aproximado y bajo backlog el HUD puede
atrasar algunos cuadros. El sonido está desacoplado de ese reloj y
anda a ~99% del andamento original.

## ¿Y la red neuronal, decide la conversión?

No. La red propone, la prueba determinística dispone: 13 frentes
apagados por defecto, ninguno cambia la ROM sin puerta de prueba.
Clasificar no es materializar (los frentes nuevos son triaje), el
corpus sintético no transfiere a ROM real en leave-one-ROM-out y
`rotinas` en traza real es débil. El autoentrenamiento por ROM y
el relato de problema son locales, junto al perfil. Ver
[`red-neuronal-curriculo.md`](red-neuronal-curriculo.md).

## ¿El sonido es igual al del NES?

Convertido canal a canal (pulsos→CH1/CH2, triángulo→wave CH3,
ruido→CH4) con frecuencia exacta y andamento a ~99%.
Envelope/length son aproximaciones; sin DMC y sin sweep — el juego
de referencia no los usa, otros pueden necesitarlos. Ver
[`sonido.md`](sonido.md).

## ¿Funciona en hardware real?

Probado en el GBC kiwi CGB-001 de Gabriel con flashcart GB Pro+
REV.H: arranque, título, menú, mapa, partida y sonido en el
andamento, con video del aparato. Videos posteriores atraparon
HUD/marcador, colores incorrectos y problemas de mapa fuera del
emulador; las correcciones de las etapas 12–15 aguardan reprueba
en hardware — color exacto, huecos de la pista y progresión de
fase solo los confirma el aparato. SameBoy/BGB aún no fueron
probados. No
actualices el firmware del GB Pro+: en ese modelo es congelado y
actualizar puede matar el cartucho.

## ¿Necesito la ROM original?

Sí — el proyecto no incluye ninguna ROM de juego, y los paquetes de
código fuente se auditan para no contener ROM. Para ejercitar la
herramienta sin juego, `nes2gbc gerar-rom-teste teste.nes` genera
una ROM sintética (hay variantes `-uxrom`, `-cnrom` y `-mmc1`).

## ¿Qué pasa con el código que el descubrimiento no alcanza?

Salto indirecto resuelto por el trace del oráculo entra en la IR; lo
que no fue descubierto ni ejecutado en el guion para en la **trampa
visible** del despachador — nunca ejecuta basura en silencio. La
cobertura y los saltos no resueltos se declaran en número en el
informe de análisis.

## ¿Precisión de ciclos?

No hay. La temporización es por cuadro/efecto, sprite 0 es
aproximado, interrupciones entre instrucciones. Efectos de mitad de
cuadro (splits) se tratan como política de presentación del destino,
no como reproducción ciclo a ciclo del NES.

## Límites resumidos

- Generando `.gbc`: mapper 0, 2/UxROM (solo CHR RAM) y 3/CNROM,
  probados con sintéticas; MMC1 solo oráculo/IR; sin MMC3.
- Partida del Antarctic 60,43/s por el método reproducible (etapa
  15), por encima de los 60,1/s del NES en esta carga; sin
  precisión de ciclos.
- Pérdidas geométricas declaradas; sprites 64→40, 10/línea.
- Sonido sin DMC/sweep; envelope/length aproximados.
- HUD/título/color/mapa corregidos en el emulador, aguardando
  reprueba en el CGB-001; huecos/progresión pendientes; SameBoy/BGB
  no disponibles en este ambiente.
- Red neuronal: clasificar ≠ materializar; el sintético no
  transfiere a ROM real; `rotinas` LORO débil; todo apagado por
  defecto y tras puerta de prueba.
- Ninguna versión se declara 100% funcional.
