# Stage 13 — correct colors on the real LCD and a color network

[Português](../maquina-semantica-etapa-13.md) | [English](semantic-machine-stage-13.md) | [Español](../es/maquina-semantica-etapa-13.md)

Gabriel tested stage 12 on his real CGB-001: better, **but the
colors are wrong**. He was right, and it was not just the LCD: the
color table up to stage 12 had wrong hues against the NES
reference, white at 29/31 and no compensation for the reflective
LCD. **Not 100%**: exact color on the LCD only his CGB-001 can
confirm, and holes/stage progression still await his confirmation.

## Diagnosis (oracle × generated table)

Declared reference: the classic 2C02 palette in RGB888. The NES
has no single RGB (the 2C02 generates NTSC composite video and
every TV decodes it differently; see the NESdev Wiki discussion,
"PPU palettes"), so every error here is measured against that
reference, as CIE76 ΔE (Lab) between the seen color and it.

The oracle on Antarctic Adventure (3,600 scripted frames) uses
only 10 indices — `00 0F 12 26 27 29 2C 30 38 3D` — and never
writes emphasis/grayscale to $2001 (only `$00`, `$06`, `$1E`). In
the used indices the old table was wrong like this (RGB555
expanded): $12 blue #0058F8 came out #3131EE (purple), $38 pale
yellow #F8D878 came out #CDD57B (greenish), $3D pinkish white
#F8D8F8 came out #A4A4A4 (gray), $2C cyan #00E8D8 came out
#39B4CD, $30 white #FCFCFC came out #EEEEEE (29/31, and $20 equal
to $30), $00 gray #7C7C7C came out #525252.

Verified with proof, no error: BCPS/OCPS byte order (low first),
R bits 0-4/G 5-9/B 10-14, universal backdrop via the slot-0
shadow, background × sprite in one table, attributes. Real errors
found: the hues above, white 29/31, $20 = $30, and **color
emphasis (bits 5-7) and grayscale (bit 0) of $2001 ignored** —
Antarctic does not use them, generic games do.

Separating LCD from real error: the GBC reflective LCD washes
color out (channel mixing, capped at 30/31; the emulator model
described in bsnes' color article). Even a monitor-perfect table
looks dull on hardware. But purple/greenish/gray hues are neither
LCD nor camera effect: that was the table.

## Generic fix via profile

New key **`apresentacao.paleta = viva-lcd | fiel | legada`**
(default `viva-lcd`, also in the GUI in three languages), tables
generated on the PC as constants — zero cost in the ROM:

- **`viva-lcd`** (default): inverse of the LCD washout model over
  the reference, so the color *seen on the CGB-001* lands near the
  NES reference. In an emulator without LCD simulation it looks
  oversaturated — declared, on purpose. White at 31/31.
- **`fiel`**: closest RGB555 to the reference by rounding (not
  truncation), grays $00/$10/$20/$30 distinct. Faithful on a
  monitor, washed out on the real LCD.
- **`legada`**: the table up to stage 12, byte for byte, as an
  escape hatch. The ROM is not byte-identical to stage 12 because
  the runtime gained emphasis/grayscale; the table is.

Generic emphasis/grayscale in the runtime: changing the bits
recomputes all 32 RGB555 shadows (grayscale masks the index to
its brightness row; emphasis attenuates non-emphasized channels
to 3/4, an NTSC approximation — PAL swaps red/green, declared)
and dirties every slot. No bit change, one comparison per mask
write. Proof: our own synthetic `gerar-rom-teste-enfase` cycling
normal/red emphasis/blue emphasis/grayscale, captured in PyBoy.

## Neural network for colors

At Gabriel's request, the local network was also trained for the
color mapping, hard rule kept: **the network proposes, proof
disposes**.

- Corpus: 3,072 pairs (NES index × backdrop/background/sprite
  context × 8 emphases × viva-lcd/fiel policies), target = best
  RGB555 from a local search by perceptual ΔE with LCD gamma.
- Held-out: 615 never-trained samples. Mean ΔE: **network 5.53**,
  deterministic conversion 6.99, search optimum 4.46; the network
  beats the deterministic one on 47.8% of held-out (200 epochs,
  fixed seed).
- Proof gate: a suggestion only enters the table if its exact ΔE
  is smaller. On `viva-lcd`, 36/64 suggestions accepted and the
  table's mean ΔE drops from 9.94 to 8.81 (−11%).
- **Off by default** (`desempenho.rede_neural = nao`): the gain is
  measured against the declared LCD model, not against the
  CGB-001, and training costs seconds per conversion. With
  `= sim`, the conversion report prints all numbers above. Also
  declared: the deterministic search would find the optimum
  without a network — the network is trained and measured against
  it, not needed to find it.

## Declared limits

- Exact LCD color only the CGB-001 retest confirms; the washout
  model is an emulator approximation, not a measurement of his
  unit. Pure blue and other extremes do not fit the LCD gamut:
  they saturate.
- Emphasis is a 3/4 NTSC approximation; PAL swaps red/green.
- Track holes and stage progression: still pending hardware
  confirmation, as in stage 12. SameBoy/BGB remain unavailable in
  this environment.
