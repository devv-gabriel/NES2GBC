# Semantic machine architecture

The central document of the current nes2gbc. The proposal is
Gabriel's (2026-12-19): two faithful semantic machines — NES and
GBC — running as **one single system on the PC**, talking to each
other, generating an intermediate and from it a native `.gbc` ROM.
No emulator inside the GBC (ruled out by measurement, see
[`performance.md`](performance.md)) and no code-by-code translation
(diagnosis in the Portuguese-only design document,
[`../maquina-semantica.md`](../maquina-semantica.md)).

```
.nes ROM
   │
   ▼
┌──────────────────────────────┐   effects, state, trace
│ NES semantic machine         │ ───────────────────────┐
│ (faithful oracle: CPU+PPU+APU)│                       ▼
└──────────────────────────────┘              ┌──────────────────┐
   ▲ questions of meaning                     │ semantic         │
   │                                          │ intermediate (IR)│
┌──────────────────────────────┐   T cost     └────────┬─────────┘
│ GBC semantic machine         │ ◄─────────────────────┘
│ (target capabilities)        │   rewrite where it doesn't fit
└──────────────────────────────┘
   │
   ▼  lowerer IR → SM83
native .gbc ROM (MBC5, double speed)
```

## 1. NES semantic machine (oracle)

`crates/semantica/src/oraculo.rs` (~2,300 lines, pure Rust, pt-BR).
It is a faithful executable model of the NES, with no real-time
limit:

- **Complete 6502 CPU**: 151 official opcodes, exact flags, the
  indirect `JMP` page bug, NMI/IRQ between instructions.
- **PPU**: loopy v/t/x/w registers, `$2007` read buffer, palette and
  mirrors, OAM DMA (513/514 cycles), 262×341 timing, VBlank/NMI,
  sprite 0 hit by real pixel overlap. Vertical mirroring forced
  only for the known Antarctic Adventure CRC32s, whose header says
  horizontal against the KONAMI-NROM-128 board — a checksum-scoped
  correction (today declared as game-profile data, see
  [`profiles.md`](profiles.md)); other games keep header behavior.
- **APU**: length counters, envelope, frame counter with IRQ,
  joypads. DMC registers only, declared.
- **Per-frame output** (`QuadroReferencia`): RAM, OAM, palette,
  VRAM hash, ordered typed effects, APU writes, registers and
  cycles — the reference truth for the differential.
- **Complete execution trace**, which guides code discovery
  (indirect jumps resolved by what actually executed).

Measured on Antarctic Adventure: a deterministic 1,800-frame script
(title, Start, gameplay with directions) in 2.60 s (**~691
frames/s**, ~11.5× real time), 17.3 million instructions, 2,904
distinct addresses executed. External validation against headless
FCEUX 2.6.5 and that comparison's limits in
[`oracle-and-verification.md`](oracle-and-verification.md).

## 2. Semantic intermediate (IR)

`crates/semantica/src/ir_semantica.rs`. It represents **meaning**,
not instruction form. Detailed format in
[`semantic-ir.md`](semantic-ir.md). In short:

- Basic blocks with typed successors (fall-through, branch, call,
  return, indirect jump with known targets).
- Semantic operations of the 56 mnemonics, with flags and effects
  classified by domain: video (`EscreverVRAM` with time window,
  `DefinirRolagem`, `TransferirOAM`, PPU mask/control), sound
  (`EscritaAPU`), input (`LerJoypad`), memory.
- Call contracts and per-frame time budget carried along, so the
  GBC machine can answer cost.
- Coverage declared as a number: on the reference game, 4,180
  instructions lifted in 1,401 blocks; 51.90% of PRG is code; 100%
  of addresses executed in the script were lifted; 1 indirect jump
  not executed in the script, declared.

## 3. GBC semantic machine (target)

`crates/semantica/src/maquina_gbc.rs`. A faithful catalog of the
target hardware's capabilities, each with T-cycle cost and limit:

- BG/Window, 40 sprites (10 per line), GDMA/HDMA, RGB555 palettes,
  VRAM/WRAM banks, MBC5, OAM DMA, sound channels CH1–CH4, double
  speed, explicit 4,560-dot VBlank deadline.
- Conversation API with the IR: `avaliar_efeito` answers
  fits/cost/rewrite (e.g. NES OAM DMA does not fit as is — 64
  sprites against 40 requires a cropping policy); `avaliar_bloco`
  detects fusible patterns (latch pair, copy loop);
  `custo_por_quadro` confronts the estimated work with the budget
  of ~139,600 T-cycles per NES frame.
- Where it does not fit, the IR is **rewritten before generating
  code** — the loss becomes an explicit policy, not a defect
  discovered on the device.

The cost model is conservative (it overestimated the measured by
~50% in stage 3; recalibrated in later stages) and serves to aim at
where it hurts, not to promise frames/s. What promises is
measurement in the emulator and on hardware.

## 4. Lowerer IR → SM83

`crates/gerar/src/rebaixar.rs`. Generates the game's code from the
IR (no longer from the opcode-by-opcode translator):

- Per-block register allocation: resident 6502 state (A/X/Y/P in
  B/C/D/E), lazy N/Z flags inside the block only where exactness is
  proven — at an observable point, the state is exact.
- NMI boundaries only at loop heads and indirect jumps; capped NMI
  queue; presentation only in VBlank.
- **Effect-specific generated routines** (PPU control/mask/scroll/
  address and VRAM/OAM/DMA/APU/joypad writes) calling the
  materialization bodies directly — the generic shim that
  interpreted PPU registers at runtime on the main path is dead.
  The generic net survived only for dynamic access (137 of 4,180
  nodes on the reference game, including the indexed sound driver
  `STA $4000,X`, declared).
- Multi-bank MBC5 layout, double-speed boot, GBC-only header ($C0)
  with verified checksums.
- Generated code smaller than the old path's: 64,002 bytes/5 banks
  against 76,822/11 in 0.5.5 (stage 3).

The presentation runtime (VBlank ISR, Window strip, sound) lives in
`crates/gerar/src/runtime.rs` and is described in
[`graphics-presentation.md`](graphics-presentation.md) and
[`sound.md`](sound.md).

## 5. Continuous verification

Four layers, none replacing another:

1. **IR × oracle differential** frame by frame (1,800 frames, 0
   divergences on the reference script).
2. **Workspace suite** (150 tests at stage 15; 114 at stage 8): exhaustive ADC/SBC/CMP
   flags, discovery, lifting, GBC machine, integration.
3. **Faithful external emulator** (PyBoy CGB mode): title, Start,
   gameplay, HUD, captured sound, 36,000-frame soak, fixed-load
   performance.
4. **Real hardware** (CGB-001 + GB Pro+ REV.H): video from the
   device — it has already proven boot/gameplay/sound and caught
   defects the emulator did not show (missing HUD, degraded title;
   stage 6).

Details and limits of each layer in
[`oracle-and-verification.md`](oracle-and-verification.md).

## 6. What was reused from the opcode-by-opcode era

Code discovery and the opcode table, SM83 assembler and bank
layout, proven conversions (palette, tiles, attributes, OAM
format, APU→channels with audio validation), knowledge of the
reference game (mirroring, real APU use, HUD/logo), GUI/CLI and
suite. Dead as the main path: instruction-by-instruction
translation (`crates/gerar/src/traduzir.rs`, kept for comparison)
and the generic register runtime.

## 7. Architecture risks and limits

- Code discovery is undecidable in general: coverage is a number
  declared per game, and a jump to undiscovered code stops at the
  visible trap.
- 256×240→160×144 geometry has no magic solution; the loss is an
  explicit policy chosen with comparative captures.
- 64→40 sprites, fine timing (splits, mapper IRQ) and the speed
  ceiling of lowered code are real limits, measured at each stage —
  today Antarctic gameplay is at 48.62/s by the reconstructed
  method against the NES's 60.1/s.
- Mappers generating `.gbc` (since stage 8, current state stage 15): 0/NROM, 2/UxROM (CHR RAM
  only) and 3/CNROM, proven with synthetic ROMs; IR identity is per
  physical bank. MMC1 has oracle/discovery/IR proven, without
  lowering yet; MMC3 is a declared future stage.
