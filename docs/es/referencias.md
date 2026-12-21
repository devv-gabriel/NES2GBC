# Referencias — port NES → Game Boy Color

Documentos usados para entender el hardware de los dos lados. El
nes2gbc no tiene el fuente del juego, solo la ROM: NESdev explica lo
que el original hace, Pan Docs explica cómo representarlo en el GBC.

## NES (lo que el juego original hace)

- NESdev Wiki — Programming Guide: https://www.nesdev.org/wiki/Programming_guide
- NESdev Wiki — PPU registers: https://www.nesdev.org/wiki/PPU_registers
- NESdev Wiki — PPU pattern tables: https://www.nesdev.org/wiki/PPU_pattern_tables
- Copetti — NES: https://www.copetti.org/writings/consoles/nes/

## Game Boy Color (cómo representar)

- Pan Docs: https://gbdev.io/pandocs/
- Pan Docs — Tile Data: https://gbdev.io/pandocs/Tile_Data.html
- Pan Docs — OAM: https://gbdev.io/pandocs/OAM.html
- Copetti — Game Boy: https://www.copetti.org/writings/consoles/game-boy/

## Comparación directa / port

- GBDK-2020 — Supported Consoles & Cross Compiling:
  http://gbdk.org/docs/api/docs_supported_consoles.html
  (útil para comparar los dos hardwares; el GBDK en sí sirve para
  quien tiene el fuente en C, no es nuestro caso)
- NESdev Forum — Porting NES Games to GBC:
  https://forums.nesdev.org/viewtopic.php?t=13239

## Conversión de tile (ya implementada en el nes2gbc)

Tile NES 8×8, 16 bytes: primero los 8 bytes del plano bajo, después
los 8 del plano alto. En el GBC los planos se intercalan por línea:
para un tile NES `b0…b15`, el orden en el GBC es
`b0, b8, b1, b9, …, b7, b15`.
