# Documentación del nes2gbc

[Português](../README.md) | [English](../en/README.md) | [Español](README.md)

Índice de la documentación. Los números citados vienen de los
informes de medición de cada etapa; donde haya divergencia entre
documentos antiguos y nuevos, vale el más reciente, con el método
declarado.

El portugués es el idioma principal del proyecto. Los documentos
principales están traducidos aquí; los **informes de etapa quedan
en portugués (pt-BR)** y se enlazan como tales abajo — son el
registro medido, y los documentos traducidos llevan los mismos
números y límites.

## Empieza por aquí

- [`../../README.es.md`](../../README.es.md) — qué es, estado
  medido, cómo compilar (Windows/Linux), GUI, CLI y prueba en el
  flashcart.

## Arquitectura

- [`arquitectura-maquina-semantica.md`](arquitectura-maquina-semantica.md)
  — las dos máquinas semánticas, el intermedio, la conversación de
  costo/capacidad y el reductor. Es el documento central.
- [`ir-semantica.md`](ir-semantica.md) — formato de la
  representación intermedia, efectos tipados, elevación y
  cobertura.
- [`oraculo-y-verificacion.md`](oraculo-y-verificacion.md) —
  oráculo NES fiel, validación contra FCEUX, diferencial cuadro a
  cuadro, PyBoy y hardware real.

El documento de diseño original de la propuesta
([`../maquina-semantica.md`](../maquina-semantica.md), solo en
portugués) registra el diagnóstico del opcode a opcode, la medición
del intérprete y el plan en etapas.

## Subsistemas

- [`presentacion-grafica.md`](presentacion-grafica.md) — geometría
  256×240→160×144, franja Window comprimida, ISR de VBlank, sprites,
  políticas de corte/compresión y lo que el video de hardware
  probó.
- [`sonido.md`](sonido.md) — conversión canal a canal de la APU
  para el GBC y el tick de audio desacoplado de la lógica.
- [`rendimiento.md`](rendimiento.md) — presupuesto de ciclos, la
  medición que descartó emulador dentro del GBC, método de carga
  fija, evolución de rendimiento y el cuello de botella de
  distribución de la etapa 7.
- [`perfiles.md`](perfiles.md) — perfiles de configuración: formato
  `.perfil`, claves y valores, precedencia (estándar → mapper →
  juego por CRC32 → elegido → `--ajuste`), comandos y errores.

## Proyecto

- [`historial.md`](historial.md) — versiones 0.1–0.5.5 (opcode a
  opcode) y etapas 1–8 de la máquina semántica, con lo que cada una
  probó y lo que quedó abierto.
- [`faq-limitaciones.md`](faq-limitaciones.md) — preguntas
  frecuentes y límites declarados (mappers, geometría, sonido,
  precisión).
- [`desarrollo.md`](desarrollo.md) — cómo desarrollar: crates,
  pruebas, convenciones en pt-BR, cómo medir y cómo entregar.
- [`referencias.md`](referencias.md) — referencias de hardware
  (NESdev, Pan Docs) y proyectos relacionados.

## Informes de etapa (registro medido, solo en portugués)

Estos informes no se traducen; los números de los documentos en
español vienen de ellos.

- [`../maquina-semantica-etapas-1-2.md`](../maquina-semantica-etapas-1-2.md)
  — oráculo fiel e IR del juego entero.
- [`../maquina-semantica-etapa-3.md`](../maquina-semantica-etapa-3.md) —
  máquina GBC, reductor y la primera ROM por el camino nuevo.
- [`../maquina-semantica-etapa-5.md`](../maquina-semantica-etapa-5.md) —
  tick de audio desacoplado y barra del mapa.
- [`../maquina-semantica-etapa-5-graficos.md`](../maquina-semantica-etapa-5-graficos.md)
  — ronda gráfica integrada.
- [`../maquina-semantica-etapa-6.md`](../maquina-semantica-etapa-6.md) —
  corrección por el video de hardware real (HUD/título).
- [`../maquina-semantica-etapa-7.md`](../maquina-semantica-etapa-7.md) —
  rendimiento, cuello de botella en ciclos T y diferencial largo de
  32.400 cuadros.
- [`../maquina-semantica-etapa-8.md`](../maquina-semantica-etapa-8.md) —
  mappers UxROM/CNROM generando `.gbc` probado con ROMs sintéticas,
  MMC1 en oráculo/IR sin `.gbc`, Antarctic revalidado sin regresión.

La etapa 4 (rendimiento guiado por costo y causa de los tres
síntomas) está resumida en [`historial.md`](historial.md) y
[`rendimiento.md`](rendimiento.md); el informe completo de ella
quedó en el paquete de entrega de la etapa.

## Documentos históricos

- [`../arquitetura.md`](../arquitetura.md) — diseño original del
  traductor opcode a opcode (0.1–0.5.5), solo en portugués.
  Mantenido como registro; **no** describe la arquitectura actual.

## Licencia

El nes2gbc está licenciado bajo la GNU GPL v3 (GPL-3.0-only); el
texto completo está en el archivo `LICENSE` en la raíz del
proyecto.

- [`maquina-semantica-etapa-15.md`](maquina-semantica-etapa-15.md) — estado actual: color/mapa corregidos (ΔE 9,94→8,69, partida 60,43/s), trazas reales, 13 frentes, lazo cerrado, autoentrenamiento por ROM, relato en la GUI y Acerca de/Manual.
- [`red-neuronal-curriculo.md`](red-neuronal-curriculo.md) — etapas 14–15: programa de entrenamiento de la red según el currículo completo, siete frentes medidas en held-out por familia, matriz de cobertura honesta, trazas reales leave-one-ROM-out, 13 frentes, lazo cerrado, autoentrenamiento y relato; claves `rede.<frente>` del perfil.

Desarrollador: Gabriel Santos (dev.os@outlook.com), versión 0.6.0 (etapa 15) — <https://github.com/devv-gabriel/NES2GBC>. Código propio; núcleo Rust sin dependencias externas; GUI en Qt 6 (LGPL v3 de Qt); NESdev Wiki y Pan Docs solo como referencia de hardware. La pestaña Acerca de de la GUI declara lo mismo.
