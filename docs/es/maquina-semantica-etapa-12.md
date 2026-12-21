# Etapa 12 — legibilidad y redimensionamiento automático

La etapa 12 cambia la compresión 256→160 de la franja de HUD/logo
por **reflujo de campos indivisibles**: la presentación se detecta
en la PC desde muestras del oráculo (estabilidad en espacio de
pantalla, contraste de desplazamiento, campos que cambian en el
lugar, forma del glifo, fuente ASCII/consecutiva, hit de sprite 0 y
escrituras de desplazamiento), se clasifica en **probado /
probable / rechazado** y se reconstruye en la Window del GBC con
tiles íntegros 8×8, respiro entre campos y orden de lectura
preservado. Automático sin prueba cae a la franja comprimida
declarando; modo exigido sin prueba rechaza con motivo. El informe
de conversión declara detección, campos, destinos, diferencial de
presentación y origen de cada decisión.

En Antarctic Adventure: `1P-000000` y `HI-000000` separados, ceros
contables, `STAGE-01`/`TIME` legibles, `REST` completo con `km`
restaurado por sprite reposicionado (el color exacto no existía en
ninguna paleta de BG), `SPEED` completo con barras separadas y
cuenta igual a la del oráculo, título `Antarctic`/`Adventure` en
dos líneas sin fusión y menú entero. `SOUTHPOLE` del mapa sigue
pequeño en el LCD: ya era tile íntegro, trasplantarlo no lo agranda
— límite declarado, no defecto escondido.

## Números medidos

- Partida: **60,84 cuadros de lógica/s** (600 cuadros de lógica en
  589 cuadros GBC, PyBoy CGB, mismo método de la etapa 11; etapa
  11: 587 = 61,05/s). Por encima de la meta de 60,1/s, sin regresar
  más allá de unos cuadros de ruido.
- `apresentacao.hud = faixa-comprimida` en Antarctic reproduce la
  ROM de la etapa 11 **byte-idéntica** (SHA-256
  `a1c9d2702523ca71f973c2092169d4a17f7646161be0fbd03698f6e85e9acbcd`).
- Detección en Antarctic: HUD probado (líneas 3–4, cobertura 100%),
  logo probado (líneas 10–11, cobertura 100%); diferencial de
  presentación campo a campo con 0 divergencias en las muestras.
- Sintéticas UxROM (CHR RAM, cambio PRG) y CNROM (fuente por banco
  CHR) con HUD/contador propio: HUD probado y diferencial de
  presentación 0 en ambas — genericidad fuera del Antarctic.
- Contador sin atraso bajo backlog: camino directo copia solo los
  campos de la línea del contador al mapa destino; meta de
  actualización en hasta 2 VBlanks.

## Huecos y progresión

Los huecos de la pista son tiles de fondo azules en el oráculo y
aparecen en el emulador; el relato de hardware (huecos que no
aparecen / fase que no continúa) se trata como defecto nombrado:
con HUD legible, contador sin atraso y ventana sin atraso por
presupuesto de la franja, la nueva prueba en el CGB-001 debe
confirmar hueco visible con anticipación, completar la fase 1 y ver
la fase 2 empezar. En el oráculo, completar REST=0 lleva a mapa y
STAGE-02; el diferencial lógico largo no completa la fase, así que
la transición no estaba probada por él. **No es 100% sin que el
hardware confirme.**

## Red neuronal

Clasificador de patrones (HUD/contador, logo, hueco/obstáculo,
transición de fase, split, sonido/latencia, negativo) entrenado en
corpus generado en la PC, held-out por familia de variación:
precisión **100,0%** en 980 ejemplos held-out contra **98,0%** de
la regla determinística (3.920 de entrenamiento, 60 épocas).
Ganancia de velocidad/tiempo de conversión medida: **cero** — la
red solo clasifica/ordena en la PC, la ROM no cambia por ella y el
entrenamiento cuesta tiempo. Defectos reales localizados/corregidos
por la red en esta etapa: **0**; HUD, huecos y progresión se
encontraron por video/oráculo y se probaron por diferencial. Regla
dura mantenida: la red propone, la prueba diferencial dispone.
Apagada por defecto (`desempenho.rede_neural = nao`).

## GUI

Refinamiento Qt sin perder ligereza: grupo de opciones de
presentación (HUD automático/reflujo/comprimida/apagado montando
`--ajuste`), barra de progreso indeterminada mientras corre el
núcleo, resumen legible de la conversión (perfil, decisiones,
límites, cuadros/s del informe), icono/identidad dibujado en el
código, atajos (Ctrl+O, F5, Ctrl+Enter, Ctrl+S), foco/orden de
tabulación/nombres accesibles y tema siguiendo el sistema (paleta
Qt). Textos pt/en/es conferidos programáticamente por
`ferramentas/conferir-textos-gui.py` (83/83 campos en los tres
idiomas). La compilación en el Windows de Gabriel (Qt 6.12.1
MinGW, GUI cerrada) sigue como confirmación pendiente.

## Límites honestos

HUD de base, texto de pantalla completa, marcador solo en sprites,
fuente compacta/propia y MMC1 generando `.gbc` siguen sin
materialización (rechazan o caen declarando, según el modo). Una
Window sola. SameBoy/BGB y el CGB-001 real son la prueba final
pendiente.
