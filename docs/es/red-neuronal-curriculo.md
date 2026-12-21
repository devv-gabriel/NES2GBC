# Red neuronal: currículo y matriz de cobertura (etapa 14)

Respuesta honesta a "¿ella posee todo eso?": **no**. Hasta la etapa
13 la red era estrecha — ordenación de equivalencias (etapa 10,
ganancia cero medida), clasificador de patrones (etapa 12) y color
(etapa 13). La etapa 14 añade un programa de entrenamiento según el
currículo definido por Gabriel, en frentes medibles. Abajo: lo que
la red sabe con medición, lo que es determinístico (y debe seguir
siéndolo) y lo que falta.

Regla dura en todas las frentes: **la red propone, la prueba
determinística dispone**. Bajo el umbral de confianza (0,60) cae en
la regla determinística; donde la duda es de ejecución, el destino
es el interpretador de reserva. Sin el lazo de verificación la red
alucina instrucciones plausibles — la verificación es parte del
currículo, no un accesorio.

## Frentes entrenadas en la etapa 14 (medido)

Corpus sintético determinístico generado en el PC (prototipos de
características con ruido y desplazamiento por familia), held-out
por familia nunca vista en el entrenamiento, 50 épocas. Comando:
`nes2gbc rede`.

| Frente (clave del perfil) | Clases | Entrenamiento | Held-out | Red | Regla |
|---|---|---:|---:|---:|---:|
| `rede.codigo_dado` | código, tabla de punteros, texto, gráfico, música, datos de fase, comprimido | 3.920 | 980 | 97,1% | 68,1% |
| `rede.saltos` | tabla directa, lo/hi separados, truco RTS, código en RAM, automodificable, ninguno | 3.360 | 840 | 95,0% | 55,5% |
| `rede.flags` | ninguna, NZ, NZC, V, NZV, todas (liveness) | 3.360 | 840 | 97,5% | 64,5% |
| `rede.hram` | HRAM, WRAM tibia, WRAM fría | 1.680 | 420 | 99,0% | 84,5% |
| `rede.rotinas` | subida PPU, mando, driver de sonido, descompresor, lógica, espera VBlank | 3.360 | 840 | 99,0% | 73,1% |
| `rede.camera_hud` | cámara sigue, HUD Window, corte, pantalla única, split raster | 2.800 | 700 | 98,0% | 74,9% |
| `rede.audio` | pulsos, triángulo, ruido, DMC, driver completo, sin sonido | 3.360 | 840 | 97,0% | 67,6% |

Cobertura sobre el umbral de confianza: 98,6–99,9% del held-out,
con precisión en los aceptados igual o mayor que la general.

**Límite declarado:** la precisión en corpus sintético prueba que
cada frente aprende la estructura de las características; no prueba
acierto en una ROM comercial arbitraria. Eso exige un corpus de
traces reales etiquetados (PC ejecutado = código, lectura = dato),
la próxima fase. Por eso todas las frentes nacen **apagadas** en el
perfil (`rede.<frente> = nao`); encenderlas es decisión del usuario
y ninguna propuesta entra en la ROM sin la puerta de prueba.

Frentes anteriores, también medidas: patrones (etapa 12) 100,0% en
980 reservados contra 98,0% de la regla; color (etapa 13) ΔE 5,53
contra 6,99 determinístico en 615 reservados, −11% de error de
tabla tras la puerta, apagada por defecto; ordenación de
equivalencias (etapa 10) ganancia cero medida, apagada.

## Matriz del currículo (0–12)

Leyenda: **red** = aprendido con medición; **determinístico** =
regla/prueba en el código, correcto así; **falta** = no hecho.

0. **Entrada** (iNES/NES 2.0, mapper, mirroring, batería, trainer,
   región, CHR-ROM/RAM, vectores): determinístico (crate `ines`).
   CHR-RAM en runtime: determinístico parcial (UxROM probado).
1. **Análisis del binario**: red (`codigo_dado`, `saltos`,
   `rotinas`) sobre características; el descubrimiento
   determinístico por trace del oráculo sigue siendo la verdad del
   código ejecutado. Falta: corpus de traces reales etiquetados y
   predicción de destino de salto validada contra trace.
2. **CPU 6502→SM83**: determinístico (151 opcodes, flags, carry
   invertido, direccionamiento, pila, bug JMP($xxFF), ciclos). Red:
   liveness de flags (`flags`). Falta: opcodes ilegales en el
   reductor, superoptimización aprendida verificada por
   equivalencia.
3. **SM83 válido**: determinístico (tabla de opcodes comprobada;
   los 11 indefinidos nunca se generan). No es tarea para la red.
4. **Memoria/mappers**: determinístico (NROM/UxROM/CNROM generan;
   MMC1 parcial sin `.gbc`; MMC3/AxROM faltan). Red: variables
   calientes para HRAM (`hram`). Falta: trampolines aprendidos,
   remapeo de 8 KB (MMC3), CHR a mitad de frame vía HDMA probado.
5. **PPU**: determinístico (loopy v/t/x/w, toggle, lectura
   bufferizada, espejados, OAM, sprite-0, PPUMASK con énfasis/gris
   desde la etapa 13, tiempo 341×262). Falta: bug de overflow de
   sprites fiel, salto de dot en frames impares probado.
6. **Vídeo GBC**: determinístico (tiles planares→intercalados,
   atributos por tile, Window, DMA/HDMA, presupuesto de VBlank).
   Red: cámara/HUD (`camera_hud`) y color (etapa 13). Falta:
   prioridad/corte/flicker de sprites aprendido, cola de escritas
   PPU con modelo de coste aprendido.
7. **Viewport/jugabilidad**: determinístico parcial (HUD en Window
   con reflujo probado, corte declarado). Red: decisión
   cámara/HUD/corte. Falta: cámara que sigue al jugador
   materializada (localizar la variable de posición), pantalla
   única redibujada, PAL.
8. **Audio**: determinístico (canales, fórmulas de período,
   envelope/length, tick desacoplado). Red: identificación de
   driver/canales (`audio`). Falta: DMC aproximado, sweep fiel,
   extracción de partitura del driver.
9. **IO/interrupciones/tiempo**: determinístico ($4016→$FF00,
   NMI→VBlank, polling, double speed). Falta: IRQ de mapper→STAT
   probado (depende de MMC3), HALT+interrupción como equivalencia
   general, detección de dependencia de timing exacto.
10. **Cartucho GBC**: determinístico (header, MBC5, checksums).
    Falta: SRAM con batería materializada, trampolines generales.
11. **Casos especiales**: falta casi todo (audio de expansión
    VRC6/VRC7/N163/Sunsoft 5B/MMC5/FDS, PAL, open bus, DMA del DMC,
    carrera en $2002, efectos a mitad de frame) — declarado,
    rechazado o aproximado con motivo, nunca silencioso.
12. **Entrenamiento/verificación**: red con held-out por familia,
    confianza calibrada con umbral y fallback, puerta de prueba
    determinística, diferencial largo de 32.400 frames. Falta:
    contraejemplos de divergencia real volviéndose dato
    automáticamente, recompensa equivalencia→ciclos→tamaño en lazo
    cerrado, pares 6502↔SM83 generados en masa validados por
    emulación diferencial.

## Cómo encender una frente

En el archivo `.perfil` o con `--ajuste`:

```text
rede.codigo_dado = sim
rede.saltos = sim
```

El informe de conversión declara cada frente y su origen.
Encenderlas no cambia hoy la ROM de Antarctic Adventure: las
frentes proponen al análisis; quien decide sigue siendo la prueba.

## Etapa 15: trazas reales, frentes nuevas, lazo cerrado, autoentrenamiento y relato

### Corpus de trazas reales (leave-one-ROM-out)

Comando: `nes2gbc rede trace <rom.nes> [--quadros N]` (1800 por
defecto). El oráculo ejecuta la ROM del usuario + 6 sintéticas
propias (mappers 0/1/2/3); etiquetas de lo observado: PC ejecutado
= código, bloque no ejecutado = dato, destinos de salto observados,
papel de rutina por efecto dominante, scroll/APU por ventana de 30
cuadros, liveness de flags estática, HRAM por referencia estática
ponderada (proxy declarado). Held-out = la ROM entera fuera del
entrenamiento. Ninguna ROM entra en paquete; corpus local.

Medido con Antarctic Adventure (traducción, CRC `36024195`, 1800
cuadros, 17.291.643 instrucciones, 2.709 ejemplos) + sintéticas:

| Frente | Held-out total | Traza | Sintético etapa 14 | Mixto | Antarctic fuera (traza/regla) |
|---|---:|---:|---:|---:|---|
| `codigo_dado` | 9.670 | 97,5% | 0,0% | 96,9% | 54,7% / 51,3% |
| `saltos` | 262 | 99,2% | 0,0% | 99,2% | 99,2% / 0,0% |
| `flags` | 2.203 | 69,0% | 5,4% | 71,8% | 69,1% / 4,5% |
| `hram` | 176 | 72,2% | 47,2% | 56,8% | 72,2% / 33,5% |
| `rotinas` | 145 | 5,5% | 21,4% | 7,6% | 5,5% / 62,8% |
| `camera_hud` | 420 | 100,0% | 58,1% | 85,7% | 100,0% / 0,0% |
| `audio` | 420 | 95,5% | 0,0% | 95,5% | 68,3% / 93,3% |

Lectura honesta: el corpus sintético de la etapa 14 **no transfiere**
a características reales (≈0% en varias frentes); la traza
transfiere bien en saltos/cámara/audio/código en sintéticas, pero
Antarctic fuera del entrenamiento es mucho más difícil; `rotinas`
LORO es débil porque el entrenamiento solo tiene ~34 rutinas
sintéticas. Por eso importa el autoentrenamiento por ROM.

### Autoentrenamiento por ROM junto al perfil (GUI)

Contrato exacto (acepta `--idioma en|es`; salida parseable):

```text
nes2gbc rede treinar <rom.nes> [--perfil <archivo.perfil>] [--quadros N]
nes2gbc rede estado <rom.nes> [--perfil <archivo.perfil>]
nes2gbc rede exportar <rom.nes> <salida.perfil>
nes2gbc rede importar <rom.nes> <entrada.perfil>
nes2gbc rede frente <rom.nes> <frente> sim|nao [--perfil ...]
```

Salida por frente: `rede.<frente>: precisao X% (regra Y%) confianca
Z% exemplos N contraexemplos M ligada=sim|nao`. Estado local
versionado (v1) en el compañero `<perfil>.rede` o, sin `--perfil`,
`<rom>.perfil.rede` junto a la ROM: CRC, rondas, precisión/regla/
confianza/ejemplos/contraejemplos/pesos por frente y relatos. Cada
`rede treinar` es una ronda incremental; exportar graba
`<salida>.perfil` + `<salida>.perfil.rede`; importar valida
CRC/versión. Entrenamiento 100% local; puerta de prueba
determinística obligatoria. **Si la precisión cae bajo la regla
determinística, la frente se apaga, vuelve al determinístico y la
salida lo declara** (`precisao caiu abaixo da regra deterministica;
voltou ao deterministico (fallback)`).

Medido en Antarctic (ronda 1): `codigo_dado` 76,1% (regla 44,6%),
`saltos` 100,0%, `flags` 54,4% (4,2%), `hram` 94,3% (25,7%),
`rotinas` 82,8% (72,4%), `camera_hud` 100,0%, `audio` 100,0% (91,7%).

### Frentes nuevas (clasificar ≠ materializar)

13 frentes en el perfil, apagadas por defecto; activar una frente
nueva nunca rechaza la conversión. Held-out medido (`nes2gbc rede`;
`ilegais` usa el espacio real de los 105 opcodes ilegales):

| Frente | Held-out | Red | Regla | Sigue faltando (materializar) |
|---|---:|---:|---:|---|
| `rede.ilegais` | 1.209 | 71,1% | 8,3% | Oráculo/reductor no ejecutan ilegales; la tabla determinística es la verdad |
| `rede.mapper_irq` | 700 | 99,1% | 80,3% | MMC3/AxROM no existen en oráculo/generador; IRQ→STAT sin prueba |
| `rede.camera_jogador` | 700 | 98,9% | 77,4% | Localizar la variable de posición y materializar cámara en GBC |
| `rede.audio_detalhe` | 700 | 100,0% | 82,1% | DMC aproximado, sweep fiel, extracción de partitura |
| `rede.sram_bateria` | 560 | 99,5% | 76,8% | SRAM con batería materializada y guardado persistente |
| `rede.especiais` | 700 | 99,6% | 79,6% | Chips de expansión, timing PAL, open bus en el oráculo |

### Lazo cerrado divergencia → contraejemplo

`crates/rede_neural/src/laco.rs`: la divergencia del diferencial se
vuelve contraejemplo etiquetado con peso, reentrena y remide
precisión, error de calibración (ECE) y fracción en fallback.
Recompensa lexicográfica declarada: **equivalencia > ciclos >
tamaño**. Bajo el umbral 0,60 decide la regla determinística. Una
prueba con divergencia sintética inyectada prueba que el lazo
aprende sin derrumbar el held-out.

### Relatar problema en esta ROM

```text
nes2gbc relato registrar <rom.nes> --categoria <clave> --descricao <texto> [--momento <texto>] [--anexo <archivo>] [--perfil ...]
nes2gbc relato listar <rom.nes> [--perfil ...]
nes2gbc relato estado <rom.nes> <id> relatado|corrigido|aguardando_reteste|confirmado|persiste [--perfil ...]
```

Categorías: `cor|mapa|hud_contador|grafico_buracos|som|lentidao|
controle|progressao|travou`. Listar imprime
`problema.<categoria>: estado=relatado|corrigido|aguardando_reteste
<detalle>`. El relato persiste en el estado de la ROM (CRC),
exportable con el perfil entrenado; anexo existente se copia a
`<estado>.anexos/`. Entra como contraejemplo/prioridad de la frente
correspondiente y el informe de la conversión siguiente lista los
problemas conocidos aún no confirmados.
