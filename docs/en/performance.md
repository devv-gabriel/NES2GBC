# Performance and cycle budget

## The budget

- NES (NTSC): 1,789,773 Hz, 29,780.67 cycles per frame at 60.0988
  frames/s.
- GBC in double speed: 8,388,608 T-cycles/s, i.e. ~139,600
  T-cycles per NES frame.
- Ratio: **~4.69 GBC T-cycles per NES cycle**. With an average
  6502 instruction of 3.5 cycles, full real time demands **~16.4
  T-cycles per 6502 instruction** — including PPU, APU and
  presentation in that budget.

## The measurement that ruled out an emulator inside the GBC

A minimal 6502 interpreter prototype in SM83 with the best honest
chance (resident register state, PC mapped on SP, inline table
dispatch, lazy flags, directly mapped memory, 45 opcodes with
correct flags), measured in PyBoy CGB mode with verified double
speed:

| 6502 loop | Instructions/s | T-cycles/instruction |
|---|---:|---:|
| Representative (game-calibrated mix) | 79,492 | 105.5 |
| Tight INX/BNE | 77,723 | 107.9 |

Real time demands ~511 thousand instructions/s. The interpreter
delivers **15.5% of the NES CPU, core only** — without
PPU/APU/mapper/interrupts. It is **6.4× short**; dispatch alone
(60 T) already blows the 16.4 T budget. No micro-optimization
closes that. Conclusion: the semantic machine lives on the PC and
the GBC receives native code, as Gabriel defined. The interpreter
survives at most as a rare safety net for an unresolved indirect
jump.

## Measurement method (fixed load)

Frames/s numbers are only comparable under the same method: PyBoy
in CGB mode, runtime logic-frame counter; **gameplay = time to run
600 logic frames from Start**; title in a window after stabilizing.
Scene windows and Start phase change the number — when a report
declares another method, it says which. The GBC machine's cost-model
estimate is not a measurement: it aims at what to optimize; what
promises is the emulator and the hardware.

## Measured evolution (gameplay, fixed load)

| Version | Gameplay | Note |
|---|---:|---|
| 0.5.3 (opcode by opcode) | ~22/s | title ~62/s |
| 0.5.5 (opcode by opcode) | 32.3/s | graphics+sound+performance integrated |
| Stage 3 (lowered IR) | 44.9/s | +39% on the same load |
| Stage 4 (cost-guided) | 47.5/s | incremental window, NMI queue |
| Stage 5 integrated | 48.4/s | screen-rate audio tick costs work |
| Stage 6 (video/hardware) | **49.4/s** | title ~56/s; variant D 49.4/s; historical method |
| Stage 7 (performance) | **45.94/s** | reconstructed method; stage 6 in the same method: 44.74/s; title 59.73/s |
| Stage 8 (mappers) | **45.94/s** | same method, identical to stage 7 (780 GBC frames, same distribution); CNROM synthetic ~58.2/s switching CHR every 32 frames |
| Stage 9 (profiles/languages) | **45.94/s** | byte-identical ROM to stage 8 |
| Stage 10 (perfection) | **48.62/s** | 737 GBC frames, distribution {0: 157, 1: 569, 2: 3, 3: 7, 4: 1}, 21.3% repeated; block loop fusion + HUD band group cache |
| Stage 11 (perfection) | **61.05/s** | 587 GBC frames, distribution {0: 27, 1: 522, 2: 36, 3: 1, 4: 1}, 4.6% repeated; sprite-0 by equivalence, multi-block fusions, exact OAM, band deferred under backlog; sustained phase 130,204 T/frame |
| Stage 12 (legibility) | **60.84/s** | 589 GBC frames; HUD/logo reflow without squashing |
| Stage 13 (colors) | **60.95/s** | 588 GBC frames; viva-lcd palette, $2001 emphasis/grayscale |
| Stage 14 (network curriculum) | **60.95/s** | ROM byte-identical to stage 13 |
| Stage 15 (color/map, current state) | **60.43/s** | 593 GBC frames; scene-change attribute fixed, centered map, refined palette (ΔE 9.94→8.69); 36,000-frame soak without freezing |

Goal: 60.1/s — closed in this load in stage 11 (61.05/s, 4.6%
repeated screens, against 21.3% in stage 10 and 27.8% in stage 7).
frame in the reconstructed method (217/780 GBC frames without logic
advance), which feels like irregular fluidity. Stage 6's historical
number (49.4/s) and stage 7's (45.94/s) use different
methods/alignments; by the same reconstructed method, stage 6
measures 44.74/s. Fixed-step pacing (1 NMI/VBlank) was tested and
**rejected by measurement**: it did not improve the distribution
and sank the title. A long window (3,600 frames) runs slower than
the 600 load — declared in the reports, not hidden.

## Where the time goes

In stage 7, the internal simulator measured average work of
130,337 T/frame, below the 139,600 T budget, but elapsed time of
183,556 T/frame: 53,218 T/frame of waiting in cheap phases and NMI
queue saturation in the expensive ones. That is 319/600 intervals
above the GBC period of 140,448 T, excess of 31,484,868 T against
slack of 5,620,256 T; worst intervals of 3,710,124 T and 2,128,212
T in scene transitions with VRAM upload. The bottleneck is the
distribution, not the average: 60.1/s demands work within budget in
practically every frame, without transition stalls. Latch/copy-loop
fusions and cross-block allocation remain without enough closed
proof to enter. Aggressively spacing presentation preparation was
measured, worsened the long load and was reverted: in this project,
optimization without measurement does not enter.
