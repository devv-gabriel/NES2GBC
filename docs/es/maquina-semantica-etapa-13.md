# Etapa 13 — colores correctos en el LCD real y red de color

[Português](../maquina-semantica-etapa-13.md) | [English](../en/semantic-machine-stage-13.md) | [Español](maquina-semantica-etapa-13.md)

Gabriel probó la etapa 12 en su CGB-001 real: mejor, **pero los
colores están incorrectos**. Tenía razón, y no era solo el LCD: la
tabla de color hasta la etapa 12 tenía matices errados contra la
referencia NES, blanco en 29/31 y ninguna compensación del LCD
reflexivo. **No es 100%**: el color exacto en el LCD solo su
CGB-001 lo confirma, y agujeros/progresión siguen pendientes de
confirmación suya.

## Diagnóstico (oráculo × tabla generada)

Referencia declarada: paleta clásica del 2C02 en RGB888. El NES no
tiene un RGB único (el 2C02 genera video compuesto NTSC y cada TV
lo decodifica distinto; discusión en la NESdev Wiki, "PPU
palettes"), así que todo error aquí se mide contra esa referencia,
con ΔE CIE76 (Lab) entre el color visto y ella.

El oráculo en Antarctic Adventure (3.600 cuadros del guion) usa
solo 10 índices — `00 0F 12 26 27 29 2C 30 38 3D` — y nunca escribe
énfasis/gris en $2001 (solo `$00`, `$06`, `$1E`). En los índices
usados la tabla vieja erraba así (RGB555 expandido): $12 azul
#0058F8 salía #3131EE (morado), $38 amarillo pálido #F8D878 salía
#CDD57B (verdoso), $3D blanco rosado #F8D8F8 salía #A4A4A4 (gris),
$2C cian #00E8D8 salía #39B4CD, $30 blanco #FCFCFC salía #EEEEEE
(29/31, y $20 igual a $30), $00 gris #7C7C7C salía #525252.

Verificado con prueba, sin error: orden de bytes en BCPS/OCPS
(bajo primero), R bits 0-4/G 5-9/B 10-14, backdrop universal por
la sombra del slot 0, fondo × sprite en la misma tabla, atributos.
Errores reales: los matices de arriba, blanco 29/31, $20 = $30, y
**énfasis de color (bits 5-7) y gris (bit 0) del $2001
ignorados** — Antarctic no los usa, un juego genérico sí.

Separando LCD de error real: el LCD reflexivo del GBC lava el
color (mezcla canales y capa en 30/31; modelo de emuladores
descrito en el artículo de color de bsnes). Incluso una tabla
perfecta para monitor sale apagada en el hardware. Pero matiz
morado/verdoso/gris no es efecto de LCD ni de cámara: era la tabla.

## Corrección genérica vía perfil

Nueva clave **`apresentacao.paleta = viva-lcd | fiel | legada`**
(predeterminado `viva-lcd`, también en la GUI en tres idiomas),
tablas generadas en la PC como constantes — costo cero en la ROM:

- **`viva-lcd`** (predeterminado): inversa del modelo de lavado
  del LCD sobre la referencia, para que el color *visto en el
  CGB-001* llegue cerca de la referencia NES. En un emulador sin
  simulación de LCD parece saturado de más — declarado, a
  propósito. Blanco en 31/31.
- **`fiel`**: RGB555 más cercano a la referencia por redondeo (no
  truncamiento), grises $00/$10/$20/$30 distintos. Fiel en un
  monitor, lavado en el LCD real.
- **`legada`**: la tabla hasta la etapa 12, byte a byte, como
  salida de emergencia. La ROM no sale byte-idéntica a la etapa 12
  porque el runtime ganó énfasis/gris; la tabla sí.

Énfasis/gris genéricos en el runtime: cambiar los bits recalcula
las 32 sombras RGB555 (gris enmascara el índice a su fila de
brillo; énfasis atenúa el canal no enfatizado a 3/4, aproximación
NTSC — en PAL rojo/verde se intercambian, declarado) y ensucia
todos los slots. Sin cambio de bits, una comparación por escritura
de máscara. Prueba: sintética propia `gerar-rom-teste-enfase`
alternando normal/énfasis rojo/énfasis azul/gris, capturada en
PyBoy.

## Red neuronal para los colores

A pedido de Gabriel, la red local también fue entrenada para el
mapeo de color, con la regla dura mantenida: **la red propone, la
prueba dispone**.

- Corpus: 3.072 pares (índice NES × contexto backdrop/fondo/sprite
  × 8 énfasis × políticas viva-lcd/fiel), objetivo = mejor RGB555
  de una búsqueda local por ΔE perceptual con gama del LCD.
- Held-out: 615 muestras nunca entrenadas. ΔE medio: **red 5,53**,
  conversión determinística 6,99, óptimo de la búsqueda 4,46; la
  red vence a la determinística en 47,8% del held-out (200 épocas,
  semilla fija).
- Puerta de prueba: la sugerencia solo entra en la tabla si su ΔE
  exacto es menor. En `viva-lcd`, 36/64 sugerencias aceptadas y el
  ΔE medio de la tabla baja de 9,94 a 8,81 (−11%).
- **Apagada por defecto** (`desempenho.rede_neural = nao`): la
  ganancia se mide contra el modelo de LCD declarado, no contra el
  CGB-001, y entrenar cuesta segundos por conversión. Con `= sim`,
  el informe de conversión imprime todos los números. Declarado
  también: la búsqueda determinística hallaría el óptimo sin red —
  la red se entrena y se mide contra él, no hace falta para hallarlo.

## Límites declarados

- Color exacto en el LCD solo la reprueba en el CGB-001 lo
  confirma; el modelo de lavado es aproximación de emulador, no
  medición de su aparato. Azul puro y otros extremos no caben en
  la gama del LCD: saturan.
- Énfasis es aproximación 3/4 en NTSC; PAL intercambia rojo/verde.
- Agujeros de la pista y progresión de etapa: siguen pendientes de
  confirmación en hardware, como en la etapa 12. SameBoy/BGB
  siguen indisponibles en este entorno.
