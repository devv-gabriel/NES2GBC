# Stage 12 — legibility and automatic resizing

Stage 12 replaces the 256→160 HUD/logo strip compression with
**reflow of indivisible fields**: presentation is detected on the PC
from oracle samples (screen-space stability, scroll contrast,
in-place changing fields, glyph shape, ASCII/consecutive font,
sprite-0 hit and scroll writes), classified as **proven / probable
/ refused**, and rebuilt on the GBC Window with whole 8×8 tiles,
breathing room between fields and reading order preserved.
Automatic without proof falls back to the compressed strip,
declared; required mode without proof refuses with a reason. The
conversion report declares detection, fields, destinations,
presentation differential and the origin of every decision.

In Antarctic Adventure: `1P-000000` and `HI-000000` separated,
countable zeros, readable `STAGE-01`/`TIME`, complete `REST` with
`km` restored by a repositioned sprite (the exact color existed in
no BG palette), complete `SPEED` with separated bars matching the
oracle count, title `Antarctic`/`Adventure` on two lines without
merging, and the whole menu. Map `SOUTHPOLE` stays small on the
LCD: it was already a whole tile, transplanting it does not enlarge
it — a declared limit, not a hidden defect.

## Measured numbers

- Gameplay: **60.84 logic frames/s** (600 logic frames in 589 GBC
  frames, PyBoy CGB, same method as stage 11; stage 11: 587 =
  61.05/s). Above the 60.1/s target, without regressing beyond a
  few frames of noise.
- `apresentacao.hud = faixa-comprimida` on Antarctic reproduces the
  stage-11 ROM **byte-identical** (SHA-256
  `a1c9d2702523ca71f973c2092169d4a17f7646161be0fbd03698f6e85e9acbcd`).
- Detection on Antarctic: proven HUD (lines 3–4, 100% coverage),
  proven logo (lines 10–11, 100% coverage); field-by-field
  presentation differential with 0 divergences on the samples.
- Synthetic UxROM (CHR RAM, PRG switching) and CNROM (font per CHR
  bank) with their own HUD/counter: proven HUD and presentation
  differential 0 on both — genericity beyond Antarctic.
- Counter without backlog delay: a direct path copies only the
  counter-line fields to the destination map; update target within
  2 VBlanks.

## Holes and progression

Track holes are blue background tiles in the oracle and appear in
the emulator; the hardware report (holes not showing / stage not
continuing) is treated as a named defect: with a readable HUD,
counter without delay and window not delayed by strip budget, the
CGB-001 retest must confirm holes visible in time, completing
stage 1 and seeing stage 2 start. In the oracle, completing REST=0
leads to the map and STAGE-02; the long logic differential does not
complete the stage, so the transition was not proven by it. **Not
100% until hardware confirms.**

## Neural network

Pattern classifier (HUD/counter, logo, hole/obstacle, stage
transition, split, sound/latency, negative) trained on a PC-generated
corpus, held out by variation family: **100.0%** accuracy on 980
held-out examples against **98.0%** for the deterministic rule
(3,920 training, 60 epochs). Measured speed/conversion-time gain:
**zero** — the network only classifies/orders on the PC, the ROM
does not change because of it and training costs time. Real defects
located/fixed by the network in this stage: **0**; HUD, holes and
progression were found by video/oracle and proven by differential.
Hard rule kept: network proposes, differential proof disposes. Off
by default (`desempenho.rede_neural = nao`).

## GUI

Qt refinement without losing lightness: presentation options group
(HUD automatic/reflow/compressed/off building `--ajuste`),
indeterminate progress bar while the core runs, readable conversion
summary (profile, decisions, limits, frames/s from the report),
icon/identity drawn in code, shortcuts (Ctrl+O, F5, Ctrl+Enter,
Ctrl+S), focus/tab order/accessible names and system-following theme
(Qt palette). pt/en/es texts checked programmatically by
`ferramentas/conferir-textos-gui.py` (83/83 fields in all three
languages). Building on Gabriel's Windows (Qt 6.12.1 MinGW, GUI
closed) remains a pending confirmation.

## Honest limits

Bottom HUD, full-screen text, sprite-only score, compact/own font
and MMC1 generating `.gbc` still have no materialization (they
refuse or fall back declared, per mode). One Window only.
SameBoy/BGB and the real CGB-001 are the pending final proof.
