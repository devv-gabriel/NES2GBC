# nes2gbc documentation

[Português](../README.md) | [English](README.md) | [Español](../es/README.md)

Documentation index. The numbers cited come from each stage's
measurement reports; where older and newer documents disagree, the
newest wins, with its method declared.

Portuguese is the project's main language. The main documents are
translated here; the **stage reports stay in Portuguese (pt-BR)**
and are linked as such below — they are the measured record, and
the translated documents carry the same numbers and limits.

## Start here

- [`../../README.en.md`](../../README.en.md) — what it is, measured
  state, how to build (Windows/Linux), GUI, CLI and flashcart
  testing.

## Architecture

- [`semantic-machine-architecture.md`](semantic-machine-architecture.md)
  — the two semantic machines, the intermediate, the cost/capacity
  conversation and the lowerer. This is the central document.
- [`semantic-ir.md`](semantic-ir.md) — format of the intermediate
  representation, typed effects, lifting and coverage.
- [`oracle-and-verification.md`](oracle-and-verification.md) —
  faithful NES oracle, validation against FCEUX, frame-by-frame
  differential, PyBoy and real hardware.

The original design document of the proposal
([`../maquina-semantica.md`](../maquina-semantica.md), Portuguese
only) records the opcode-by-opcode diagnosis, the interpreter
measurement and the staged plan.

## Subsystems

- [`graphics-presentation.md`](graphics-presentation.md) —
  256×240→160×144 geometry, compressed Window strip, VBlank ISR,
  sprites, cropping/compression policies and what the hardware
  video proved.
- [`sound.md`](sound.md) — channel-by-channel APU-to-GBC conversion
  and the audio tick decoupled from logic.
- [`performance.md`](performance.md) — cycle budget, the measurement
  that ruled out an emulator inside the GBC, fixed-load method,
  performance evolution and the stage-7 distribution bottleneck.
- [`profiles.md`](profiles.md) — configuration profiles: `.perfil`
  format, keys and values, precedence (default → mapper → game by
  CRC32 → chosen → `--ajuste`), commands and errors.

## Project

- [`history.md`](history.md) — versions 0.1–0.5.5 (opcode by
  opcode) and stages 1–8 of the semantic machine, with what each
  one proved and what stayed open.
- [`faq-limitations.md`](faq-limitations.md) — frequently asked
  questions and declared limits (mappers, geometry, sound,
  accuracy).
- [`development.md`](development.md) — how to develop: crates,
  tests, pt-BR conventions, how to measure and how to deliver.
- [`references.md`](references.md) — hardware references (NESdev,
  Pan Docs) and related projects.

## Stage reports (measured record, Portuguese only)

These reports are not translated; the numbers in the English
documents come from them.

- [`../maquina-semantica-etapas-1-2.md`](../maquina-semantica-etapas-1-2.md)
  — faithful oracle and whole-game IR.
- [`../maquina-semantica-etapa-3.md`](../maquina-semantica-etapa-3.md) —
  GBC machine, lowerer and the first ROM through the new path.
- [`../maquina-semantica-etapa-5.md`](../maquina-semantica-etapa-5.md) —
  decoupled audio tick and map bar.
- [`../maquina-semantica-etapa-5-graficos.md`](../maquina-semantica-etapa-5-graficos.md)
  — integrated graphics round.
- [`../maquina-semantica-etapa-6.md`](../maquina-semantica-etapa-6.md) —
  fix driven by the real-hardware video (HUD/title).
- [`../maquina-semantica-etapa-7.md`](../maquina-semantica-etapa-7.md) —
  performance, T-cycle bottleneck and the long 32,400-frame
  differential.
- [`../maquina-semantica-etapa-8.md`](../maquina-semantica-etapa-8.md) —
  UxROM/CNROM mappers generating `.gbc` proven with synthetic ROMs,
  MMC1 in oracle/IR without `.gbc`, Antarctic revalidated with no
  regression.

Stage 4 (cost-guided performance and the cause of the three
symptoms) is summarized in [`history.md`](history.md) and
[`performance.md`](performance.md); its full report stayed in the
stage delivery package.

## Historical documents

- [`../arquitetura.md`](../arquitetura.md) — original design of the
  opcode-by-opcode translator (0.1–0.5.5), Portuguese only. Kept as
  a record; it does **not** describe the current architecture.

## License

nes2gbc is licensed under the GNU GPL v3 (GPL-3.0-only); the full
text is in the `LICENSE` file at the project root.

- [`semantic-machine-stage-15.md`](semantic-machine-stage-15.md) — current state: color/map fixed (ΔE 9.94→8.69, gameplay 60.43/s), real traces, 13 fronts, closed loop, per-ROM self-training, GUI problem reporting and About/Manual.
- [`neural-network-curriculum.md`](neural-network-curriculum.md) — stages 14–15: neural-network training program by the full curriculum, seven fronts measured on per-family held-out, honest coverage matrix, real leave-one-ROM-out traces, 13 fronts, closed loop, self-training and problem reports; `rede.<front>` profile keys.

Developer: Gabriel Santos (dev.os@outlook.com), version 0.6.0 (stage 15) — <https://github.com/devv-gabriel/NES2GBC>. Own code; Rust core with no external dependencies; GUI in Qt 6 (Qt's LGPL v3); NESdev Wiki and Pan Docs only as hardware reference. The GUI About tab states the same.
