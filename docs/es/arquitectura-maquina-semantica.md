# Arquitectura de la máquina semántica

Documento central del nes2gbc actual. La propuesta es de Gabriel
(19/12/2026): dos máquinas semánticas fieles — NES y GBC —
corriendo como **un solo sistema en la PC**, conversando entre sí,
generando un intermedio y de él una ROM `.gbc` nativa. Nada de
emulador dentro del GBC (descartado por medición, ver
[`rendimiento.md`](rendimiento.md)) y nada de traducción código por
código (diagnóstico en el documento de diseño, solo en portugués,
[`../maquina-semantica.md`](../maquina-semantica.md)).

```
ROM .nes
   │
   ▼
┌──────────────────────────────┐   efectos, estado, trace
│ máquina semántica del NES    │ ───────────────────────┐
│ (oráculo fiel: CPU+PPU+APU)  │                        ▼
└──────────────────────────────┘              ┌──────────────────┐
   ▲ preguntas de significado                 │ intermedio       │
   │                                          │ semántico (IR)   │
┌──────────────────────────────┐   costo T    └────────┬─────────┘
│ máquina semántica del GBC    │ ◄─────────────────────┘
│ (capacidades del destino)    │   reescritura donde no cabe
└──────────────────────────────┘
   │
   ▼  reductor IR → SM83
ROM .gbc nativa (MBC5, velocidad doble)
```

## 1. Máquina semántica del NES (oráculo)

`crates/semantica/src/oraculo.rs` (~2.300 líneas, Rust puro,
pt-BR). Es un modelo ejecutable fiel del NES, sin límite de tiempo
real:

- **CPU 6502 completa**: 151 opcodes oficiales, flags exactas, bug
  de página del `JMP` indirecto, NMI/IRQ entre instrucciones.
- **PPU**: registros loopy v/t/x/w, buffer de lectura `$2007`,
  paleta y espejos, DMA de OAM (513/514 ciclos), temporización
  262×341, VBlank/NMI, sprite 0 hit por superposición real de
  píxeles. Espejado vertical forzado solo en los CRC32 conocidos
  del Antarctic Adventure, cuyo encabezado dice horizontal contra la
  placa KONAMI-NROM-128 — corrección acotada por checksum (hoy
  declarada como dato del perfil del juego, ver
  [`perfiles.md`](perfiles.md)); otros juegos mantienen el
  comportamiento del encabezado.
- **APU**: length counters, envelope, frame counter con IRQ,
  joypads. DMC solo registros, declarado.
- **Salida por cuadro** (`QuadroReferencia`): RAM, OAM, paleta,
  hash de VRAM, efectos tipados ordenados, escrituras de APU,
  registros y ciclos — la verdad de referencia para el diferencial.
- **Trace completo** de ejecución, que guía el descubrimiento de
  código (saltos indirectos resueltos por lo que realmente ejecutó).

Medido en el Antarctic Adventure: guion determinístico de 1.800
cuadros (título, Start, partida con direccional) en 2,60 s
(**~691 cuadros/s**, ~11,5× tiempo real), 17,3 millones de
instrucciones, 2.904 direcciones distintas ejecutadas. Validación
externa contra el FCEUX 2.6.5 headless y límites de esa comparación
en [`oraculo-y-verificacion.md`](oraculo-y-verificacion.md).

## 2. Intermedio semántico (IR)

`crates/semantica/src/ir_semantica.rs`. Representa **significado**,
no forma de instrucción. Formato detallado en
[`ir-semantica.md`](ir-semantica.md). En resumen:

- Bloques básicos con sucesores tipados (caída, rama, llamada,
  retorno, salto indirecto con destinos conocidos).
- Operaciones semánticas de los 56 mnemónicos, con flags y efectos
  clasificados por dominio: video (`EscreverVRAM` con ventana de
  tiempo, `DefinirRolagem`, `TransferirOAM`, máscara/control de la
  PPU), sonido (`EscritaAPU`), control (`LerJoypad`), memoria.
- Contratos de llamada y presupuesto de tiempo por cuadro cargados
  junto, para que la máquina del GBC pueda responder costo.
- Cobertura declarada en número: en el juego de referencia, 4.180
  instrucciones elevadas en 1.401 bloques; 51,90% de la PRG es
  código; 100% de las direcciones ejecutadas en el guion fueron
  elevadas; 1 salto indirecto no ejecutado en el guion, declarado.

## 3. Máquina semántica del GBC (destino)

`crates/semantica/src/maquina_gbc.rs`. Catálogo fiel de las
capacidades del hardware destino, cada una con costo en ciclos T y
límite:

- BG/Window, 40 sprites (10 por línea), GDMA/HDMA, paletas RGB555,
  bancos de VRAM/WRAM, MBC5, DMA de OAM, canales de sonido CH1–CH4,
  velocidad doble, plazo de VBlank de 4.560 dots explícito.
- API de conversación con la IR: `avaliar_efeito` responde
  cabe/costo/reescritura (ej.: DMA de OAM del NES no cabe tal cual
  — 64 sprites contra 40 exige política de corte); `avaliar_bloco`
  detecta patrones fusionables (par de latch, bucle de copia);
  `custo_por_quadro` confronta el trabajo estimado con el
  presupuesto de ~139.600 ciclos T por cuadro del NES.
- Donde no cabe, la IR se **reescribe antes de generar código** —
  la pérdida se vuelve política explícita, no defecto descubierto
  en el aparato.

El modelo de costo es conservador (sobreestimó ~50% lo medido en la
etapa 3; recalibrado en las etapas siguientes) y sirve para apuntar
donde duele, no para prometer cuadros/s. Quien promete es la
medición en el emulador y en el hardware.

## 4. Reductor IR → SM83

`crates/gerar/src/rebaixar.rs`. Genera el código del juego desde la
IR (ya no desde el traductor opcode a opcode):

- Asignación de registros por bloque: estado del 6502 residente
  (A/X/Y/P en B/C/D/E), flags N/Z perezosas dentro del bloque solo
  donde hay prueba de exactitud — en punto observable, el estado es
  exacto.
- Fronteras de NMI solo en cabeza de bucle y saltos indirectos; fila
  de NMI con techo; presentación solo en el VBlank.
- **Rutinas generadas específicas por efecto** (control/máscara/
  scroll/dirección y escritura de VRAM/OAM/DMA/APU/joypad) llamando
  directo a los cuerpos de materialización — murió el shim genérico
  que interpretaba registros de la PPU en tiempo de ejecución en el
  camino principal. La red genérica quedó solo para acceso dinámico
  (137 de 4.180 nodos en el juego de referencia, incluido el driver
  de sonido indexado `STA $4000,X`, declarado).
- Layout MBC5 multibanco, arranque en velocidad doble, encabezado
  solo-GBC ($C0) con checksums revisados.
- Código generado menor que el del camino antiguo: 64.002 bytes/5
  bancos contra 76.822/11 de la 0.5.5 (etapa 3).

El runtime de presentación (ISR de VBlank, franja Window, sonido)
vive en `crates/gerar/src/runtime.rs` y se describe en
[`presentacion-grafica.md`](presentacion-grafica.md) y
[`sonido.md`](sonido.md).

## 5. Verificación continua

Cuatro capas, ninguna sustituyendo a la otra:

1. **Diferencial IR × oráculo** cuadro a cuadro (1.800 cuadros, 0
   divergencias en el guion de referencia).
2. **Suite del workspace** (150 pruebas en la etapa 15; 114 en la etapa 8): flags
   exhaustivas de ADC/SBC/CMP, descubrimiento, elevación, máquina
   GBC, integración.
3. **Emulador externo fiel** (PyBoy modo CGB): título, Start,
   partida, HUD, sonido capturado, soak de 36.000 cuadros,
   rendimiento en carga fija.
4. **Hardware real** (CGB-001 + GB Pro+ REV.H): video del aparato —
   ya probó arranque/partida/sonido y ya atrapó defectos que el
   emulador no mostraba (HUD ausente, título degradado; etapa 6).

Detalles y límites de cada capa en
[`oraculo-y-verificacion.md`](oraculo-y-verificacion.md).

## 6. Qué se reaprovechó de la era opcode a opcode

Descubrimiento de código y tabla de opcodes, ensamblador SM83 y
layout de bancos, conversiones probadas (paleta, tiles, atributos,
formato de OAM, APU→canales con validación por audio), conocimiento
del juego de referencia (espejado, uso real de la APU, HUD/logo),
GUI/CLI y suite. Murieron como camino principal: traducción
instrucción a instrucción (`crates/gerar/src/traduzir.rs`, mantenido
para comparación) y el runtime genérico de registros.

## 7. Riesgos y límites de la arquitectura

- El descubrimiento de código es indecidible en general: la
  cobertura es número declarado por juego, y el salto a código no
  descubierto para en la trampa visible.
- La geometría 256×240→160×144 no tiene solución mágica; la pérdida
  es política explícita elegida con capturas comparativas.
- Sprites 64→40, temporización fina (splits, IRQ de mapper) y techo
  de velocidad del código reducido son límites reales, medidos en
  cada etapa — hoy la partida del Antarctic está a 48,62/s por el
  método reconstruido contra los 60,1/s del NES.
- Mappers generando `.gbc` (desde la etapa 8, estado actual etapa 15): 0/NROM, 2/UxROM (solo CHR RAM)
  y 3/CNROM, probados con ROMs sintéticas; la identidad de la IR es
  por banco físico. MMC1 tiene oráculo/descubrimiento/IR probados,
  sin reducción todavía; MMC3 es etapa futura declarada.
