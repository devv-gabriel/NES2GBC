# Máquina semántica — etapa 15

Estado actual del proyecto (versión 0.6.0, fuente única en
`[workspace.package]` del `Cargo.toml`). Cuatro frentes integrados,
más Acerca de/Manual en la GUI. No es 100%: el color exacto solo lo
confirma el CGB-001, los huecos de la pista y la progresión de fase
siguen pendientes de prueba en hardware, SameBoy/BGB sin probar.

## Color y mapa

- Defecto de atributo dependiente de fase corregido: atributo/
  paleta sucios del cambio de escena ya no se descartan en la
  presentación (el mapa ANTARCTICA recupera el continente naranja).
- Escena estática sin franja usa corte centrado (mapa centrado, sin
  aplastar); los laterales del mapa siguen cortados y SOUTHPOLE
  sigue pequeño — pérdidas declaradas de la geometría
  256×240→160×144.
- Paleta `viva-lcd`/`fiel` refinada por el óptimo perceptual en la
  PC: ΔE medio 9,94→8,69 en los 64 colores, medido contra la
  referencia NES declarada — no contra el LCD del CGB-001, que es
  quien confirma el color exacto en la reprueba.
- Partida a **60,43 cuadros de lógica/s** (PyBoy CGB, método
  reproducible: 600 cuadros de lógica en 593 cuadros GBC; la etapa
  13 medía 588 = 60,95/s en el mismo método — la corrección cuesta
  5 cuadros y sigue por encima de los 60,1/s del NES). Soak de
  36.000 cuadros GBC sin congelar, lógica avanzando hasta el fin y
  Start recuperando. Diferencial largo revalidado: **32.400
  cuadros, 0 divergencias**. Suite: **150/150**
  (`cargo test --release --workspace`).

## Red neuronal: trazas reales, 13 frentes, lazo cerrado

Detalles y tablas en
[`red-neuronal-curriculo.md`](red-neuronal-curriculo.md). Resumen
honesto:

- Corpus de trazas reales del oráculo con held-out
  leave-one-ROM-out: el corpus sintético de la etapa 14 **no
  transfiere** a ROM real (≈0% en varios frentes); la traza
  transfiere bien en saltos/cámara/audio/código en las sintéticas,
  pero el Antarctic fuera del entrenamiento es mucho más difícil
  (código 54,7%) y `rotinas` LORO es débil (5,5%, contra 62,8% de
  la regla).
- 13 frentes en el perfil (7 de la etapa 14 + `ilegales`,
  `mapper_irq`, `camera_jogador`, `audio_detalhe`, `sram_bateria`,
  `especiais`), todos apagados por defecto. **Clasificar no es
  materializar**: los frentes nuevos son triaje — MMC3/IRQ, cámara
  del jugador, DMC/partitura y SRAM con batería siguen sin
  materialización.
- Lazo cerrado divergencia→contraejemplo con recompensa
  lexicográfica equivalencia > ciclos > tamaño; quien prueba
  equivalencia sigue siendo el diferencial, no la red.
- Autoentrenamiento por ROM junto al perfil (`rede
  treinar|estado|exportar|importar`, estado local versionado por
  CRC, 100% local) y relato de problema (`relato
  registrar|listar|estado`, 9 categorías), con panel y botón en la
  GUI. Precisión por debajo de la regla determinística apaga el
  frente y declara la vuelta al determinístico. Ningún frente
  activado cambia la ROM sin puerta de prueba determinística.

## GUI

Panel de red neuronal de esta ROM, botón Relatar problema en esta
ROM, Acerca de (versión/desarrollador/e-mail/repositorio/licencia/
origen) y Manual incorporado, en los tres idiomas (227/227 textos
revisados en pt/en/es). La GUI revisa la versión del núcleo al
abrir.

## Origen del código

Código propio; núcleo Rust sin dependencias externas (solo crates
del workspace); red neuronal propia y local; GUI en Qt 6
(Core/Gui/Widgets, LGPL v3 de Qt, biblioteca enlazada). NESdev Wiki
y Pan Docs consultados como referencia de hardware, sin copia de
código; PyBoy/FCEUX solo herramientas de prueba fuera del
producto. Licencia del proyecto: GNU GPL v3 (GPL-3.0-only).
Desarrollador: Gabriel Santos (dev.os@outlook.com),
<https://github.com/devv-gabriel/NES2GBC>.
