# Neural network: curriculum and coverage matrix (stage 14)

Honest answer to "does it know all that?": **no**. Until stage 13
the network was narrow — equivalence ordering (stage 10, measured
zero gain), pattern classifier (stage 12) and color (stage 13).
Stage 14 adds a training program following Gabriel's curriculum, in
measurable fronts. Below: what the network knows with measurement,
what is deterministic (and should stay so), and what is missing.

Hard rule in every front: **the network proposes, the deterministic
proof disposes**. Below the confidence threshold (0.60) it falls
back to the deterministic rule; where the doubt is about execution,
the fallback is the reserve interpreter. Without the verification
loop the network hallucinates plausible instructions — verification
is part of the curriculum, not an accessory.

## Fronts trained in stage 14 (measured)

Deterministic synthetic corpus generated on the PC (feature
prototypes with noise and per-family shift), held-out by family
never seen in training, 50 epochs. Command: `nes2gbc rede`.

| Front (profile key) | Classes | Train | Held-out | Network | Rule |
|---|---|---:|---:|---:|---:|
| `rede.codigo_dado` | code, pointer table, text, graphics, music, level data, compressed | 3,920 | 980 | 97.1% | 68.1% |
| `rede.saltos` | direct table, split lo/hi, RTS trick, RAM code, self-modifying, none | 3,360 | 840 | 95.0% | 55.5% |
| `rede.flags` | none, NZ, NZC, V, NZV, all (liveness) | 3,360 | 840 | 97.5% | 64.5% |
| `rede.hram` | HRAM, warm WRAM, cold WRAM | 1,680 | 420 | 99.0% | 84.5% |
| `rede.rotinas` | PPU upload, controller, sound driver, decompressor, game logic, VBlank wait | 3,360 | 840 | 99.0% | 73.1% |
| `rede.camera_hud` | follow camera, HUD Window, crop, single screen, raster split | 2,800 | 700 | 98.0% | 74.9% |
| `rede.audio` | pulses, triangle, noise, DMC, full driver, no sound | 3,360 | 840 | 97.0% | 67.6% |

Coverage above the confidence threshold: 98.6–99.9% of held-out,
with precision on accepted at or above the overall precision.

**Declared limit:** synthetic-corpus precision proves each front
learns the feature structure; it does not prove accuracy on an
arbitrary commercial ROM. That needs a corpus of labeled real
traces (executed PC = code, read = data), the next phase. Hence
every front ships **off** in the profile (`rede.<front> = nao`);
enabling is the user's decision, and no proposal enters a ROM
without the proof gate.

Earlier fronts, also measured: patterns (stage 12) 100.0% on 980
held-out vs 98.0% rule; color (stage 13) ΔE 5.53 vs 6.99
deterministic on 615 held-out, −11% table error behind the gate,
off by default; equivalence ordering (stage 10) measured zero gain,
off.

## Curriculum matrix (0–12)

Legend: **network** = learned with measurement; **deterministic** =
rule/proof in code, correct that way; **missing** = not done.

0. **Input** (iNES/NES 2.0, mapper, mirroring, battery, trainer,
   region, CHR-ROM/RAM, vectors): deterministic (`ines` crate).
   Runtime CHR-RAM: partial deterministic (UxROM proven).
1. **Binary analysis**: network (`codigo_dado`, `saltos`,
   `rotinas`) over features; deterministic discovery from oracle
   traces remains the truth for executed code. Missing: labeled
   real-trace corpus, jump-target prediction validated vs trace.
2. **CPU 6502→SM83**: deterministic (151 opcodes, flags, inverted
   carry, addressing, stack, JMP($xxFF) bug, cycles). Network: flag
   liveness (`flags`). Missing: illegal opcodes in the lowerer,
   learned superoptimization verified by equivalence.
3. **Valid SM83**: deterministic (opcode table checked; the 11
   undefined are never generated). Not a network task.
4. **Memory/mappers**: deterministic (NROM/UxROM/CNROM generate;
   MMC1 partial, no `.gbc`; MMC3/AxROM missing). Network: hot
   variables for HRAM (`hram`). Missing: learned trampolines, 8 KB
   remapping (MMC3), mid-frame CHR via HDMA proven.
5. **PPU**: deterministic (loopy v/t/x/w, toggle, buffered reads,
   mirroring, OAM, sprite-0, PPUMASK emphasis/grayscale since
   stage 13, 341×262 timing). Missing: faithful sprite-overflow
   bug, odd-frame dot skip proven.
6. **GBC video**: deterministic (planar→interleaved tiles, per-tile
   attributes, Window, DMA/HDMA, VBlank budget). Network:
   camera/HUD (`camera_hud`) and color (stage 13). Missing: learned
   sprite priority/crop/flicker, PPU write queue with learned cost.
7. **Viewport/gameplay**: partial deterministic (HUD Window with
   proven reflow, declared crop). Network: camera/HUD/crop
   decision. Missing: materialized follow camera (locate position
   variable), single-screen redraw, PAL.
8. **Audio**: deterministic (channels, period formulas,
   envelope/length, decoupled tick). Network: driver/channel
   identification (`audio`). Missing: approximated DMC, faithful
   sweep, driver score extraction.
9. **IO/interrupts/time**: deterministic ($4016→$FF00, NMI→VBlank,
   polling, double speed). Missing: mapper IRQ→STAT proven (needs
   MMC3), HALT+interrupt as general equivalence, exact-timing
   dependency detection.
10. **GBC cartridge**: deterministic (header, MBC5, checksums).
    Missing: materialized battery SRAM, general trampolines.
11. **Special cases**: almost all missing (expansion audio
    VRC6/VRC7/N163/Sunsoft 5B/MMC5/FDS, PAL, open bus, DMC DMA,
    $2002 race, mid-frame effects) — declared, refused or
    approximated with a reason, never silent.
12. **Training/verification**: network with per-family held-out,
    calibrated confidence with threshold and fallback, deterministic
    proof gate, 32,400-frame long differential. Missing: real
    divergence counterexamples automatically becoming data,
    equivalence→cycles→size reward in a closed loop, mass-generated
    6502↔SM83 pairs validated by differential emulation.

## Enabling a front

In the `.perfil` file or via `--ajuste`:

```text
rede.codigo_dado = sim
rede.saltos = sim
```

The conversion report declares each front and its origin. Enabling
does not change the Antarctic Adventure ROM today: fronts propose
to the analysis; proof still decides.

## Stage 15: real traces, new fronts, closed loop, self-training, problem reports

### Real trace corpus (leave-one-ROM-out)

Command: `nes2gbc rede trace <rom.nes> [--quadros N]` (default 1800).
The oracle runs the user's ROM + 6 own synthetic ROMs (mappers
0/1/2/3); labels come from observation: executed PC = code,
non-executed block = data (subclass by declared heuristic; `musica`
has no reliable label), observed jump targets, routine role by
dominant effect, scroll/APU per 30-frame window, static flag
liveness over executed instructions, HRAM by static reference
weighted by execution (the trace does not record RAM accesses —
declared proxy). Held-out = the whole ROM out of training. No ROM
is ever packaged; the corpus is generated locally.

Measured with Antarctic Adventure (translation, CRC `36024195`,
1800 frames, 17,291,643 instructions, 2,709 examples) + synthetics:

| Front | Held-out total | Trace | Stage-14 synthetic | Mixed | Antarctic held out (trace/rule) |
|---|---:|---:|---:|---:|---|
| `codigo_dado` | 9,670 | 97.5% | 0.0% | 96.9% | 54.7% / 51.3% |
| `saltos` | 262 | 99.2% | 0.0% | 99.2% | 99.2% / 0.0% |
| `flags` | 2,203 | 69.0% | 5.4% | 71.8% | 69.1% / 4.5% |
| `hram` | 176 | 72.2% | 47.2% | 56.8% | 72.2% / 33.5% |
| `rotinas` | 145 | 5.5% | 21.4% | 7.6% | 5.5% / 62.8% |
| `camera_hud` | 420 | 100.0% | 58.1% | 85.7% | 100.0% / 0.0% |
| `audio` | 420 | 95.5% | 0.0% | 95.5% | 68.3% / 93.3% |

Honest reading: (1) the stage-14 synthetic corpus does **not**
transfer to real features (≈0% on several fronts); (2) trace
transfers well on jumps/camera/audio/code for synthetics, but
Antarctic held out is much harder (code 54.7%); (3) `rotinas` LORO
is weak because training only has ~34 synthetic routines — more
real ROMs are needed (only the user can provide them, locally);
(4) mixing synthetic almost never helps. Hence per-ROM
self-training below: inside the ROM itself the numbers differ.

### Per-ROM self-training next to the profile (GUI)

Exact contract (accepts `--idioma en|es`; parseable output):

```text
nes2gbc rede treinar <rom.nes> [--perfil <file.perfil>] [--quadros N]
nes2gbc rede estado <rom.nes> [--perfil <file.perfil>]
nes2gbc rede exportar <rom.nes> <output.perfil>
nes2gbc rede importar <rom.nes> <input.perfil>
nes2gbc rede frente <rom.nes> <front> sim|nao [--perfil ...]
```

Per-front output: `rede.<front>: precisao X% (regra Y%) confianca
Z% exemplos N contraexemplos M ligada=sim|nao`. Versioned local
state (v1) in the companion `<profile>.rede` or, without
`--perfil`, `<rom>.perfil.rede` next to the ROM: ROM CRC, rounds,
per-front precision/rule/confidence/examples/counterexamples/
weights (reversible opaque text) and problem reports. Each
`rede treinar` is an incremental round (the GUI calls it after
generating): it retrains on that ROM's trace corpus (internal
held-out bucket), accumulates counterexamples (held-out errors +
open reports for the front) and reuses the state next time. Export
writes `<output>.perfil` + `<output>.perfil.rede`; import validates
CRC/version and refuses another ROM's state. Training is 100%
local; the deterministic proof gate stays mandatory. **If precision
falls below the deterministic rule, the front turns off, falls back
to deterministic and the output declares it**
(`precisao caiu abaixo da regra deterministica; voltou ao
deterministico (fallback)`).

Measured on Antarctic (round 1, internal held-out): `codigo_dado`
76.1% (rule 44.6%), `saltos` 100.0%, `flags` 54.4% (4.2%), `hram`
94.3% (25.7%), `rotinas` 82.8% (72.4%), `camera_hud` 100.0%,
`audio` 100.0% (91.7%).

### New fronts (classification ≠ materialization)

13 profile fronts (`rede.<front>=sim|nao`, all off by default;
enabling a new front never refuses conversion). Measured held-out
(`nes2gbc rede`, PC-generated corpus; `ilegais` uses the real space
of the 105 illegal opcodes, held-out by high nibble):

| Front | Held-out | Network | Rule | Still missing (materialization) |
|---|---:|---:|---:|---|
| `rede.ilegais` | 1,209 | 71.1% | 8.3% | Oracle/lowering do not execute illegals; the deterministic table is the truth — network is triage only |
| `rede.mapper_irq` | 700 | 99.1% | 80.3% | MMC3/AxROM do not exist in oracle/generator; IRQ→STAT unproven |
| `rede.camera_jogador` | 700 | 98.9% | 77.4% | Locating the player-position variable and materializing camera on GBC |
| `rede.audio_detalhe` | 700 | 100.0% | 82.1% | Approximate DMC, faithful sweep, score extraction in runtime |
| `rede.sram_bateria` | 560 | 99.5% | 76.8% | Materialized battery SRAM (MBC5+RAM+battery, persistent save) |
| `rede.especiais` | 700 | 99.6% | 79.6% | Expansion chips, PAL timing, open bus in the oracle |

### Closed loop divergence → counterexample

`crates/rede_neural/src/laco.rs`: a differential/gate divergence
becomes a weighted labeled counterexample, retrains and re-measures
precision on counterexamples and an untouched held-out, calibration
error (ECE) and fallback fraction. Declared lexicographic reward:
**equivalence > cycles > size**. Below the 0.60 threshold the
decision falls back to the deterministic rule. A test with injected
synthetic divergence proves the loop learns without collapsing the
held-out; the loop does not prove equivalence — the differential does.

### Report a problem in this ROM

```text
nes2gbc relato registrar <rom.nes> --categoria <key> --descricao <text> [--momento <text>] [--anexo <file>] [--perfil ...]
nes2gbc relato listar <rom.nes> [--perfil ...]
nes2gbc relato estado <rom.nes> <id> relatado|corrigido|aguardando_reteste|confirmado|persiste [--perfil ...]
```

Categories: `cor|mapa|hud_contador|grafico_buracos|som|lentidao|
controle|progressao|travou`. Listing prints one line per problem:
`problema.<category>: estado=relatado|corrigido|aguardando_reteste
<detail>`. Reports persist in the ROM state (CRC), exportable with
the trained profile; an existing attachment is copied to
`<state>.anexos/`. A report becomes a counterexample/priority for
the matching front (`som`→`audio`, `hud_contador`→`camera_hud`,
`progressao`/`travou`→`saltos`, `lentidao`→`hram`,
`controle`→`rotinas`, `grafico_buracos`→`codigo_dado`,
`mapa`→`camera_jogador`; `cor` is presentation, outside the 13
fronts) and the next conversion report lists known problems not
yet confirmed.
