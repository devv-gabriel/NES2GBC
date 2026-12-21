# Semantic intermediate (IR)

The IR is the system's central product: the game's meaning,
represented once on the PC, between the faithful NES machine and
the faithful GBC machine. Code:
`crates/semantica/src/ir_semantica.rs` (lifter and types) and
`crates/semantica/src/interpretador_ir.rs` (reference interpreter
for the differential). Names in pt-BR, like the whole project.

Not to be confused with the old IR in `crates/ir/` (opcode-by-opcode
era, with explicit flags and liveness), kept for the old translator
and its exhaustive tests.

## What the IR represents

- **Basic blocks** with typed successors: fall-through to the next,
  conditional branch, call (`JSR`) with contract, return (`RTS`),
  indirect jump with a set of known targets (static + resolved by
  the oracle trace).
- **Semantic operations** of the 6502's 56 mnemonics, with
  addressing mode, produced/consumed flags and classified memory
  region (RAM, PPU, APU, joypad, ROM, SRAM).
- **Effects typed by domain**, which is where the meaning lives:
  - video: PPU control/mask, scroll, VRAM address and writes (with
    the frame window in which they happen), palette, OAM DMA,
    pattern table, mirroring;
  - sound: APU writes classified by channel and register;
  - input: joypad reads;
  - time: NMI boundaries and per-frame budget.
- **Contracts** the lowerer can exploit with proof: for example,
  the reference game's sound driver was classified (tick with a
  single caller inside the NMI, atomic command, exclusive scratch,
  a single external reader) — that classification is what allowed
  decoupling the audio tick from logic in stage 5, and detection
  only turns on if every condition verifies in the IR.

`descrever()` produces a readable IR listing for human inspection;
the original prototype lifted Antarctic Adventure's entire NMI
routine (85 instructions → 39 nodes in 14 blocks) with a
2,570-case differential test and 0 divergences, before scaling to
the whole game.

## Lifting

The lifter combines:

1. **Static discovery** (`crates/descobrir/`): seeds at the
   RESET/NMI/IRQ vectors, following branches, calls and indexed
   jump tables — code reachable only through a pointer table is the
   classic loss that freezes the game later.
2. **Oracle trace**: a deterministic 1,800-frame script (title,
   Start, gameplay) run on the faithful machine; every executed
   address must be lifted, and indirect jumps gain the observed
   targets.
3. **Mirror canonicalization**: 16 KiB PRG mirrored at $8000/$C000
   (NROM-128) is canonicalized to a single address; executing
   outside PRG is a declared error, not silent behavior.

## Declared coverage (reference game)

- **4,180 instructions lifted in 1,401 blocks.**
- 8,503 of 16,384 PRG bytes are code (**51.90%**); the rest is
  data/table/CHR — classified, not ignored.
- Trace: **2,904/2,904 executed addresses lifted (100%)**.
- Indirect jumps not resolved statically: 3 — 2 resolved by the
  trace (34 targets) and 1 that did not execute in the script,
  declared.
- Targets outside the ROM: 0. Overlap conflicts: 1, declared.

Coverage is of the measured script, not of every possible game
input. A new game comes out with its own numbers; low coverage or
an unresolved jump shows up in the `analisar` command's report as
risk, before generating a ROM.

## IR interpreter and differential

`interpretador_ir.rs` is its own CPU, separate from the oracle's,
which executes the IR using only the bus/devices as hardware.
Comparing interpreted IR × oracle frame by frame proves CPU +
lifting (1,800 frames, 0 divergences on the gameplay script and on
the title-only one). The device model is shared between both sides
and is **not** proven by this differential — for it, external
validation against FCEUX applies, with the limit declared in
[`oracle-and-verification.md`](oracle-and-verification.md).

## From IR to GBC

The GBC machine consumes the IR answering cost/capacity per effect
and per block; the lowerer generates native SM83 with per-block
register allocation and effect-specific routines. See
[`semantic-machine-architecture.md`](semantic-machine-architecture.md).
Semantic optimizations only enter with proof: latch/copy-loop
fusions detected by the GBC machine remain unapplied proposals
while the proof does not close — declared, not guessed.
