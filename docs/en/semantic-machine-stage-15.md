# Semantic machine — stage 15

Current state of the project (version 0.6.0, single source in
`[workspace.package]` of `Cargo.toml`). Four integrated fronts,
plus About/Manual in the GUI. It is not 100%: exact color is only
confirmed on the CGB-001, track holes and stage progression still
await hardware proof, SameBoy/BGB untested.

## Color and map

- Phase-dependent attribute defect fixed: dirty attributes/palette
  from a scene change are no longer discarded during presentation
  (the ANTARCTICA map gets its orange continent back).
- Static scenes without a strip use a centered crop (centered map,
  no squashing); map sides are still cropped and SOUTHPOLE is still
  small — declared losses of the 256×240→160×144 geometry.
- `viva-lcd`/`fiel` palettes refined by the perceptual optimum on
  the PC: mean ΔE 9.94→8.69 over the 64 colors, measured against
  the declared NES reference — not against the CGB-001's LCD, which
  is what confirms exact color at retest.
- Gameplay at **60.43 logic frames/s** (PyBoy CGB, reproducible
  method: 600 logic frames in 593 GBC frames; stage 13 measured
  588 = 60.95/s in the same method — the fix costs 5 frames and
  stays above the NES's 60.1/s). 36,000-GBC-frame soak without
  freezing, logic advancing to the end and Start recovering. Long
  differential revalidated: **32,400 frames, 0 divergences**. Test
  suite: **150/150** (`cargo test --release --workspace`).

## Neural network: real traces, 13 fronts, closed loop

Details and tables in
[`neural-network-curriculum.md`](neural-network-curriculum.md).
Honest summary:

- Real oracle-trace corpus with leave-one-ROM-out held-out: the
  stage-14 synthetic corpus **does not transfer** to real ROMs
  (≈0% on several fronts); traces transfer well on
  jumps/camera/audio/code in the synthetics, but Antarctic held
  out of training is much harder (code 54.7%) and `rotinas` LORO
  is weak (5.5%, against the rule's 62.8%).
- 13 profile fronts (7 from stage 14 + `ilegais`, `mapper_irq`,
  `camera_jogador`, `audio_detalhe`, `sram_bateria`, `especiais`),
  all off by default. **Classifying is not materializing**: the
  new fronts are triage — MMC3/IRQ, player camera, DMC/score and
  battery SRAM remain unmaterialized.
- Closed divergence→counterexample loop with lexicographic reward
  equivalence > cycles > size; what proves equivalence is still
  the differential, not the network.
- Per-ROM self-training next to the profile (`rede
  treinar|estado|exportar|importar`, versioned local state by CRC,
  100% local) and problem reporting (`relato
  registrar|listar|estado`, 9 categories), with panel and button
  in the GUI. Precision below the deterministic rule turns the
  front off and declares the fallback. No enabled front changes
  the ROM without the deterministic proof gate.

## GUI

Neural-network panel for this ROM, Report-a-problem button, About
(version/developer/e-mail/repository/license/origin) and built-in
Manual, in the three languages (227/227 GUI texts checked in
pt/en/es). The GUI checks the core version on startup.

## Code origin

The project's own code; Rust core with no external dependencies
(workspace crates only); own, local neural network; GUI in Qt 6
(Core/Gui/Widgets, Qt's LGPL v3, a linked library). NESdev Wiki
and Pan Docs consulted as hardware reference, no code copied;
PyBoy/FCEUX only as test tools outside the product. Project
license: GNU GPL v3 (GPL-3.0-only). Developer: Gabriel Santos
(dev.os@outlook.com), <https://github.com/devv-gabriel/NES2GBC>.
