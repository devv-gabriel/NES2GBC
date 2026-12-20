# Referências — port NES → Game Boy Color

Documentos usados para entender o hardware dos dois lados. O nes2gbc
não tem o fonte do jogo, só o ROM: NESdev explica o que o original
faz, Pan Docs explica como reapresentar no GBC.

## NES (o que o jogo original faz)

- NESdev Wiki — Programming Guide: https://www.nesdev.org/wiki/Programming_guide
- NESdev Wiki — PPU registers: https://www.nesdev.org/wiki/PPU_registers
- NESdev Wiki — PPU pattern tables: https://www.nesdev.org/wiki/PPU_pattern_tables
- Copetti — NES: https://www.copetti.org/writings/consoles/nes/

## Game Boy Color (como reapresentar)

- Pan Docs: https://gbdev.io/pandocs/
- Pan Docs — Tile Data: https://gbdev.io/pandocs/Tile_Data.html
- Pan Docs — OAM: https://gbdev.io/pandocs/OAM.html
- Copetti — Game Boy: https://www.copetti.org/writings/consoles/game-boy/

## Comparação direta / port

- GBDK-2020 — Supported Consoles & Cross Compiling:
  http://gbdk.org/docs/api/docs_supported_consoles.html
  (útil para comparar os dois hardwares; o GBDK em si serve para
  quem tem o fonte em C, não é o nosso caso)
- NESdev Fórum — Porting NES Games to GBC:
  https://forums.nesdev.org/viewtopic.php?t=13239

## Conversão de tile (já implementada no nes2gbc)

Tile NES 8×8, 16 bytes: primeiro os 8 bytes do plano baixo, depois
os 8 do plano alto. No GBC os planos são intercalados por linha:
para um tile NES `b0…b15`, a ordem no GBC é
`b0, b8, b1, b9, …, b7, b15`.
