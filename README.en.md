# nes2gbc

[Português](README.md) | [English](README.en.md) | [Español](README.es.md)

A static NES-to-Game Boy Color recompiler: it reads the user's own
`.nes` ROM and produces a `.gbc` ROM (MBC5, GBC-only) with native
SM83 code — a **port** of the game, not an emulator running inside
the GBC.

The main interface is the **Qt 6 GUI** (`.nes` in, `.gbc` out); the
CLI does the same from the terminal. The core is pure Rust, with no
external dependencies, and names and comments in Brazilian
Portuguese (pt-BR). The project ships no game ROM.

Portuguese is the project's main language; this translation carries
the same measured state and the same declared limits — nothing here
promises more than the Portuguese original.

## The idea: semantic machines

The current architecture is Gabriel's proposal (2026-12-19), after
opcode-by-opcode translation (versions 0.1–0.5.5) proved to be the
wrong path — patched graphics, out-of-sync sound, strange fluidity:

> Create a semantic NES machine (a kind of very faithful emulator)
> and a semantic GBC machine (very faithful to the hardware). The
> machines run on a PC, talk to each other, but are one single
> thing: they generate the intermediate and then generate another
> GBC ROM.

```
.nes ROM ──► NES semantic machine (faithful oracle, on the PC)
                    │  meaning: blocks, video/sound/input effects
                    ▼
             semantic intermediate (IR)
                    ▲  cost and capacity, in T-cycles
                    │
             GBC semantic machine (faithful target, on the PC)
                    │
                    ▼
             native .gbc ROM (SM83, MBC5, double speed)
```

- The **NES machine** runs the game faithfully on the PC, with no
  real-time limit (~691 frames/s on the reference game), produces
  the frame-by-frame reference truth and lifts the code into the IR.
- The **intermediate** represents meaning, not form: blocks with
  typed successors and classified effects (`EscreverVRAM`,
  `TransferirOAM`, `EscritaAPU`, `LerJoypad`…), with a per-frame
  time budget.
- The **GBC machine** answers what each effect costs on the target
  hardware and what fits (BG/Window, 40 sprites, HDMA, palettes,
  sound channels); where it does not fit, the IR is rewritten
  before code generation.
- The **lowerer** turns the IR into native SM83, with per-block
  register allocation and effect-specific generated routines — no
  generic shim interpreting PPU registers at runtime on the main
  path.
- Continuous **differential verification**: oracle × interpreted IR
  × ROM in an external emulator × real hardware.

Why not an emulator inside the GBC? It was measured: a well-optimized
6502 interpreter in SM83 delivers **15.5% of the NES CPU** (6.4×
short) for the core alone, without video or sound. The budget is
~4.69 GBC T-cycles per NES cycle. Details in
[`docs/en/performance.md`](docs/en/performance.md).

## Current measured state

Reference game: **Antarctic Adventure** (mapper 0/NROM, 16 KiB PRG,
8 KiB CHR), in Gabriel's copy. State: **stage 15** of the semantic
machine, version **0.6.0** (single source in `[workspace.package]`
of `Cargo.toml`; GUI, core and the About tab share it): color/map
fixed (scene-change attributes are no longer lost, centered map,
viva-lcd palette refined by the perceptual optimum, mean ΔE
9.94→8.69 over the 64 colors), neural network with real traces
(leave-one-ROM-out), 13 fronts, closed divergence→counterexample
loop, per-ROM self-training next to the profile and problem
reporting in the GUI — see
[`docs/en/neural-network-curriculum.md`](docs/en/neural-network-curriculum.md)
and [`docs/en/semantic-machine-stage-15.md`](docs/en/semantic-machine-stage-15.md).
Awaiting color/map/holes/stage-progression retest on the CGB-001.
It is not 100% — the numbers:

| Measurement | Value | Method |
|---|---|---|
| Title | 59.73 logic frames/s | PyBoy CGB, reconstructed stage-7 method: window 300→360 |
| Gameplay | **60.43 logic frames/s** | PyBoy CGB, reproducible method: 600 logic frames in 593 GBC frames (stage 13: 588 = 60.95/s in the same method; the color/map fix costs 5 frames and stays above the NES's 60.1/s) |
| Sound | ~99% of the original tempo | tick decoupled from logic; 25.7 s loop identical on hardware |
| Test suite | 150/150 tests | `cargo test --release --workspace` |
| Soak | 36,000 GBC frames with and without input, logic advancing to the end and Start recovering | PyBoy CGB, ~10 emulated minutes |
| IR coverage | 4,180 instructions in 1,401 blocks; 100% of the 3,328 addresses executed in the long differential | oracle + joined trace |
| IR × oracle differential | **32,400 frames, 0 divergences** | six scripts, full frame by frame |

Historical gameplay evolution: 32.3/s (0.5.5, opcode by opcode) →
44.9 (stage 3) → 47.5 (stage 4) → 48.4 (stage 5 integrated) → 49.4
(stage 6, historical method). In stage 7 the reconstructed script
measured stage 6 at 44.74/s and stage 7 at 45.94/s; the methods
differ and the numbers are not directly comparable. In stage 8,
Antarctic revalidated identically (780 GBC frames, 45.94/s, same
distribution). In stage 10 gameplay rose to 737 GBC frames
(48.62/s, distribution {0: 157, 1: 569, 2: 3, 3: 7, 4: 1}) and in
stage 11 to 587 GBC frames (**61.05/s**, distribution
{0: 27, 1: 522, 2: 36, 3: 1, 4: 1}, 4.6% repeated), above the
NES's 60.1/s in this load; the sustained expensive phase fell to
130,204 T/frame, below the 139,600 T budget. In stage 12 gameplay
measured 60.84/s, in 13 60.95/s, in 14 the ROM came out
byte-identical to stage 13's and in 15, with color/map fixed,
60.43/s (593 GBC frames) — labeled history; the current state is
the table above. Details in the stage reports
(Portuguese only):
[`docs/maquina-semantica-etapa-7.md`](docs/maquina-semantica-etapa-7.md)
and [`docs/maquina-semantica-etapa-8.md`](docs/maquina-semantica-etapa-8.md).

### Real hardware

Tested by Gabriel on a **kiwi Game Boy Color (CGB-001)** with a
**GB Pro+ REV.H** flashcart (microSD, MBC5), with video recorded
from the device (stage 5): the ROM writes to the cartridge flash,
boots, the title opens, the menu navigates, the map has no black
bar, gameplay runs continuously for ~90 s without freezing, music
at the right tempo. The video also proved two defects the emulator
did not show — missing gameplay HUD ("not scoring points") and a
degraded title/menu — fixed in stage 6 and **awaiting retest on
hardware** to close. SameBoy has not been tested yet.

## Honest scope

- **Today, generating `.gbc` through the semantic path**: mapper 0
  (NROM, 16/32 KiB PRG), mapper 2 (UxROM, 32–256 KiB PRG, CHR RAM
  only) and mapper 3 (CNROM, 16/32 KiB PRG, 16–64 KiB CHR ROM).
  UxROM/CNROM were proven with our own synthetic ROMs (differential,
  PyBoy, soak) — no commercial game for those mappers has been
  converted yet.
- **Mapper 1 (MMC1)**: oracle, discovery and IR proven with a
  synthetic ROM; the MMC1 `.gbc` ROM **is not generated yet** and
  the request is refused with a clear error. MMC3 (scanline IRQ) is
  a future stage. Do not believe any longer list than this.
- Every game comes out with **coverage declared as a number**
  (lifted instructions, indirect jumps resolved by trace, what was
  left out). Code discovery is undecidable in general: "any ROM,
  perfect" is not a promise of this project.
- The 256×240 → 160×144 geometry loses information by definition.
  Cropping, strip compression and HUD on the Window layer are
  policies with declared losses — see
  [`docs/en/graphics-presentation.md`](docs/en/graphics-presentation.md).

## Building

### Windows (Gabriel's machine: Qt 6.12.1 MinGW in `C:\Qt`)

Close the GUI before rebuilding — a running executable locks the
`dist\` folder and the copy fails. In the project folder, plain
PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64
.\dist\nes2gbc-gui.exe
```

The script looks for cargo/rustc (MSVC host, via rustup), Qt, CMake
and Ninja (in Qt and Visual Studio before PATH), tests and builds
the core, builds the GUI, copies both to `dist\` and stops
immediately on any failure — it never publishes a stale executable
thinking it succeeded. Without `-QtPrefixo`, it looks for the newest
Qt in `C:\Qt` (accepts `msvc2022_64` and `mingw_64`). Requirements:
stable Rust with MSVC host, Qt 6 (Widgets), CMake 3.21+, C++17.

### Linux

```bash
./ferramentas/compilar-tudo.sh                    # system Qt
./ferramentas/compilar-tudo.sh ~/Qt/6.5.3/gcc_64  # Qt outside the system
./dist/nes2gbc-gui
```

Requirements: stable Rust, Qt 6 (Widgets), CMake 3.21+, C++17; on
Debian/Ubuntu also `libgl1-mesa-dev` and `libxkbcommon-dev`. The
Rust core has no external dependencies: `cargo build` needs no
network.

## Using

### Qt 6 GUI

Pick the `.nes` (button or drag and drop), check where the `.gbc`
will come out and click **Generate .gbc ROM**. **Analyze** shows the
discovery and coverage report before generating; there is also a
synthetic test ROM and a savable report. There is a **configuration
profile** selector (automatic, generic, per mapper, known game or
`.perfil` file — see [`docs/en/profiles.md`](docs/en/profiles.md))
and a pt/en/es language selector. In stage 15 the GUI gained the
**neural network for this ROM** panel (13 fronts with
precision/rule/confidence, train, export/import the trained
profile), the **Report a problem in this ROM** button (9
categories, list with reported/fixed/awaiting-retest/confirmed/
persists states), **About** (version, developer, e-mail,
repository, license and code origin) and a built-in **Manual** in
the three languages. The GUI calls the Rust core sitting next to it
in `dist\` and checks that its version matches its own.

### Command line

Command names and options are in Portuguese, as is the code:

```bash
cargo test
cargo build --release
./target/release/nes2gbc analisar jogo.nes --detalhes
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica
./target/release/nes2gbc perfil jogo.nes
./target/release/nes2gbc perfil exportar jogo.nes jogo.perfil
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --perfil jogo.perfil --ajuste espelhamento=vertical
./target/release/nes2gbc explicar jogo.nes '$C000'
./target/release/nes2gbc gerar-rom-teste teste.nes
./target/release/nes2gbc gerar-rom-teste-uxrom uxrom.nes
./target/release/nes2gbc gerar-rom-teste-cnrom cnrom.nes
./target/release/nes2gbc gerar-rom-teste-mmc1 mmc1.nes
./target/release/nes2gbc rede treinar jogo.nes
./target/release/nes2gbc rede estado jogo.nes
./target/release/nes2gbc rede exportar jogo.nes jogo-treinado.perfil
./target/release/nes2gbc relato registrar jogo.nes --categoria cor --descricao "cores incorretas"
./target/release/nes2gbc relato listar jogo.nes
./target/release/nes2gbc versao
```

- `analisar` (analyze) — iNES/NES 2.0 parser, code discovery,
  coverage and risk verdict (unresolved indirect jumps show up).
- `construir --semantica` (build --semantic) — the current path: the
  oracle runs the script, lifts to the IR and lowers to native
  SM83. Without `--semantica`, it uses the old opcode-by-opcode
  translator (0.5.5), mapper 0 only, kept for comparison.
  `--sobrescrever` allows replacing the existing output. The GUI
  already calls the semantic path.
- `perfil` (profile) — shows the ROM's detected/resolved
  configuration profile (layers: default → mapper → game by CRC32 →
  chosen → `--ajuste`), with the origin of each decision;
  `perfil exportar` writes the resolved profile as an editable
  `.perfil` file. Full format in
  [`docs/en/profiles.md`](docs/en/profiles.md).
- `rede treinar|estado|exportar|importar|trace` — per-ROM
  self-training (versioned local state next to the profile, 100%
  local) and real-trace corpus; `relato registrar|listar|estado` —
  problems reported in this ROM, which enter as
  counterexample/priority and show up in the next conversion
  report. Full contract in
  [`docs/en/neural-network-curriculum.md`](docs/en/neural-network-curriculum.md).
- `explicar` (explain) — what an address is (code, data, table) and
  how it enters the conversion.
- `gerar-rom-teste[-uxrom|-cnrom|-mmc1]` — our own synthetic ROMs to
  exercise the tool and bank switching without a game ROM.

On Windows, replace `./target/release/nes2gbc` with
`.\target\release\nes2gbc.exe`.

### Testing on the flashcart (GB Pro+ REV.H)

1. Generate the ROM with a short, simple name, e.g.
   `ANTARCTIC.GBC` (512 KiB, MBC5+RAM, GBC-only, checksums verified).
2. Copy it to the **root of the microSD** (FAT32). Do not update the
   GB Pro+ firmware — on this model it is factory-frozen and trying
   to update it can kill the cartridge.
3. Turn on the GBC, select the ROM in the menu; the first flash
   write takes ~14–22 s.
4. Check: full title (logo, © KONAMI, menu), gameplay with HUD and
   score counting, continuous sound, fluidity. If it freezes, note
   the moment/scene — video of the title and ~1 minute of gameplay
   is the best evidence for fixing it.

## Declared limits

- Mappers generating `.gbc`: 0/NROM, 2/UxROM (CHR RAM only) and
  3/CNROM, proven with synthetics; MMC1 oracle/IR only, no `.gbc`;
  no MMC3.
- Gameplay at 60.43/s in the reproducible method (stage 15), above
  the NES's 60.1/s in this load; no NES cycle accuracy (timing per
  frame/effect, sprite 0 approximated). Under backlog the HUD band
  render may lag a few frames (score/time).
- Exact color is only confirmed on the CGB-001 (ΔE is measured
  against a declared reference on the PC, not against the device's
  LCD); track holes and stage progression still await hardware
  proof.
- Neural network: classifying is not materializing — the new
  fronts (illegal opcodes, mapper/IRQ, player camera, DMC/score,
  SRAM, specials) are triage; the synthetic corpus does not
  transfer to real ROMs (≈0% on several fronts in
  leave-one-ROM-out) and `rotinas` on real traces is weak (5.5%).
  No enabled front changes the ROM without the deterministic proof
  gate.
- HUD/logo strip compression (28→20 columns) deforms text — logo
  with no space between words, REST/SPEED squeezed.
- Sprites 64 (NES) → 40 (GBC), 10 per line; lateral/vertical scene
  cropping is an open policy.
- Sound: envelope/length approximated, no DMC and no sweep (the
  reference game does not use them; other games may need them).
- HUD/title/color/map fixed in the emulator, **awaiting retest on
  the CGB-001**; SameBoy/BGB not available in this environment;
  the stage-15 GUI has not been built on Gabriel's Windows yet.
- An indirect jump to code neither discovered nor executed in the
  oracle script stops at the dispatcher's visible trap — it never
  executes garbage silently, but it does not play either.

## Documentation

Full index in [`docs/en/README.md`](docs/en/README.md). The main
documents:

- [`docs/en/semantic-machine-architecture.md`](docs/en/semantic-machine-architecture.md) — the two machines, the intermediate and the conversation between them
- [`docs/en/semantic-ir.md`](docs/en/semantic-ir.md) — IR format and lifting
- [`docs/en/oracle-and-verification.md`](docs/en/oracle-and-verification.md) — faithful oracle and differential tests
- [`docs/en/graphics-presentation.md`](docs/en/graphics-presentation.md) — 256×240→160×144, Window strip, policies
- [`docs/en/sound.md`](docs/en/sound.md) — APU → GBC channel conversion and decoupled tick
- [`docs/en/performance.md`](docs/en/performance.md) — cycle budget and measurements
- [`docs/en/history.md`](docs/en/history.md) — versions 0.1–stage 15, what each one proved
- [`docs/en/neural-network-curriculum.md`](docs/en/neural-network-curriculum.md) — neural-network curriculum, real traces, self-training and problem reports (stages 14–15)
- [`docs/en/faq-limitations.md`](docs/en/faq-limitations.md) — questions and limits
- [`docs/en/development.md`](docs/en/development.md) — development and contribution guide
- [`docs/en/profiles.md`](docs/en/profiles.md) — configuration profiles: `.perfil` format, keys, precedence and errors

Documentation is also available in [Portuguese](docs/README.md)
(the main language; stage reports stay in pt-BR) and
[Spanish](docs/es/README.md).

## Structure

```
nes2gbc/
├─ crates/
│  ├─ ines/       iNES/NES 2.0 parser
│  ├─ mos6502/    table and decoder of the 151 official opcodes
│  ├─ descobrir/  static code discovery, CFG, coverage
│  ├─ ir/         old IR (opcode), flags, reference interpreter
│  ├─ semantica/  faithful NES oracle, semantic IR, GBC machine
│  ├─ gerar/      IR→SM83 lowerer, old translator, runtime, MBC5 layout
│  ├─ sm83/       SM83 simulator for verification
│  ├─ perfil/     configuration profiles (precedence, .perfil format)
│  ├─ rede_neural/ own local neural network (13 fronts, closed loop)
│  └─ cli/        nes2gbc binary
├─ interface-qt/  Qt 6 GUI (.nes → .gbc, report)
├─ ferramentas/   compilar-tudo.ps1 / compilar-tudo.sh
├─ docs/          documentation (index in docs/README.md, English in docs/en/)
└─ runtime/       notes on the runtime emitted by the gerar crate
```

## License

nes2gbc is free software, licensed under the **GNU General Public
License, version 3** (GPL-3.0-only), as defined by Gabriel.
Developer: **Gabriel Santos** (dev.os@outlook.com) —
<https://github.com/devv-gabriel/NES2GBC>. The full license text is
in the [LICENSE](LICENSE) file, and source files carry the SPDX
identifier header.

Code origin: the project's own code; the Rust core has no external
dependencies (only the workspace crates, see `Cargo.lock`) and the
neural network is its own and local. The GUI uses **Qt 6**
(Core/Gui/Widgets, Qt's LGPL v3 — a linked library, not copied
code). NESdev Wiki and Pan Docs were consulted as hardware
reference, with no code copied; PyBoy/FCEUX are only test tools
outside the product. The GUI's **About** tab states the same.

Input ROMs belong to the user; no game ROM ships with the project
or the source packages, and the nes2gbc license grants no rights
over converted games.
