# Historial de versiones

Lo que cada versión probó — y lo que quedó abierto. Los números son
los medidos en la época, con el método declarado en los informes de
cada ronda. El giro de arquitectura es la propuesta de Gabriel el
19/12/2026: abandonar la traducción código por código y construir
las dos máquinas semánticas en la PC.

## Era opcode a opcode (0.1–0.5.5)

Traductor y CLI en Rust puro, GUI Qt 6 en C++, ROM generada en SM83
nativo traducido instrucción a instrucción con runtime/shim
genérico.

- **0.1–0.3.x** — fundación: parser iNES/NES 2.0, decodificador de
  los 151 opcodes, descubrimiento de código/CFG/cobertura para
  mapper 0, IR con flags explícitas e intérprete de referencia,
  backend SM83 multibanco MBC5, shim de PPU/joypad, GUI `.nes` →
  `.gbc`. Primeras ROMs del Antarctic Adventure: pantalla negra,
  blanca, solo líneas en el emulador externo — el simulador propio,
  demasiado permisivo, escondía los defectos detrás de pruebas
  verdes.
- **0.4.x** — GUI compilando en el Windows de Gabriel (Qt MinGW),
  primera ROM generada por él; auditoría estructural expuso falta de
  modelo de ciclos, despachador sin espejo NROM-128 y presentación
  errada. Gabriel definió: clasificar cada parte de la ROM y
  reescribirla semánticamente para el GBC, sin permisividad.
- **0.5.0** — título y partida reconocibles en el simulador propio;
  **se congelaba en PyBoy** y cambiaba rojo/azul. No usar.
- **0.5.1** — correcciones con causa raíz (tabla de salto no
  seguida, paleta RGB555 invertida, lectura de ROM con cambio de
  banco, OAM DMA); validada en PyBoy sin congelar. Partida ~35/s en
  el simulador.
- **0.5.2** — HUD de arriba por la capa Window del GBC,
  actualizándose en la partida; soak de 10 min en PyBoy.
- **0.5.3** — ronda solo de rendimiento: título ~62/s, partida ~22/s
  en PyBoy. Gabriel: aún muy lento, gráficos y sonido por convertir.
- **0.5.4** — rendimiento aislado (estado en registros, flags
  perezosas con prueba): partida ~34/s. No entregada separada;
  integrada en la 0.5.5.
- **0.5.5** — gráficos + sonido + rendimiento en una sola versión:
  HUD y logo enteros por franja Window comprimida 256→160, sonido
  convertido de la APU a los canales del GBC (música de la partida
  de muda a sonando en la captura), título ~60/s y partida ~33–36/s
  (32,3/s en carga fija), suite 74/74, soak de 10 min. Gabriel
  juzgó: «muy malo, camino equivocado» — y propuso la máquina
  semántica. Tenía razón: el diagnóstico técnico confirmó los cinco
  problemas estructurales del opcode a opcode (significado
  repartido, presentación-remiendo, temporización implícita,
  rendimiento simulando la CPU, corrección sin oráculo).

## Era máquina semántica (etapas 1–8)

- **Diseño + medición** — arquitectura del sistema único en la PC;
  intérprete 6502 en SM83 medido al 15,5% de la CPU del NES,
  descartando emulador dentro del GBC por número; prototipo de
  elevación de la rutina de NMI entera con diferencial de 2.570
  casos y 0 divergencias.
- **Etapa 1** — oráculo NES fiel en la PC (CPU+PPU+APU), ~691
  cuadros/s en el juego de referencia, validado contra el FCEUX con
  límite declarado (4 bytes de RAM diferentes en el cuadro 300;
  divergencia tardía no separada).
- **Etapa 2** — IR semántica del juego entero: 4.180 instrucciones
  en 1.401 bloques, cobertura declarada, diferencial IR × oráculo de
  1.800 cuadros con 0 divergencias.
- **Etapa 3** — máquina semántica del GBC (capacidades con costo) +
  reductor IR→SM83: primera ROM por el camino nuevo, partida 32,3 →
  **44,9/s** (+39%) en la misma carga, código generado menor, suite
  108/108. Gabriel probó: mejoró mucho; gráficos, sonido sin
  sincronía y fluidez aún extraños.
- **Etapa 4** — rendimiento guiado por el costo por cuadro y causa
  raíz de los tres síntomas medida: fluidez = lógica a 47,5/s contra
  pantalla a 59,7/s (~26% de pantallas repetidas); sonido a ~79% del
  andamento porque el driver avanza por cuadro de lógica; franja
  negra intermitente en la pista corregida (170/948 → 0/952). ROM
  `ANTARCTIC.GBC` preparada para el GB Pro+ REV.H.
- **Etapa 5** — tick de audio desacoplado de la lógica con prueba de
  reentrada/supresión (andamento de vuelta a ~99%), barra negra del
  mapa corregida en la causa, ronda gráfica integrada (ISR de VBlank
  reordenada por el plazo, HUD legible por compresión 28→20):
  partida 48,4/s, suite 109/109. **Prueba en hardware real** por
  Gabriel (CGB-001 kiwi + GB Pro+ REV.H, video): arranque, título,
  menú, mapa y partida probados en el aparato; HUD ausente y
  título/menú degradados en hardware, defectos que el emulador no
  mostraba.
- **Etapa 6** — corrección por el video: causa raíz del HUD
  (histéresis leyendo la variable errada, fase del split en
  hardware), título recompuesto completo en 144 px (Konami®, logo,
  © 1985 KONAMI, menú con cursor), variante D de política como ROM
  separada para comparación. Partida **49,4/s**, suite 109/109, soak
  sin congelar. **Aguardando nueva prueba en hardware** para cerrar
  HUD/título/marcador en el aparato.
- **Etapa 7** — rendimiento y diferencial largo: JSR/RTS nativo con
  revisión exacta y fallback al despachador (29,6 → 7,3
  entradas/cuadro), `aplicar_oam` especializado, shims preservando
  BC/DE, escritura de VRAM y franja más baratas, caché de sprite 0.
  Trabajo interno 142.525 → 130.337 T/cuadro; PyBoy por el método
  reconstruido 801 → 780 cuadros GBC para 600 de lógica (44,74 →
  45,94/s), título 59,73/s, 27,8% de pantallas repetidas. **No cerró
  60,1/s**: el cuello de botella es distribución/stalls de
  transición (319/600 intervalos por encima del período; peor
  3.710.124 T). Diferencial largo IR × oráculo: **32.400 cuadros, 0
  divergencias**, 3.328 direcciones ejecutadas y 100,0% elevadas;
  LEVEL individual, fases avanzadas, fin de fase, Game Over
  etiquetado y pausa sin prueba. Suite 109/109, soak de 36.000
  cuadros GBC sin congelar. Sin nueva prueba en hardware, sin
  SameBoy.
- **Etapa 8** — mappers con cambio de banco: identidad por banco en
  descubrimiento/IR/trace/reductor; oráculo UxROM/CNROM/MMC1 con
  conflicto de bus y bancos en el diferencial; runtime MBC5 con
  despachador por banco y CNROM con CHR preconvertida vía GDMA.
  **UxROM y CNROM generan `.gbc` probado** con ROMs sintéticas
  propias (diferencial de 400 cuadros con 0 divergencias, cambio
  visible en PyBoy CGB, soak de 36.000 cuadros GBC sin congelar;
  CNROM a ~58,2 cuadros de lógica/s cambiando CHR cada 32 cuadros).
  **MMC1 parcial**: oráculo/descubrimiento/IR probados, `.gbc`
  rechazado con error claro. Antarctic revalidado idéntico a la
  etapa 7 (780 cuadros GBC para 600 de lógica, 45,94/s, misma
  distribución; audio idéntico en la misma ruta; soak sin congelar).
  Suite 114/114. Versión 0.6.0. Sin nueva prueba en hardware, sin
  SameBoy/BGB (no disponibles en el ambiente), ningún juego
  comercial UxROM/CNROM/MMC1 convertido.

- **Etapa 9** — perfiles de configuración en capas (estándar →
  mapper → juego por CRC32 → elegido → ajuste manual, archivos
  `.perfil` editables, decisión sin materialización rechazada con
  motivo) y tres idiomas (pt principal, en, es) en README,
  documentación, GUI y sitio. Antarctic byte-idéntico a la etapa 8
  (45,94/s). Suite 121/121. GUI aún no compilada en el Windows de
  Gabriel.

- **Etapa 10** — ronda de perfección del Antarctic tras Gabriel
  relatar regresión (gráfico, sonido lento/fallado, lentitud,
  control demorado): investigación 5/6/8/9 sin regresión en el
  emulador (8 y 9 byte-idénticas); causa en la fase cara sostenida
  (~295 mil T/cuadro en los cuadros 460–600 de la carga). Fusión de
  bucles en bloque (rellenar/copiar VRAM y RAM, umbral medido de 64
  bytes), caché de grupo de la franja HUD y red neuronal local con
  puerta de prueba (ganancia cero medida en la conversión,
  desactivada por estándar). Partida 780 → 737 cuadros GBC
  (**48,62/s**, 21,3% repetidas), título total 459 → 440, suite
  125/125. **No cerró 60,1/s ni 100%**; soak sin entrada para como
  en la etapa 9; hardware y SameBoy/BGB siguen pendientes.

- **Etapa 11** — perfección del Antarctic cerrando los cuatro
  síntomas de la etapa 10 y el soak: espera de sprite 0 por
  equivalencia, hoja inline, JSR/RTS simple probado, fusiones
  multi-bloque con guarda y reserva (equivalencia 164/164), marcas
  finas de presentación, OAM incremental exacto, franja diferida
  bajo backlog y corrección de la fuga de cuadro nativo del truco
  `PLA/PLA/RTS` en el NMI. Partida 737 → 587 cuadros GBC
  (**61,05/s**, 4,6% repetidas, fase sostenida 130.204 T/cuadro),
  soak de 36.000 cuadros con y sin entrada avanzando hasta el fin,
  suite 126/126. **No es 100%**: hardware y SameBoy/BGB pendientes,
  la franja comprimida sigue deformando texto.

- **Etapa 12** — legibilidad y redimensionamiento automático:
  detección de HUD/logo con niveles probado/probable/rechazado,
  reflujo de campos indivisibles sin aplastar, REST/SPEED/km
  legibles, título en dos líneas, partida 589 cuadros GBC
  (**60,84/s**). **No es 100%**: CGB-001 y SameBoy/BGB pendientes.
- **Etapa 13** — colores correctos en el LCD real: matices errados
  en la tabla vieja (azul $12 morado, amarillo $38 verdoso, blanco
  29/31), sin compensación del LCD reflexivo, énfasis/gris del
  $2001 ignorados. Nueva clave `apresentacao.paleta` (viva-lcd
  predeterminado, fiel, legada), énfasis/gris genéricos y red de
  color (held-out ΔE 5,53 contra 6,99 determinística; puerta acepta
  36/64; apagada por defecto). **No es 100%**: color exacto solo el
  CGB-001 lo confirma. Informe en
  [`maquina-semantica-etapa-13.md`](maquina-semantica-etapa-13.md).

- **Etapa 14** — currículo de la red neuronal: siete frentes
  medidos en held-out por familia sobre corpus sintético
  (código/dato 97,1%, saltos 95,0%, flags 97,5%, HRAM 99,0%,
  rutinas 99,0%, cámara/HUD 98,0%, audio 97,0%, todos por encima
  de la regla y apagados por defecto), matriz de cobertura honesta
  y claves `rede.<frente>`. ROM byte-idéntica a la etapa 13; suite
  137/137. Detalles en
  [`red-neuronal-curriculo.md`](red-neuronal-curriculo.md).

- **Etapa 15** — color/mapa, trazas reales y autoentrenamiento:
  defecto de atributo del cambio de escena corregido, mapa
  centrado, paleta refinada (ΔE 9,94→8,69), partida 60,43/s; red
  con corpus de trazas reales leave-one-ROM-out (el sintético no
  transfiere, `rotinas` LORO débil), 13 frentes (clasificar ≠
  materializar), lazo cerrado, autoentrenamiento por ROM y relato
  de problema en la GUI, más Acerca de/Manual. Suite 150/150,
  diferencial largo 32.400/0 revalidado. **No es 100%**: color
  exacto, huecos y progresión solo los confirma el CGB-001.
  Informe en
  [`maquina-semantica-etapa-15.md`](maquina-semantica-etapa-15.md).

## Abierto

Legibilidad 256×240→160×144 sin aplastar fuente/HUD; política
256×240→160×144 definitiva (elección de Gabriel con capturas);
reducción del MMC1 y después MMC3; juego real UxROM/CNROM para
probar generalización más allá de la sintética; SameBoy; GUI
compilada en Windows en cada ronda. Ninguna versión hasta aquí se
declara 100%.
