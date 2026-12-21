# Development guide

Code, comments and the main documentation are in Brazilian
Portuguese (pt-BR); this guide is a translation with the same
rules.

## Principles

1. **Accuracy is not negotiable.** 8 bits to 8 bits: exact flags,
   addressing modes and side effects, or the optimization does not
   enter. Lazy flags and allocation only where exactness is proven.
2. **Meaning before form.** No code-by-code translation as the main
   path: the game is lifted to the semantic IR and lowered to the
   target hardware.
3. **Measure before claiming.** Performance on a named fixed load,
   sound by capture, graphics by comparative capture, correctness by
   differential. A model estimate is not a measurement.
4. **A declared limit beats a hidden feature.** Coverage, policy
   losses and what was not tested go in the round's report, as
   numbers.
5. **Real hardware rules.** An emulator approving does not approve
   presentation; the CGB-001 video already caught a defect PyBoy
   did not show.

## Code organization

Cargo workspace (2021 edition), pure Rust with no external
dependencies, names/comments/documentation in **pt-BR** (identifiers
without accents; comments and texts with normal accents). Qt 6 GUI
in C++.

| Crate | Role |
|---|---|
| `crates/ines` | iNES/NES 2.0 parser, header × board |
| `crates/mos6502` | table and decoder of the 151 official opcodes |
| `crates/descobrir` | static discovery, CFG, coverage, jump tables |
| `crates/ir` | old IR (opcode) and reference interpreter |
| `crates/semantica` | faithful NES oracle, semantic IR, IR interpreter, GBC machine |
| `crates/gerar` | IR→SM83 lowerer, old translator, runtime, MBC5 layout |
| `crates/sm83` | verification SM83 simulator |
| `crates/perfil` | configuration profiles (precedence, `.perfil` format) |
| `crates/cli` | `nes2gbc` binary |
| `interface-qt` | Qt 6 GUI (shell; calls the core next to it) |

## Building and testing

```bash
cargo test --workspace          # full suite (150 tests at stage 15)
cargo build --release
./ferramentas/compilar-tudo.sh  # core + GUI in dist/ (Linux)
```

Windows: close the GUI first and run
`powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64`
— the script locates the tools, stops at the first failure and
never publishes a stale executable. Details in
[`../../README.en.md`](../../README.en.md).

## How to validate a change

In order, without skipping a layer:

1. `cargo test --workspace` green, no new warnings.
2. IR × oracle differential on the reference script (1,800 frames)
   when the change touches lifting, oracle or lowerer.
3. ROM in **PyBoy CGB mode**: title, Start, gameplay with
   directions, HUD, audio capture, 36,000-frame soak without
   freezing.
4. Performance by the **fixed-load method** (600 logic frames from
   Start), compared with the previous number under the same method.
5. Presentation/bank/dispatch change: only closes with a **real
   hardware** test (CGB-001 + GB Pro+) or an explicit declaration
   that it awaits that test.

## How to deliver a round

- Test ROM with a short flashcart name (`ANTARCTIC.GBC`), verified
  checksums, no game ROM in any package.
- Incremental patch applicable over the previous tree, tested by
  applying it to a clean copy and running the suite on the result.
- Source ZIP audited file by file: no `.nes`, `.gbc`, `target/` or
  loose binary; hashes verified.
- Report with measured numbers (named method), defects fixed with
  before/after counts, honest limits and what remains to prove.
  Never declare 100% from a simulator, a green suite or a
  screenshot.

## Where each topic lives

Architecture in
[`semantic-machine-architecture.md`](semantic-machine-architecture.md),
IR in [`semantic-ir.md`](semantic-ir.md), verification in
[`oracle-and-verification.md`](oracle-and-verification.md),
graphics in [`graphics-presentation.md`](graphics-presentation.md),
sound in [`sound.md`](sound.md), performance in
[`performance.md`](performance.md), history in
[`history.md`](history.md), profiles in
[`profiles.md`](profiles.md). Hardware references (NESdev Wiki, Pan
Docs) in [`references.md`](references.md) — read the register's
exact behavior before modeling, and check against the oracle.
