# Guía de desarrollo

El código, los comentarios y la documentación principal están en
portugués brasileño (pt-BR); esta guía es una traducción con las
mismas reglas.

## Principios

1. **La precisión no es negociable.** 8 bits para 8 bits: flags,
   modos de direccionamiento y efectos colaterales exactos, o la
   optimización no entra. Flags perezosas y asignación solo donde
   hay prueba de exactitud.
2. **Significado antes que forma.** Nada de traducción código por
   código como camino principal: el juego se eleva a la IR semántica
   y se reduce al hardware destino.
3. **Medir antes de afirmar.** Rendimiento en carga fija nombrada,
   sonido por captura, gráfico por captura comparativa, corrección
   por diferencial. Estimación de modelo no es medición.
4. **Límite declarado vale más que recurso escondido.** Cobertura,
   pérdidas de política y lo que no fue probado van en el informe de
   la ronda, en número.
5. **El hardware real manda.** Emulador aprobando no aprueba
   presentación; el video en el CGB-001 ya atrapó defecto que el
   PyBoy no mostraba.

## Organización del código

Workspace Cargo (edición 2021), Rust puro sin dependencias
externas, nombres/comentarios/documentación en **pt-BR**
(identificadores sin acento; comentarios y textos con acento
normal). GUI Qt 6 en C++.

| Crate | Papel |
|---|---|
| `crates/ines` | parser iNES/NES 2.0, encabezado × placa |
| `crates/mos6502` | tabla y decodificador de los 151 opcodes oficiales |
| `crates/descobrir` | descubrimiento estático, CFG, cobertura, tablas de salto |
| `crates/ir` | IR antigua (opcode) e intérprete de referencia |
| `crates/semantica` | oráculo NES fiel, IR semántica, intérprete de la IR, máquina GBC |
| `crates/gerar` | reductor IR→SM83, traductor antiguo, runtime, layout MBC5 |
| `crates/sm83` | simulador SM83 de verificación |
| `crates/perfil` | perfiles de configuración (precedencia, formato `.perfil`) |
| `crates/cli` | binario `nes2gbc` |
| `interface-qt` | GUI Qt 6 (cáscara; llama al núcleo a su lado) |

## Compilar y probar

```bash
cargo test --workspace          # suite completa (150 pruebas en la etapa 15)
cargo build --release
./ferramentas/compilar-tudo.sh  # núcleo + GUI en dist/ (Linux)
```

Windows: cierra la GUI antes y corre
`powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64`
— el script localiza las herramientas, para en el primer fallo y
nunca publica ejecutable viejo. Detalles en
[`../../README.es.md`](../../README.es.md).

## Cómo validar un cambio

En orden, sin saltar capa:

1. `cargo test --workspace` verde, sin warnings nuevos.
2. Diferencial IR × oráculo en el guion de referencia (1.800
   cuadros) cuando el cambio toca elevación, oráculo o reductor.
3. ROM en **PyBoy modo CGB**: título, Start, partida con
   direccional, HUD, captura de audio, soak de 36.000 cuadros sin
   congelar.
4. Rendimiento por el **método de carga fija** (600 cuadros de
   lógica desde el Start), comparado con el número anterior en el
   mismo método.
5. Cambio en presentación/bancos/despacho: solo cierra con prueba en
   **hardware real** (CGB-001 + GB Pro+) o declaración explícita de
   que aguarda esa prueba.

## Cómo entregar una ronda

- ROM de prueba con nombre corto para el flashcart
  (`ANTARCTIC.GBC`), checksums revisados, sin ROM de juego en ningún
  paquete.
- Patch incremental aplicable sobre el árbol anterior, probado
  aplicándolo en una copia limpia y corriendo la suite en el
  resultado.
- ZIP de código fuente auditado archivo a archivo: sin `.nes`,
  `.gbc`, `target/` ni binario suelto; hashes revisados.
- Informe con números medidos (método nombrado), defectos corregidos
  con conteo antes/después, límites honestos y lo que falta probar.
  Nunca declarar 100% desde simulador, suite verde o captura de
  pantalla.

## Dónde vive cada asunto

Arquitectura en
[`arquitectura-maquina-semantica.md`](arquitectura-maquina-semantica.md),
IR en [`ir-semantica.md`](ir-semantica.md), verificación en
[`oraculo-y-verificacion.md`](oraculo-y-verificacion.md), gráficos
en [`presentacion-grafica.md`](presentacion-grafica.md), sonido en
[`sonido.md`](sonido.md), rendimiento en
[`rendimiento.md`](rendimiento.md), historial en
[`historial.md`](historial.md), perfiles en
[`perfiles.md`](perfiles.md). Referencias de hardware (NESdev Wiki,
Pan Docs) en [`referencias.md`](referencias.md) — lee el
comportamiento exacto del registro antes de modelar, y revisa contra
el oráculo.
