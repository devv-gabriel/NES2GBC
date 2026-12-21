# nes2gbc

[Português](README.md) | [English](README.en.md) | [Español](README.es.md)

Recompilador estático de NES para Game Boy Color: lee la ROM `.nes`
del propio usuario y genera una ROM `.gbc` (MBC5, solo GBC) con
código SM83 nativo — un **port** del juego, no un emulador corriendo
dentro del GBC.

La interfaz principal es la **GUI Qt 6** (`.nes` a la entrada,
`.gbc` a la salida); la CLI hace lo mismo desde la terminal. El
núcleo es Rust puro, sin dependencias externas, con nombres y
comentarios en portugués brasileño (pt-BR). El proyecto no incluye
ninguna ROM de juego.

El portugués es el idioma principal del proyecto; esta traducción
lleva el mismo estado medido y los mismos límites declarados — nada
aquí promete más que el original en portugués.

## La idea: máquina semántica

La arquitectura actual es la propuesta de Gabriel (19/12/2026),
después de que la traducción opcode a opcode (versiones 0.1–0.5.5)
se mostrara el camino equivocado — gráficos remendados, sonido
desincronizado, fluidez extraña:

> Crear una máquina semántica de NES (una especie de emulador bien
> fiel) y una máquina semántica de GBC (muy fiel al hardware). Las
> máquinas corren en una PC, conversan entre sí, pero son una sola
> cosa: generan el intermedio y después generan otra ROM GBC.

```
ROM .nes ──► máquina semántica del NES (oráculo fiel, en la PC)
                    │  significado: bloques, efectos de video/sonido/control
                    ▼
             intermedio semántico (IR)
                    ▲  costo y capacidad, en ciclos T
                    │
             máquina semántica del GBC (destino fiel, en la PC)
                    │
                    ▼
             ROM .gbc nativa (SM83, MBC5, velocidad doble)
```

- La **máquina del NES** ejecuta el juego fielmente en la PC, sin
  límite de tiempo real (~691 cuadros/s en el juego de referencia),
  produce la verdad de referencia cuadro a cuadro y eleva el código
  a la IR.
- El **intermedio** representa significado, no forma: bloques con
  sucesores tipados y efectos clasificados (`EscreverVRAM`,
  `TransferirOAM`, `EscritaAPU`, `LerJoypad`…), con presupuesto de
  tiempo por cuadro.
- La **máquina del GBC** responde cuánto cuesta cada efecto en el
  hardware destino y qué cabe (BG/Window, 40 sprites, HDMA,
  paletas, canales de sonido); donde no cabe, la IR se reescribe
  antes de generar código.
- El **reductor** (rebaixador) transforma la IR en SM83 nativo, con
  asignación de registros por bloque y rutinas generadas específicas
  por efecto — sin shim genérico interpretando registros de la PPU
  en tiempo de ejecución en el camino principal.
- **Verificación diferencial** continua: oráculo × IR interpretada
  × ROM en emulador externo × hardware real.

¿Por qué no un emulador dentro del GBC? Fue medido: un intérprete
6502 en SM83 bien optimizado entrega el **15,5% de la CPU del NES**
(faltan 6,4×) solo en el núcleo, sin video ni sonido. El presupuesto
es de ~4,69 ciclos T del GBC por ciclo del NES. Detalles en
[`docs/es/rendimiento.md`](docs/es/rendimiento.md).

## Estado actual medido

Juego de referencia: **Antarctic Adventure** (mapper 0/NROM, PRG de
16 KiB, CHR de 8 KiB), en la copia de Gabriel. Estado: **etapa 15**
de la máquina semántica, versión **0.6.0** (fuente única en
`[workspace.package]` del `Cargo.toml`; GUI, núcleo y pestaña
Acerca de usan la misma): color/mapa corregidos (el atributo del
cambio de escena ya no se pierde, mapa centrado, paleta viva-lcd
refinada por el óptimo perceptual, ΔE medio 9,94→8,69 en los 64
colores), red neuronal con trazas reales (leave-one-ROM-out), 13
frentes, lazo cerrado divergencia→contraejemplo,
autoentrenamiento por ROM junto al perfil y relato de problema en
la GUI — ver
[`docs/es/red-neuronal-curriculo.md`](docs/es/red-neuronal-curriculo.md)
y [`docs/es/maquina-semantica-etapa-15.md`](docs/es/maquina-semantica-etapa-15.md).
Aguardando reprueba de color/mapa/huecos/progresión en el CGB-001.
No es 100% — los números:

| Medición | Valor | Método |
|---|---|---|
| Título | 59,73 cuadros de lógica/s | PyBoy CGB, método reconstruido de la etapa 7: ventana 300→360 |
| Partida | **60,43 cuadros de lógica/s** | PyBoy CGB, método reproducible: 600 cuadros de lógica en 593 cuadros GBC (etapa 13: 588 = 60,95/s en el mismo método; la corrección de color/mapa cuesta 5 cuadros y sigue por encima de los 60,1/s del NES) |
| Sonido | ~99% del andamento original | tick desacoplado de la lógica; bucle de 25,7 s igual en hardware |
| Suite | 150/150 pruebas | `cargo test --release --workspace` |
| Soak | 36.000 cuadros GBC con y sin entrada, lógica avanzando hasta el fin y Start recuperando | PyBoy CGB, ~10 min emulados |
| Cobertura de la IR | 4.180 instrucciones en 1.401 bloques; 100% de las 3.328 direcciones ejecutadas en el diferencial largo | oráculo + trace unido |
| Diferencial IR × oráculo | **32.400 cuadros, 0 divergencias** | seis guiones, cuadro a cuadro integral |

Evolución histórica de la partida: 32,3/s (0.5.5, opcode a opcode)
→ 44,9 (etapa 3) → 47,5 (etapa 4) → 48,4 (etapa 5 integrada) →
49,4 (etapa 6, método histórico). En la etapa 7 el script
reconstruido midió la etapa 6 en 44,74/s y la etapa 7 en 45,94/s;
los métodos difieren y los números no son directamente comparables
entre sí. En la etapa 8 el Antarctic revalidó idéntico (780 cuadros
GBC, 45,94/s, misma distribución). En la etapa 10 la partida subió
a 737 cuadros GBC (48,62/s, distribución {0: 157, 1: 569, 2: 3,
3: 7, 4: 1}) y en la etapa 11 a 587 cuadros GBC (**61,05/s**,
distribución {0: 27, 1: 522, 2: 36, 3: 1, 4: 1}, 4,6% repetidas),
por encima de los 60,1/s del NES en esta carga; la fase cara
sostenida quedó en 130.204 T/cuadro, bajo el presupuesto de
139.600 T. En la etapa 12 la partida midió 60,84/s, en la 13
60,95/s, en la 14 la ROM salió byte-idéntica a la de la 13 y en la
15, con color/mapa corregidos, 60,43/s (593 cuadros GBC) —
historial rotulado; el estado actual es la tabla de arriba.
Detalles en los informes de etapa (solo en portugués):
[`docs/maquina-semantica-etapa-7.md`](docs/maquina-semantica-etapa-7.md)
y [`docs/maquina-semantica-etapa-8.md`](docs/maquina-semantica-etapa-8.md).

### Hardware real

Probado por Gabriel en un **Game Boy Color kiwi (CGB-001)** con
flashcart **GB Pro+ REV.H** (microSD, MBC5), con video grabado del
aparato (etapa 5): la ROM graba en la flash del cartucho, arranca,
el título abre, el menú navega, el mapa sin barra negra, partida
continua por ~90 s sin congelar, música en el andamento correcto.
El video también probó dos defectos que el emulador no mostraba —
HUD de la partida ausente («sin marcar puntos») y título/menú
degradados — corregidos en la etapa 6 y **aguardando nueva prueba
en hardware** para cerrar. SameBoy aún no fue probado.

## Alcance honesto

- **Hoy, generando `.gbc` por el camino semántico**: mapper 0
  (NROM, PRG 16/32 KiB), mapper 2 (UxROM, PRG 32–256 KiB, solo CHR
  RAM) y mapper 3 (CNROM, PRG 16/32 KiB, CHR ROM 16–64 KiB).
  UxROM/CNROM fueron probados con ROMs sintéticas propias
  (diferencial, PyBoy, soak) — ningún juego comercial de esos
  mappers fue convertido todavía.
- **Mapper 1 (MMC1)**: oráculo, descubrimiento e IR probados con
  ROM sintética; la ROM `.gbc` del MMC1 **aún no se genera** y el
  pedido se rechaza con error claro. MMC3 (IRQ de barrido) es etapa
  futura. No creas en una lista mayor que esta.
- Cada juego sale con **cobertura declarada en número**
  (instrucciones elevadas, saltos indirectos resueltos por trace,
  lo que quedó fuera). El descubrimiento de código es indecidible
  en general: «cualquier ROM perfecto» no es una promesa de este
  proyecto.
- La geometría 256×240 → 160×144 pierde información por definición.
  Corte, compresión de franja y HUD en capa Window son políticas
  con pérdidas declaradas — ver
  [`docs/es/presentacion-grafica.md`](docs/es/presentacion-grafica.md).

## Cómo compilar

### Windows (máquina de Gabriel: Qt 6.12.1 MinGW en `C:\Qt`)

Cierra la GUI antes de recompilar — un ejecutable abierto traba la
carpeta `dist\` y la copia falla. En la carpeta del proyecto,
PowerShell común:

```powershell
powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64
.\dist\nes2gbc-gui.exe
```

El script busca cargo/rustc (host MSVC, vía rustup), Qt, CMake y
Ninja (en Qt y en Visual Studio antes que en el PATH), prueba y
compila el núcleo, compila la GUI, copia los dos a `dist\` y para
en el acto ante cualquier fallo — nunca publica un ejecutable viejo
creyendo que salió bien. Sin `-QtPrefixo`, busca el Qt más nuevo en
`C:\Qt` (acepta `msvc2022_64` y `mingw_64`). Requisitos: Rust
estable con host MSVC, Qt 6 (Widgets), CMake 3.21+, C++17.

### Linux

```bash
./ferramentas/compilar-tudo.sh                    # Qt del sistema
./ferramentas/compilar-tudo.sh ~/Qt/6.5.3/gcc_64  # Qt fuera del sistema
./dist/nes2gbc-gui
```

Requisitos: Rust estable, Qt 6 (Widgets), CMake 3.21+, C++17; en
Debian/Ubuntu también `libgl1-mesa-dev` y `libxkbcommon-dev`. El
núcleo Rust no tiene dependencias externas: `cargo build` no
necesita red.

## Cómo usar

### GUI Qt 6

Elige el `.nes` (botón o arrastrar y soltar), revisa dónde saldrá
el `.gbc` y haz clic en **Generar ROM .gbc**. **Analizar** muestra
el informe de descubrimiento y cobertura antes de generar; también
hay ROM sintética de prueba e informe guardable. Hay selector de
**perfil de configuración** (automático, genérico, por mapper,
juego conocido o archivo `.perfil` — ver
[`docs/es/perfiles.md`](docs/es/perfiles.md)) y selector de idioma
pt/en/es. En la etapa 15 la GUI ganó el panel **red neuronal de
esta ROM** (13 frentes con precisión/regla/confianza, entrenar,
exportar/importar el perfil entrenado), el botón **Relatar problema
en esta ROM** (9 categorías, lista con estados
relatado/corregido/aguardando reprueba/confirmado/persiste),
**Acerca de** (versión, desarrollador, e-mail, repositorio,
licencia y origen del código) y **Manual** incorporado en los tres
idiomas. La GUI llama al núcleo Rust que está a su lado en `dist\`
y revisa que su versión sea la misma que la de ella.

### Línea de comandos

Los nombres de comandos y opciones están en portugués, como el
código:

```bash
cargo test
cargo build --release
./target/release/nes2gbc analisar juego.nes --detalhes
./target/release/nes2gbc construir juego.nes juego.gbc --semantica
./target/release/nes2gbc perfil juego.nes
./target/release/nes2gbc perfil exportar juego.nes juego.perfil
./target/release/nes2gbc construir juego.nes juego.gbc --semantica --perfil juego.perfil --ajuste espelhamento=vertical
./target/release/nes2gbc explicar juego.nes '$C000'
./target/release/nes2gbc gerar-rom-teste teste.nes
./target/release/nes2gbc gerar-rom-teste-uxrom uxrom.nes
./target/release/nes2gbc gerar-rom-teste-cnrom cnrom.nes
./target/release/nes2gbc gerar-rom-teste-mmc1 mmc1.nes
./target/release/nes2gbc rede treinar juego.nes
./target/release/nes2gbc rede estado juego.nes
./target/release/nes2gbc rede exportar juego.nes juego-entrenado.perfil
./target/release/nes2gbc relato registrar juego.nes --categoria cor --descricao "cores incorretas"
./target/release/nes2gbc relato listar juego.nes
./target/release/nes2gbc versao
```

- `analisar` (analizar) — parser iNES/NES 2.0, descubrimiento de
  código, cobertura y veredicto de riesgo (los saltos indirectos no
  resueltos aparecen).
- `construir --semantica` (construir) — el camino actual: el oráculo
  ejecuta el guion, eleva a la IR y reduce a SM83 nativo. Sin
  `--semantica`, usa el traductor opcode a opcode antiguo (0.5.5),
  solo mapper 0, mantenido para comparación. `--sobrescrever`
  permite sustituir la salida existente. La GUI ya llama al camino
  semántico.
- `perfil` (perfil) — muestra el perfil de configuración
  detectado/resuelto de la ROM (capas: estándar → mapper → juego
  por CRC32 → elegido → `--ajuste`), con el origen de cada
  decisión; `perfil exportar` graba el resuelto como `.perfil`
  editable. Formato completo en
  [`docs/es/perfiles.md`](docs/es/perfiles.md).
- `rede treinar|estado|exportar|importar|trace` —
  autoentrenamiento por ROM (estado local versionado junto al
  perfil, 100% local) y corpus de trazas reales; `relato
  registrar|listar|estado` — problemas relatados en esta ROM, que
  entran como contraejemplo/prioridad y aparecen en el informe de
  la conversión siguiente. Contrato completo en
  [`docs/es/red-neuronal-curriculo.md`](docs/es/red-neuronal-curriculo.md).
- `explicar` (explicar) — qué es una dirección (código, dato, tabla)
  y cómo entra en la conversión.
- `gerar-rom-teste[-uxrom|-cnrom|-mmc1]` — ROMs sintéticas propias
  para ejercitar la herramienta y el cambio de banco sin ROM de
  juego.

En Windows, cambia `./target/release/nes2gbc` por
`.\target\release\nes2gbc.exe`.

### Probar en el flashcart (GB Pro+ REV.H)

1. Genera la ROM con nombre corto y simple, ej.: `ANTARCTIC.GBC`
   (512 KiB, MBC5+RAM, solo GBC, checksums revisados).
2. Copia a la **raíz de la microSD** (FAT32). No actualices el
   firmware del GB Pro+ — en ese modelo es congelado de fábrica y
   tratar de actualizarlo puede matar el cartucho.
3. Enciende el GBC, selecciona la ROM en el menú; la primera
   grabación en la flash lleva ~14–22 s.
4. Revisa: título completo (logo, © KONAMI, menú), partida con HUD
   y marcador contando, sonido continuo, fluidez. Si se congela,
   anota el momento/escena — video del título y de ~1 min de
   partida es la mejor evidencia para corregir.

## Límites declarados

- Mappers generando `.gbc`: 0/NROM, 2/UxROM (solo CHR RAM) y
  3/CNROM, probados con sintéticas; MMC1 solo oráculo/IR, sin
  `.gbc`; sin MMC3.
- Partida a 60,43/s en el método reproducible (etapa 15), por
  encima de los 60,1/s del NES en esta carga; sin precisión de
  ciclos del NES (temporización por cuadro/efecto, sprite 0
  aproximado). Bajo backlog el render de la franja HUD puede
  atrasar algunos cuadros (marcador/tiempo).
- El color exacto solo lo confirma el CGB-001 (el ΔE se mide
  contra una referencia declarada en la PC, no contra el LCD del
  aparato); los huecos de la pista y la progresión de fase siguen
  pendientes de prueba en hardware.
- Red neuronal: clasificar no es materializar — los frentes nuevos
  (ilegales, mapper/IRQ, cámara del jugador, DMC/partitura, SRAM,
  especiales) son triaje; el corpus sintético no transfiere a ROM
  real (≈0% en varios frentes en leave-one-ROM-out) y `rotinas` en
  traza real es débil (5,5%). Ningún frente activado cambia la ROM
  sin puerta de prueba determinística.
- La compresión de la franja de HUD/logo (28→20 columnas) deforma
  texto — logo sin espacio entre las palabras, REST/SPEED apretados.
- Sprites 64 (NES) → 40 (GBC), 10 por línea; el corte lateral/
  vertical de la escena es política abierta.
- Sonido: envelope/length aproximados, sin DMC y sin sweep (el
  juego de referencia no los usa; otros juegos pueden necesitarlos).
- HUD/título/color/mapa corregidos en el emulador, **aguardando
  reprueba en el CGB-001**; SameBoy/BGB no disponibles en este
  ambiente; la GUI de la etapa 15 aún no se compiló en el Windows
  de Gabriel.
- Salto indirecto a código no descubierto ni ejecutado en el guion
  del oráculo para en la trampa visible del despachador — nunca
  ejecuta basura en silencio, pero tampoco juega.

## Documentación

Índice completo en [`docs/es/README.md`](docs/es/README.md). Los
principales:

- [`docs/es/arquitectura-maquina-semantica.md`](docs/es/arquitectura-maquina-semantica.md) — las dos máquinas, el intermedio y la conversación entre ellas
- [`docs/es/ir-semantica.md`](docs/es/ir-semantica.md) — formato de la IR y elevación
- [`docs/es/oraculo-y-verificacion.md`](docs/es/oraculo-y-verificacion.md) — oráculo fiel y pruebas diferenciales
- [`docs/es/presentacion-grafica.md`](docs/es/presentacion-grafica.md) — 256×240→160×144, franja Window, políticas
- [`docs/es/sonido.md`](docs/es/sonido.md) — conversión APU → canales del GBC y tick desacoplado
- [`docs/es/rendimiento.md`](docs/es/rendimiento.md) — presupuesto de ciclos y mediciones
- [`docs/es/historial.md`](docs/es/historial.md) — versiones 0.1–etapa 15, qué probó cada una
- [`docs/es/red-neuronal-curriculo.md`](docs/es/red-neuronal-curriculo.md) — currículo de la red neuronal, trazas reales, autoentrenamiento y relato (etapas 14–15)
- [`docs/es/faq-limitaciones.md`](docs/es/faq-limitaciones.md) — preguntas y límites
- [`docs/es/desarrollo.md`](docs/es/desarrollo.md) — guía de desarrollo y contribución
- [`docs/es/perfiles.md`](docs/es/perfiles.md) — perfiles de configuración: formato `.perfil`, claves, precedencia y errores

Documentación también en [portugués](docs/README.md) (idioma
principal; los informes de etapa quedan en pt-BR) e
[inglés](docs/en/README.md).

## Estructura

```
nes2gbc/
├─ crates/
│  ├─ ines/       parser iNES/NES 2.0
│  ├─ mos6502/    tabla y decodificador de los 151 opcodes oficiales
│  ├─ descobrir/  descubrimiento estático de código, CFG, cobertura
│  ├─ ir/         IR antigua (opcode), flags, intérprete de referencia
│  ├─ semantica/  oráculo NES fiel, IR semántica, máquina GBC
│  ├─ gerar/      reductor IR→SM83, traductor antiguo, runtime, layout MBC5
│  ├─ sm83/       simulador SM83 para verificación
│  ├─ perfil/     perfiles de configuración (precedencia, formato .perfil)
│  ├─ rede_neural/ red neuronal local propia (13 frentes, lazo cerrado)
│  └─ cli/        binario nes2gbc
├─ interface-qt/  GUI Qt 6 (.nes → .gbc, informe)
├─ ferramentas/   compilar-tudo.ps1 / compilar-tudo.sh
├─ docs/          documentación (índice en docs/README.md, español en docs/es/)
└─ runtime/       notas del runtime emitido por el crate gerar
```

## Licencia

El nes2gbc es software libre, licenciado bajo la **GNU General
Public License, versión 3** (GPL-3.0-only), según la definió
Gabriel. Desarrollador: **Gabriel Santos** (dev.os@outlook.com) —
<https://github.com/devv-gabriel/NES2GBC>. El texto completo de la
licencia está en el archivo [LICENSE](LICENSE), y los archivos
fuente llevan el encabezado con el identificador SPDX.

Origen del código: código propio del proyecto; el núcleo Rust no
tiene dependencias externas (solo los crates del workspace, ver
`Cargo.lock`) y la red neuronal es propia y local. La GUI usa
**Qt 6** (Core/Gui/Widgets, licencia LGPL v3 de Qt — biblioteca
enlazada, no código copiado). NESdev Wiki y Pan Docs se consultaron
como referencia de hardware, sin copia de código; PyBoy/FCEUX son
solo herramientas de prueba fuera del producto. La pestaña
**Acerca de** de la GUI declara lo mismo.

Las ROMs de entrada son del usuario; ninguna ROM de juego acompaña
el proyecto ni los paquetes de código fuente, y la licencia del
nes2gbc no concede ningún derecho sobre los juegos convertidos.
