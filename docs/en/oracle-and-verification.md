# Faithful oracle and verification

The project's rule: no correctness claim without measured evidence,
and no verification layer replacing another. Our own simulator is a
debugging aid, never proof.

## The oracle (NES semantic machine)

`crates/semantica/src/oraculo.rs`: complete 6502 CPU (151 opcodes,
exact flags, indirect `JMP` page bug), PPU with loopy v/t/x/w,
`$2007` buffer, palette/mirrors, OAM DMA 513/514, 262×341 timing,
sprite 0 hit by real pixel overlap, APU with length/envelope/frame
counter and IRQ, joypads. DMC registers only. Produces per-frame
truth and a complete trace.

An integration finding worth recording: phase order is base clock →
effects → extras/DMA. Without that, Antarctic Adventure's
`LDA $2002 / BPL` polling with NMI hangs. Fixed on both sides
(oracle and IR interpreter), with a regression test.

Oracle performance: 1,800 script frames in 2.60 s (~691 frames/s,
~11.5× real time) — headroom to run long scripts and state fuzzing
on the PC.

## External oracle validation (FCEUX)

Same deterministic script in headless FCEUX 2.6.5 (Xvfb + Lua),
header corrected to vertical mirroring in FCEUX:

- RAM sum differing by 1 over long stretches (FCEUX's initial RAM
  pattern against our zeroed one), PC in the same loop.
- Gameplay frame 300: **4 differing bytes out of 2,048**.
- NMIs in 1,800 title-only frames: FCEUX 1,795 × oracle 1,798.
- **Honest limit**: later frames diverge (hundreds of bytes at
  frame 600). Candidate causes not separated: initial RAM, sampling
  phase, fine timing. The oracle is **not** declared identical to
  FCEUX. Public test ROMs were not in the environment; the device
  is validated by our own synthetic tests plus this comparison.

## IR × oracle differential

IR interpreted by a separate CPU, compared frame by frame (whole
`QuadroReferencia`: RAM, OAM, palette, VRAM hash, effects, APU
writes):

- Script with Start and gameplay: **1,800 frames, 0 divergences**.
- Title-only script: **1,800 frames, 0 divergences**.
- Stage-7 long differential: **32,400 frames, 0 divergences**
  across six scripts (no input, idle/varied gameplay, SELECT once
  and twice, menu/gameplay exploration). Union of 3,328 executed
  addresses, 100.0% lifted; scene values RAM `$00` from `$00` to
  `$05`, 117 transitions. Not proven as a labeled scene: LEVEL
  1/2/3 individually, advanced stages, stage end, Game Over, pause.

It proves CPU + lifting. The shared device model is not proven here
(see external validation above).

## ROM × oracle differential

Generated ROM running in PyBoy (CGB mode) against the oracle, same
number of logic frames: at the title (frames 300/600) divergence of
8 out of 2,048 RAM bytes (counters/stack), identical OAM and
palette. In stage 7, script with Start/directions: 8 differing
bytes at frame 300, 325 at 600 and 149 at 900 (minima with ±5-frame
shift: 8, 320 and 91). Input scripts and late frames diverge by
phase/sampling, decoupled audio driver and virtual sprite 0 — the
same class already declared in the oracle validation.

## Suite and soak

- `cargo test --release --workspace`: **150/150** (stage 15; history: 137/137 in stage 14, 125/125 in stage 10, 121/121 at stage 9, 114/114 at stage 8; 109/109 at stage
  7), including exhaustive ADC/SBC/CMP flags (256×256×2 cases each)
  against independent formulas, discovery, lifting, GBC machine and
  semantic integration.
- Soak in PyBoy CGB: **36,000 GBC frames** (~10 emulated minutes)
  with Start and directions, without freezing or falling into the
  trap. A freeze can arrive a minute after gameplay starts — a
  short soak proves nothing.
- Audio proven by **capture** (samples and FFT against expected
  notes), never by register log alone. Silence in the capture means
  conversion not finished.

## Real hardware

The layer that rules: kiwi GBC CGB-001 + GB Pro+ REV.H flashcart,
with video recorded by Gabriel.

What the stage-5 video proved: flash write and boot, navigable
title and menu, map without black bar, continuous gameplay ~90 s
without freezing, music at tempo (~99%, 25.7 s loop identical to
the emulator). What it caught that the emulator did not show:
missing gameplay HUD and degraded title/menu — root cause found
(strip hysteresis reading the wrong variable; split phase different
on hardware) and fixed in stage 6, **awaiting retest on the
device**. Fine fluidity and 60 Hz flicker are not measurable in a
~30 fps compressed video; sound in phrases in the recording may be
a weak channel on hardware or the phone's gate — indistinguishable
from the video, declared.

SameBoy has not been tested yet. No stage declares 100% before the
hardware test when the change touches presentation, banks or
dispatch.
