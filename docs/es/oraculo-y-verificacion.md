# Oráculo fiel y verificación

La regla del proyecto: ninguna afirmación de corrección sin
evidencia medida, y ninguna capa de verificación sustituyendo a la
otra. El simulador propio es ayuda de depuración, nunca prueba.

## El oráculo (máquina semántica del NES)

`crates/semantica/src/oraculo.rs`: CPU 6502 completa (151 opcodes,
flags exactas, bug de página del `JMP` indirecto), PPU con loopy
v/t/x/w, buffer `$2007`, paleta/espejos, DMA de OAM 513/514,
temporización 262×341, sprite 0 hit por superposición real de
píxeles, APU con length/envelope/frame counter e IRQ, joypads. DMC
solo registros. Produce verdad por cuadro y trace completo.

Un hallazgo de integración que vale registrar: el orden de fase es
reloj base → efectos → extras/DMA. Sin eso, el polling
`LDA $2002 / BPL` con NMI del Antarctic Adventure se traba.
Corregido en los dos lados (oráculo e intérprete de la IR), con
prueba de regresión.

Rendimiento del oráculo: 1.800 cuadros del guion en 2,60 s
(~691 cuadros/s, ~11,5× tiempo real) — holgura para correr guiones
largos y fuzz de estados en la PC.

## Validación externa del oráculo (FCEUX)

Mismo guion determinístico en el FCEUX 2.6.5 headless (Xvfb + Lua),
encabezado corregido a espejado vertical en el FCEUX:

- Suma de la RAM difiriendo en 1 por tramos largos (patrón de RAM
  inicial del FCEUX contra la nuestra en cero), PC en el mismo
  bucle.
- Cuadro 300 de la partida: **4 bytes diferentes de 2.048**.
- NMI en 1.800 cuadros solo-título: FCEUX 1.795 × oráculo 1.798.
- **Límite honesto**: cuadros posteriores divergen (cientos de bytes
  en el cuadro 600). Causas candidatas no separadas: RAM inicial,
  fase de muestreo, temporización fina. El oráculo **no** se declara
  idéntico al FCEUX. Las ROMs de prueba públicas no estaban en el
  ambiente; el dispositivo se valida por pruebas sintéticas propias
  más esta comparación.

## Diferencial IR × oráculo

IR interpretada por CPU separada, comparada cuadro a cuadro
(`QuadroReferencia` entero: RAM, OAM, paleta, hash de VRAM,
efectos, escrituras de APU):

- Guion con Start y partida: **1.800 cuadros, 0 divergencias**.
- Guion solo-título: **1.800 cuadros, 0 divergencias**.
- Diferencial largo de la etapa 7: **32.400 cuadros, 0
  divergencias** en seis guiones (sin entrada, partida
  parada/variada, SELECT una y dos veces, exploración de
  menús/partida). Unión de 3.328 direcciones ejecutadas, 100,0%
  elevadas; valores de escena RAM `$00` de `$00` a `$05`, 117
  transiciones. No probado como escena etiquetada: LEVEL 1/2/3
  individual, fases avanzadas, fin de fase, Game Over, pausa.

Prueba CPU + elevación. El modelo de dispositivos compartido no se
prueba aquí (ver validación externa arriba).

## Diferencial ROM × oráculo

ROM generada corriendo en PyBoy (modo CGB) contra el oráculo, mismo
número de cuadros de lógica: en el título (cuadros 300/600)
divergencia de 8 de 2.048 bytes de RAM (contadores/pila), OAM y
paleta idénticas. En la etapa 7, guion con Start/direccional: 8
bytes diferentes en el cuadro 300, 325 en el 600 y 149 en el 900
(mínimos con desplazamiento de ±5 cuadros: 8, 320 y 91). Guion con
entrada y cuadros tardíos divergen por fase/muestreo, driver de
audio desacoplado y sprite 0 virtual — misma clase ya declarada en
la validación del oráculo.

## Suite y soak

- `cargo test --release --workspace`: **150/150** (etapa 15; historial: 137/137 en la etapa 14, 125/125 en la etapa 10, 121/121 en la etapa 9, 114/114 en la etapa 8; 109/109 en la
  etapa 7), incluidas flags de ADC/SBC/CMP exhaustivas (256×256×2
  casos cada una) contra fórmulas independientes, descubrimiento,
  elevación, máquina GBC e integración semántica.
- Soak en PyBoy CGB: **36.000 cuadros GBC** (~10 min emulados) con
  Start y direccional, sin congelar ni caer en la trampa. Un
  congelamiento puede llegar un minuto después del inicio de la
  partida — soak corto no prueba nada.
- Audio probado por **captura** (muestras y FFT contra las notas
  esperadas), nunca solo por log de registro. Silencio en la captura
  significa conversión no terminada.

## Hardware real

La capa que manda: GBC kiwi CGB-001 + flashcart GB Pro+ REV.H, con
video grabado por Gabriel.

Lo que el video de la etapa 5 probó: grabación en la flash y
arranque, título y menú navegables, mapa sin barra negra, partida
continua ~90 s sin congelar, música en el andamento (~99%, bucle de
25,7 s igual al emulador). Lo que atrapó y el emulador no mostraba:
HUD de la partida ausente y título/menú degradados — causa raíz
encontrada (histéresis de la franja leyendo la variable errada; fase
del split diferente en hardware) y corregida en la etapa 6,
**aguardando nueva prueba en el aparato**. Fluidez fina y flicker a
60 Hz no son medibles en un video comprimido a ~30 fps; sonido en
frases en la grabación puede ser canal débil en hardware o gate del
celular — indistinguible por el video, declarado.

SameBoy aún no fue probado. Ninguna etapa declara 100% antes de la
prueba en hardware cuando el cambio toca presentación, bancos o
despacho.
