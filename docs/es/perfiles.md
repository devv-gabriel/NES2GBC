# Perfiles de configuración

[Português](../perfis.md) | [English](../en/profiles.md) | [Español](perfiles.md)

Un perfil es el conjunto de decisiones de conversión que varían por
ROM: espejado que la placa manda contra el encabezado, política de
pantalla, tick de sonido, techos de rendimiento. En vez de
excepciones repartidas por el código, cada decisión es un **dato
nombrado, con origen declarado**, resuelto en la PC en tiempo de
compilación. Nada del perfil se interpreta en la ROM generada — el
reductor recibe valores finales y emite constantes, así que el
perfil no cuesta rendimiento en el GBC.

Sin perfil informado, el comportamiento es el de siempre: la
resolución automática (estándar → mapper → juego) reproduce el
comportamiento anterior a la etapa 9, y la ROM del Antarctic
Adventure sale **byte-idéntica** a la de la etapa 8.

Las claves, valores y comandos de la CLI están en portugués, como
el código; los mensajes de error están en pt-BR.

## Precedencia

De la menor a la mayor — cada capa solo declara lo que cambia, y el
resto hereda de la capa anterior:

1. **Estándar genérico** — los valores de fábrica (tabla abajo).
2. **Perfil del mapper** — capa incorporada por mapper (0/NROM,
   1/MMC1, 2/UxROM, 3/CNROM). Hoy hereda el genérico; el MMC1
   declara el límite de aún no generar `.gbc`.
3. **Perfil del juego** — identificado por el **CRC32 de PRG+CHR**
   de la ROM. Hoy hay uno: el **Antarctic Adventure**, que fuerza
   `espelhamento = vertical` porque la placa KONAMI-NROM-128 usa
   espejado vertical incluso cuando el encabezado de la traducción
   dice horizontal. Es dato declarado, no excepción escondida en el
   oráculo ni en el generador.
4. **Perfil elegido** — `--perfil <nombre-o-archivo>` en la CLI, o
   el selector de perfil en la GUI. Nombres incorporados:
   `automatico`, `generico`, `mapper-0`, `mapper-1`, `mapper-2`,
   `mapper-3`, `antarctic-adventure`; cualquier otro valor se trata
   como ruta de un archivo `.perfil`.
   - `automatico` (el estándar cuando nada se informa) no fuerza
     nada: valen las capas de mapper y juego.
   - `generico` **salta** las capas de mapper y juego — es como se
     prueba «¿y si no hubiera excepción?». En el Antarctic, eso
     significa volver al espejado del encabezado.
5. **Ajustes manuales** — `--ajuste clave=valor`, repetible, mayor
   precedencia de todas. Misma validación del archivo `.perfil`.

Toda conversión declara el resultado: nombre del perfil, CRC32,
capas aplicadas y el **origen de cada decisión**, más los límites
declarados. Si un número o una política sorprende, el informe dice
de qué capa vino.

## Formato del archivo `.perfil`

Texto simple, una decisión por línea, `clave = valor`. `#` comenta
(línea entera o después del valor), las líneas en blanco se
ignoran. Claves y valores están en portugués sin acento, como los
identificadores del código. Ejemplo completo:

```ini
# Mi perfil para un juego mapper 0 con HUD terco
nome = meu-jogo
espelhamento = vertical
tela.politica = faixa-window
apresentacao.faixa_hud = sim
som.tick_desacoplado = automatico
desempenho.teto_fila_nmi = 32
desempenho.teto_ticks_audio = 3
desempenho.rede_neural = nao
descoberta.quadros_trace = 1800
limite = texto libre declarando un límite conocido
```

Un archivo parcial es válido: declara solo lo que cambia y el resto
hereda de las capas anteriores. `limite` puede repetirse — cada
línea se vuelve un límite declarado en el informe (límites
repetidos idénticos se deduplican en la resolución).

## Claves

| Clave | Valores | Estándar | Qué decide |
|---|---|---|---|
| `nome` | texto no vacío | `generico` | nombre del perfil en el informe |
| `espelhamento` | `cabecalho`, `horizontal`, `vertical`, `quatro-telas` | `cabecalho` | espejado de nametables: seguir el encabezado iNES o forzar |
| `tela.politica` | `faixa-window`, `corte`, `camera` | `faixa-window` | política de adaptación 256×240 → 160×144 (ver abajo) |
| `apresentacao.faixa_hud` | `sim`, `nao` | `sim` | franja comprimida de HUD/logo en la capa Window encendida o no |
| `som.tick_desacoplado` | `automatico`, `ligado`, `desligado` | `automatico` | tick del driver de sonido desacoplado de la lógica (ver abajo) |
| `desempenho.teto_fila_nmi` | entero de 1 a 63 | `32` | techo de la fila de NMI pendientes en el runtime |
| `desempenho.teto_ticks_audio` | entero de 1 a 16 | `3` | techo de ticks de audio encolados |
| `desempenho.rede_neural` | `sim`, `nao` | `nao` | la red neuronal local ordena intentos de equivalencia en la PC (ver abajo) |
| `descoberta.quadros_trace` | entero de 60 a 360000 | `1800` | cuadros del guion del oráculo que guían el descubrimiento/IR |
| `limite` | texto no vacío, repetible | — | límite declarado, impreso en el informe |

Notas por clave:

- **`espelhamento = cabecalho`** confía en el encabezado iNES.
  Forzar `vertical`/`horizontal`/`quatro-telas` es para una placa
  que discrepa del encabezado (el caso del Antarctic) o una ROM con
  encabezado errado.
- **`tela.politica`**: solo `faixa-window` está implementada y
  medida (franja comprimida en Window + ventana de la escena, ver
  [`presentacion-grafica.md`](presentacion-grafica.md)). `corte`
  (corte directo de la ventana visible) y `camera` (cámara siguiendo
  el sprite principal) se reconocen en el formato como políticas
  futuras declaradas: pedir una es **error claro** en la conversión,
  nunca silencio ni caída silenciosa a otra política.
- **`apresentacao.faixa_hud = nao`** apaga la franja de HUD/logo.
  Sirve para un juego sin HUD fijo o para comparar; el HUD del
  juego, si existe, deja de presentarse por la franja.
- **`som.tick_desacoplado`** (ver [`sonido.md`](sonido.md)):
  `automatico` enciende el tick en la tasa de la pantalla solo si el
  análisis de la IR prueba el patrón del driver (llamador único en
  el NMI, comando atómico, borrador exclusivo, un lector externo);
  sin la prueba, el tick sigue por cuadro de lógica como en el
  original. `ligado` **exige** la prueba — sin ella, la conversión
  rechaza con el motivo. `desligado` nunca desacopla: el andamento
  acompaña la lógica.
- **`desempenho.teto_fila_nmi`** por encima de 63 se rechaza porque
  los bits del tick de audio chocarían. Un techo menor descarta NMI
  pendiente antes bajo carga; uno mayor sostiene más trabajo
  atrasado.
- **`desempenho.teto_ticks_audio`** es el techo de la fila de ticks
  del driver de sonido; bajo carga la fila satura en el techo
  (costo declarado en [`sonido.md`](sonido.md)).
- **`desempenho.rede_neural = sim`** activa la red neuronal local
  (crate `rede_neural`, Rust puro, sin dependencia externa): clasifica
  los bloques de la IR y ordena los intentos de equivalencia nativa
  en la PC. Regla dura: la red solo propone; la puerta de prueba
  determinística (reconocimiento exacto del patrón) dispone, y nada
  de lo que ordena cambia la ROM sin pasar la prueba. Medido en la
  etapa 10 en Antarctic Adventure: entrenamiento de ~231 ms, ROM
  byte-idéntica con y sin red — ganancia cero en la conversión, por
  eso el padrão es `nao`.
- **`descoberta.quadros_trace`** mayor cubre más del juego en el
  guion del oráculo (más direcciones ejecutadas y elevadas, ver
  [`ir-semantica.md`](ir-semantica.md)), al costo de tiempo de
  conversión en la PC. No cambia el rendimiento de la ROM generada.

`apresentacao.faixa_hud` también acepta `true`/`false`, `1`/`0` y
`ligado`/`desligado`; la forma canónica exportada es `sim`/`nao`.

## Comandos

```bash
# Muestra el perfil detectado/resuelto de una ROM, sin convertir:
# capas, cada decisión con origen, límites declarados.
./target/release/nes2gbc perfil juego.nes

# Exporta el perfil resuelto como .perfil editable (reimportable
# sin pérdida):
./target/release/nes2gbc perfil exportar juego.nes juego.perfil

# Convierte con perfil elegido y ajustes manuales:
./target/release/nes2gbc construir juego.nes juego.gbc --semantica --perfil meu-jogo.perfil
./target/release/nes2gbc construir juego.nes juego.gbc --semantica --perfil generico
./target/release/nes2gbc construir juego.nes juego.gbc --semantica --ajuste espelhamento=vertical --ajuste desempenho.teto_fila_nmi=16
```

`perfil` y `perfil exportar` también aceptan `--perfil` y
`--ajuste`, para ver/exportar exactamente lo que una conversión
usaría. En la GUI hay selector de perfil (automático, genérico, por
mapper, juego conocido o archivo `.perfil`), botón para ver el
perfil detectado con el origen de cada decisión y exportación a
archivo; la GUI también tiene selector de idioma pt/en/es.

Flujo típico para un juego nuevo: `perfil juego.nes` para ver qué se
detectó → `perfil exportar` → editar el `.perfil` → convertir con
`--perfil juego.perfil` → si funciona, el archivo es la receta
reproducible de esa conversión.

## Errores

Un error de perfil es claro, en pt-BR, y para la conversión — nada
se ignora en silencio:

- **Clave desconocida** — lista las claves válidas.
- **Valor inválido** — dice el valor recibido y los aceptados (ej.:
  `espelhamento invalido: diagonal (use cabecalho, horizontal, vertical ou quatro-telas)`).
- **Fuera del rango** — dice el rango (ej.:
  `desempenho.teto_fila_nmi fora da faixa: 99 (use de 1 a 63; ...)`).
- **Línea sin `=`** — `esperado 'chave = valor'`, con el contenido.
- En el archivo, todo error trae el **número de línea**:
  `perfil invalido na linha 2: chave desconhecida: ...`.
- **Nombre incorporado desconocido** en `--perfil` que tampoco es
  archivo legible: lista los nombres incorporados y la ruta
  intentada.
- **`--ajuste` sin `=`**: pide el formato `clave=valor` con ejemplo.
- **Política de pantalla no implementada** (`corte`/`camera`):
  error claro en la conversión, sin generar ROM con otra política
  en su lugar.
- **`som.tick_desacoplado = ligado` sin la prueba en la IR**: la
  conversión rechaza declarando el motivo, en vez de desacoplar a
  oscuras.

## Límites declarados

- Perfil de juego hoy solo para el Antarctic Adventure (CRC32
  conocidos); otros juegos usan estándar + mapper hasta ganar
  perfil propio — cobertura y límites siguen declarados por juego.
- `tela.politica` solo tiene `faixa-window` implementada; `corte` y
  `camera` son formato reservado, no recurso.
- El perfil no arregla lo que es límite de hardware o de
  descubrimiento: geometría 256×240→160×144, sprites 64→40 y salto a
  código no descubierto siguen siendo lo que son (ver
  [`faq-limitaciones.md`](faq-limitaciones.md)).

## Presentación (etapa 12)

| Clave | Valores | Estándar genérico |
|---|---|---|
| `apresentacao.hud` | `automatico`, `refluxo`, `compacto`, `faixa-comprimida`, `desligado` | `automatico` |
| `apresentacao.hud_fonte` | `original`, `propria-se-provada`, `propria` | `original` |
| `apresentacao.hud_linhas_max` | entero 1–6 | `3` |
| `apresentacao.hud_posicao` | `original`, `topo`, `base` | `original` |
| `apresentacao.hud_confianca_minima` | `provado`, `provavel` | `provado` |
| `apresentacao.logo` | `automatico`, `recompor`, `comprimido`, `original` | `automatico` |
| `apresentacao.texto_tela_cheia` | `nao`, `refluxo` | `nao` |
| `apresentacao.paleta` | `viva-lcd`, `fiel`, `legada` | `viva-lcd` |
| `apresentacao.hud_campo` | repetible: `linha=3 colunas=2-10 destino=0,0` | — |
| `descoberta.quadros_apresentacao` | entero 60–360000 | hereda `descoberta.quadros_trace` |

Automático sin prueba cae a `faixa-comprimida` declarando en el
informe; `refluxo` exigido sin prueba rechaza con motivo.
`apresentacao.faixa_hud = nao` sigue aceptado y equivale a
`apresentacao.hud = desligado`; declarar las dos en la misma capa es
error de conflicto. Antarctic declara `hud = refluxo`,
`logo = recompor` y `hud_linhas_max = 4`. Ver
[`maquina-semantica-etapa-12.md`](maquina-semantica-etapa-12.md).

Color (etapa 13): `apresentacao.paleta = viva-lcd` (predeterminado)
compensa el LCD reflexivo del GBC para que el color visto en el
hardware real llegue cerca de la referencia NES — en el emulador
parece saturado de más; `fiel` es el RGB555 más cercano a la
referencia (monitor); `legada` es la tabla hasta la etapa 12. Con
`desempenho.rede_neural = sim`, la red de color propone entradas de
la tabla y solo entra sugerencia con error de color exacto menor
(puerta de prueba); apagada por defecto. Ver
[`maquina-semantica-etapa-13.md`](maquina-semantica-etapa-13.md).

## Red neuronal por juego y relato (etapa 15)

El perfil acepta 13 claves `rede.<frente> = sim|nao` (7 de la etapa
14 + `ilegais`, `mapper_irq`, `camera_jogador`, `audio_detalhe`,
`sram_bateria`, `especiais`), todas `nao` por defecto; activar una
frente nueva nunca rechaza la conversión. El estado de
entrenamiento por ROM (CRC) vive en el compañero `<perfil>.rede`
(o `<rom>.perfil.rede`), texto versionado local con
precisión/regla/confianza/pesos/contraejemplos por frente y
relatos; `rede treinar|estado|exportar|importar` y `relato
registrar|listar|estado` son el contrato con la GUI. Precisión bajo
la regla determinística apaga la frente y declara la vuelta al
determinístico. Detalles en
[`red-neuronal-curriculo.md`](red-neuronal-curriculo.md).
