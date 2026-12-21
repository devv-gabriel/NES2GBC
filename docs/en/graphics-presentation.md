# Graphics presentation

The geometric problem is unsolvable without loss: the NES draws
256×240, the GBC shows 160×144. Cropping, compressing a strip,
moving the HUD to the Window layer and following the character with
a camera are different ports, with different losses. This document
declares which policy is in use, what it loses and what is a
fixable defect — the two never mix.

## Format conversion (not byte conversion)

- NES planar CHR → GBC interleaved tiles, two pattern tables in the
  VRAM banks; CHR RAM writes supported.
- Coarse NES attributes (32×32 px grid) expanded to per-tile GBC
  attributes.
- NES palettes → RGB555, with byte order verified on a rendered
  frame (a swapped channel passes unit tests and only shows to the
  eye: it already happened, blue logo coming out red in 0.5.0).
- OAM converted with selection: 64 NES sprites → 40 GBC, 10 per
  line; sprites entirely under the HUD strip are dropped in
  selection, freeing slots. On the reference game the oracle counts
  43 visible in the scene and a maximum of 8–9 per line — the
  per-line limit is not the bottleneck, the total is.
- The sprite-0 + scroll-reset trick (fixed NES HUD) becomes target
  structure: strip on the Window layer, without depending on sprite
  timing.

## Current policy

- **Main scene**: visible window cropped from the shadowed
  nametable, with copied scroll and a mid-frame scroll split (fixed
  HUD + scrolling track), SCX/SCY limited to the window's slack
  when the strip is active.
- **Compressed strip (HUD and logo)**: top text lines
  (score/HI/STAGE/TIME/REST/SPEED; logo and menu on the title) go
  to the Window layer, compressed from 28→20 columns by dropping
  empty tile columns instead of squeezing 256→160 — that is what
  made SPEED, km and the fields legible and separated. Declared
  price: logo with no space between words, REST/SPEED squeezed.
- **Recomposed title** (stage 6): whole Konami® above the strip,
  logo strip at WY=16 with raster pattern-table switch (STAT
  LY=16/40), copyright and menu (which are sprites) with their own
  offset, cursor aligned to the selected level.
- **Variant D** (taller track window, more sky, penguin lower)
  generated as a separate ROM for hardware comparison, because the
  policy choice is Gabriel's. The main ROM keeps the current
  origin.

Remaining losses, declared: track sky cropped (61→4 lines in the
measured scene), TIME OVER outside the window in the main policy,
title/map sides cropped, 64→40 sprites. Comparative options with
captures (top crop, vertical squash, taller window, camera
following the penguin) were prepared in stage 5 as a declared
offline simulation, not a ROM.

## VBlank ISR and the 4,560-dot deadline

The whole presentation must fit in VBlank. Current order (stage-5
graphics): OAM DMA → strip (tiles + map/attributes) → dirty-only
palettes (precomputed RGB555 shadow, slot mask) → GDMA window only
if the buffer changed and LY allows → window attributes. Work that
does not fit **re-arms** for the next VBlank instead of being lost;
GDMA crossing into mode 3 was the cause of missing letters and
stale attributes. The strip only turns on with a guaranteed
transfer, with 3-VBlank failure hysteresis and a handshake so the
ISR does not consume a pending item mid-HUD-copy.

## What real hardware taught

In the emulator the HUD was legible; on the CGB-001 it vanished and
the title degraded (Gabriel's video, stage 5). Root cause (stage
6): hysteresis expiry read the wrong variable
(`APRESENTAR_ORCAMENTO` instead of `FAIXA_FALHA_DESDE`, written and
never read) — the 3-VBlank grace did not exist, and the split phase
on hardware made the decision fail and kill the strip with no
recovery. Fix applied and validated in PyBoy (HUD present, failure
injection does not permanently drop the HUD); **the final proof is
the retest on the device**. Permanent lesson: presentation approved
only in the emulator is not approved.

Graphics defects already fixed with before/after counts:
intermittent black strip on the track (170/948 frames → 0/952,
stage 4), ANTARCTICA map black bar (48/207 → 3/183 → 2-frame
residue, stages 5–6), truncated OAM losing penguin/seal, deformed
"E" on the title from a split on a static screen.

## Stage 15: color and map

Phase-dependent attribute defect fixed (dirty attributes/palette
from a scene change are no longer discarded; the ANTARCTICA map
gets its orange continent back), static scenes without a strip use
a centered crop (centered map) and the `viva-lcd`/`fiel` palettes
were refined by the perceptual optimum on the PC (mean ΔE
9.94→8.69 over the 64 colors, against the declared reference).
Gameplay at 60.43/s in the reproducible method. Exact color is
only confirmed on the CGB-001; cropped map sides and small
SOUTHPOLE remain declared losses; track holes and stage progression
await hardware proof. Details in
[`semantic-machine-stage-15.md`](semantic-machine-stage-15.md).
