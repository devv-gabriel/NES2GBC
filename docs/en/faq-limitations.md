# FAQ and limitations

## What does nes2gbc generate: emulator or port?

Port. The semantic machines run on the PC, at compile time, and the
generated `.gbc` ROM is native SM83 code. A faithful emulator
inside the GBC was measured and ruled out: 15.5% of the NES CPU,
6.4× short (see [`performance.md`](performance.md)).

## Which games convert today?

Through the semantic path: **mapper 0 (NROM)**, 16 or 32 KiB PRG;
**mapper 2 (UxROM)**, 32–256 KiB PRG with CHR RAM; and **mapper 3
(CNROM)**, 16/32 KiB PRG with 16–64 KiB CHR ROM. UxROM/CNROM were
proven with our own synthetic ROMs (oracle × IR differential,
generated ROM in PyBoy, soak) — no commercial game for those
mappers has been converted yet, and a real game may exercise paths
the synthetic does not. Every game comes out with coverage declared
as a number; low coverage shows up as risk in `analisar`.

## What about MMC1/MMC3, the famous games?

MMC1 (mapper 1) is **partial**: oracle with serial register,
PRG/CHR modes and dynamic mirroring, discovery and IR proven by
differential with a synthetic ROM — but the MMC1 `.gbc` ROM is not
generated yet, and the request is refused with a clear error. MMC3
(scanline IRQ) has not started. Any list longer than "0, 2 and 3
generating; 1 in oracle/IR" is wrong. See the stage-8 report
(Portuguese only):
[`../maquina-semantica-etapa-8.md`](../maquina-semantica-etapa-8.md).

## Why isn't the screen identical to the NES's?

Geometry: 256×240 does not fit in 160×144 without losing something.
The current policy crops the scene, compresses the HUD/logo strip
by dropping empty columns and recomposes the title; declared losses
include cropped sky, cropped sides, logo with no space between
words and 64→40 sprites. The options (crop, squash, taller window,
camera) are the player's choice, with comparative captures — see
[`graphics-presentation.md`](graphics-presentation.md).

## Did fluidity close?

In the measured Antarctic Adventure load, yes: logic runs at
**60.43 frames/s** by the reproducible method (stage 15; 600 logic
frames in 593 GBC frames), above the NES's 60.1/s in this load.
Labeled history: 48.62/s in stage 10, 61.05/s in 11, 60.84/s in
12, 60.95/s in 13–14. That is not NES cycle accuracy: timing is
per frame/effect, sprite 0 is approximated and under backlog the
HUD may lag a few frames. Sound is decoupled from that clock and
runs at ~99% of the original tempo.

## Does the neural network decide the conversion?

No. The network proposes, the deterministic proof disposes: 13
fronts off by default, none changes the ROM without the proof
gate. Classifying is not materializing (the new fronts are
triage), the synthetic corpus does not transfer to real ROMs in
leave-one-ROM-out and `rotinas` on real traces is weak. Per-ROM
self-training and problem reporting are local, next to the
profile. See
[`neural-network-curriculum.md`](neural-network-curriculum.md).

## Is the sound identical to the NES's?

Converted channel by channel (pulses→CH1/CH2, triangle→wave CH3,
noise→CH4) with exact frequency and ~99% tempo. Envelope/length are
approximations; no DMC and no sweep — the reference game does not
use them, others may need them. See [`sound.md`](sound.md).

## Does it work on real hardware?

Proven on Gabriel's kiwi GBC CGB-001 with a GB Pro+ REV.H
flashcart: boot, title, menu, map, gameplay and sound at tempo,
with video from the device. Later videos caught HUD/score, wrong
colors and map problems outside the emulator; the stage 12–15
fixes await hardware retest — exact color, track holes and stage
progression only the device confirms. SameBoy/BGB have not been
tested yet. Do not update the
GB Pro+ firmware: on that model it is frozen and updating can kill
the cartridge.

## Do I need the original ROM?

Yes — the project ships no game ROM, and source packages are
audited to contain no ROM. To exercise the tool without a game,
`nes2gbc gerar-rom-teste teste.nes` generates a synthetic ROM (there
are `-uxrom`, `-cnrom` and `-mmc1` variants).

## What happens to code discovery doesn't reach?

An indirect jump resolved by the oracle trace enters the IR; what
was neither discovered nor executed in the script stops at the
dispatcher's **visible trap** — it never executes garbage silently.
Coverage and unresolved jumps are declared as numbers in the
analysis report.

## Cycle accuracy?

There is none. Timing is per frame/effect, sprite 0 is
approximated, interrupts between instructions. Mid-frame effects
(splits) are handled as target presentation policy, not as
cycle-by-cycle NES reproduction.

## Summarized limits

- Generating `.gbc`: mapper 0, 2/UxROM (CHR RAM only) and 3/CNROM,
  proven with synthetics; MMC1 oracle/IR only; no MMC3.
- Antarctic gameplay 60.43/s by the reproducible method (stage
  15), above the NES's 60.1/s in this load; no cycle accuracy.
- Declared geometric losses; 64→40 sprites, 10/line.
- Sound without DMC/sweep; envelope/length approximated.
- HUD/title/color/map fixed in the emulator, awaiting CGB-001
  retest; holes/progression pending; SameBoy/BGB not available in
  this environment.
- Neural network: classifying ≠ materializing; synthetic does not
  transfer to real ROMs; `rotinas` LORO weak; everything off by
  default and behind the proof gate.
- No version is declared 100% functional.
