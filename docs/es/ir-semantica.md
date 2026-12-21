# Intermedio semántico (IR)

La IR es el producto central del sistema: el significado del juego,
representado una vez en la PC, entre la máquina fiel del NES y la
máquina fiel del GBC. Código:
`crates/semantica/src/ir_semantica.rs` (elevador y tipos) y
`crates/semantica/src/interpretador_ir.rs` (intérprete de
referencia para el diferencial). Nombres en pt-BR, como todo el
proyecto.

No confundir con la IR antigua de `crates/ir/` (era opcode a
opcode, con flags explícitas y liveness), mantenida para el
traductor antiguo y sus pruebas exhaustivas.

## Qué representa la IR

- **Bloques básicos** con sucesores tipados: caída al siguiente,
  rama condicional, llamada (`JSR`) con contrato, retorno (`RTS`),
  salto indirecto con conjunto de destinos conocidos (estáticos +
  resueltos por el trace del oráculo).
- **Operaciones semánticas** de los 56 mnemónicos del 6502, con
  modo de direccionamiento, flags producidas/consumidas y región de
  memoria clasificada (RAM, PPU, APU, joypad, ROM, SRAM).
- **Efectos tipados por dominio**, que es donde vive el significado:
  - video: control/máscara de la PPU, scroll, dirección y escritura
    de VRAM (con la ventana del cuadro en que sucede), paleta, DMA
    de OAM, pattern table, espejado;
  - sonido: escritura de APU clasificada por canal y registro;
  - control: lectura de joypad;
  - tiempo: fronteras de NMI y presupuesto por cuadro.
- **Contratos** que el reductor puede explotar con prueba: por
  ejemplo, el driver de sonido del juego de referencia fue
  clasificado (tick con llamador único dentro del NMI, comando
  atómico, borrador exclusivo, un único lector externo) — fue esa
  clasificación la que permitió desacoplar el tick de audio de la
  lógica en la etapa 5, y la detección solo se enciende si cada
  condición se verifica en la IR.

`descrever()` produce un listado legible de la IR para inspección
humana; el prototipo original elevó la rutina de NMI entera del
Antarctic Adventure (85 instrucciones → 39 nodos en 14 bloques) con
prueba diferencial de 2.570 casos y 0 divergencias, antes de escalar
al juego entero.

## Elevación

El elevador combina:

1. **Descubrimiento estático** (`crates/descobrir/`): semillas en
   los vectores RESET/NMI/IRQ, siguiendo ramas, llamadas y tablas de
   salto indexadas — código alcanzable solo por tabla de punteros es
   la pérdida clásica que congela el juego después.
2. **Trace del oráculo**: guion determinístico de 1.800 cuadros
   (título, Start, partida) ejecutado en la máquina fiel; toda
   dirección ejecutada tiene que estar elevada, y los saltos
   indirectos ganan los destinos observados.
3. **Canonización de espejos**: PRG de 16 KiB espejada en
   $8000/$C000 (NROM-128) se canoniza a una sola dirección; ejecutar
   fuera de la PRG es error declarado, no comportamiento silencioso.

## Cobertura declarada (juego de referencia)

- **4.180 instrucciones elevadas en 1.401 bloques.**
- 8.503 de 16.384 bytes de la PRG son código (**51,90%**); el resto
  es dato/tabla/CHR — clasificado, no ignorado.
- Trace: **2.904/2.904 direcciones ejecutadas elevadas (100%)**.
- Saltos indirectos no resueltos estáticamente: 3 — 2 resueltos por
  el trace (34 destinos) y 1 que no ejecutó en el guion, declarado.
- Destinos fuera de la ROM: 0. Conflictos de superposición: 1,
  declarado.

La cobertura es del guion medido, no de todas las entradas posibles
del juego. Un juego nuevo sale con sus números; cobertura baja o
salto no resuelto aparece en el informe del comando `analisar` como
riesgo, antes de generar ROM.

## Intérprete de la IR y diferencial

`interpretador_ir.rs` es una CPU propia, separada de la del
oráculo, que ejecuta la IR usando solo el bus/dispositivos como
hardware. Comparar IR interpretada × oráculo cuadro a cuadro prueba
CPU + elevación (1.800 cuadros, 0 divergencias en el guion con
partida y en el solo-título). El modelo de dispositivos es
compartido entre los dos lados y **no** está probado por ese
diferencial — para él vale la validación externa contra el FCEUX,
con el límite declarado en
[`oraculo-y-verificacion.md`](oraculo-y-verificacion.md).

## De la IR al GBC

La máquina del GBC consume la IR respondiendo costo/capacidad por
efecto y por bloque; el reductor genera SM83 nativo con asignación
de registros por bloque y rutinas específicas por efecto. Ver
[`arquitectura-maquina-semantica.md`](arquitectura-maquina-semantica.md).
Las optimizaciones semánticas solo entran con prueba: fusiones de
latch/bucle de copia detectadas por la máquina del GBC siguen como
propuestas no aplicadas mientras la prueba no cierre — declarado,
no adivinado.
