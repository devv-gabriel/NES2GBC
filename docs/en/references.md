# References — NES → Game Boy Color port

Documents used to understand the hardware on both sides. nes2gbc
does not have the game's source, only the ROM: NESdev explains what
the original does, Pan Docs explains how to re-present it on the
GBC.

## NES (what the original game does)

- NESdev Wiki — Programming Guide: https://www.nesdev.org/wiki/Programming_guide
- NESdev Wiki — PPU registers: https://www.nesdev.org/wiki/PPU_registers
- NESdev Wiki — PPU pattern tables: https://www.nesdev.org/wiki/PPU_pattern_tables
- Copetti — NES: https://www.copetti.org/writings/consoles/nes/

## Game Boy Color (how to re-present)

- Pan Docs: https://gbdev.io/pandocs/
- Pan Docs — Tile Data: https://gbdev.io/pandocs/Tile_Data.html
- Pan Docs — OAM: https://gbdev.io/pandocs/OAM.html
- Copetti — Game Boy: https://www.copetti.org/writings/consoles/game-boy/

## Direct comparison / porting

- GBDK-2020 — Supported Consoles & Cross Compiling:
  http://gbdk.org/docs/api/docs_supported_consoles.html
  (useful to compare the two hardwares; GBDK itself serves those
  who have C source, which is not our case)
- NESdev Forum — Porting NES Games to GBC:
  https://forums.nesdev.org/viewtopic.php?t=13239

## Tile conversion (already implemented in nes2gbc)

NES tile 8×8, 16 bytes: first the 8 low-plane bytes, then the 8
high-plane ones. On the GBC the planes are interleaved per row:
for an NES tile `b0…b15`, the GBC order is
`b0, b8, b1, b9, …, b7, b15`.
