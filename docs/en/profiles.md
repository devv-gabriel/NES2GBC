# Configuration profiles

[Português](../perfis.md) | [English](profiles.md) | [Español](../es/perfiles.md)

A profile is the set of conversion decisions that vary per ROM:
mirroring the board dictates against the header, screen policy,
sound tick, performance caps. Instead of exceptions scattered
through the code, each decision is **named data with a declared
origin**, resolved on the PC at compile time. Nothing from a
profile is interpreted in the generated ROM — the lowerer receives
final values and emits constants, so a profile costs no performance
on the GBC.

With no profile given, behavior is the usual one: automatic
resolution (default → mapper → game) reproduces the pre-stage-9
behavior, and the Antarctic Adventure ROM comes out
**byte-identical** to stage 8.

Profile keys, values and CLI commands are in Portuguese, like the
code; error messages are in pt-BR.

## Precedence

From lowest to highest — each layer only declares what it changes,
and the rest inherits from the previous layer:

1. **Generic default** — the factory values (table below).
2. **Mapper profile** — built-in layer per mapper (0/NROM, 1/MMC1,
   2/UxROM, 3/CNROM). Today it inherits the generic default; MMC1
   declares the limit of not generating `.gbc` yet.
3. **Game profile** — identified by the ROM's **PRG+CHR CRC32**.
   There is one today: **Antarctic Adventure**, which forces
   `espelhamento = vertical` because the KONAMI-NROM-128 board uses
   vertical mirroring even when the translation's header says
   horizontal. It is declared data, not a hidden exception in the
   oracle or the generator.
4. **Chosen profile** — `--perfil <name-or-file>` on the CLI, or the
   profile selector in the GUI. Built-in names: `automatico`,
   `generico`, `mapper-0`, `mapper-1`, `mapper-2`, `mapper-3`,
   `antarctic-adventure`; any other value is treated as a `.perfil`
   file path.
   - `automatico` (the default when nothing is given) forces
     nothing: the mapper and game layers apply.
   - `generico` **skips** the mapper and game layers — that is how
     you test "what if there were no exception?". On Antarctic,
     that means going back to the header's mirroring.
5. **Manual adjustments** — `--ajuste chave=valor`, repeatable,
   highest precedence of all. Same validation as the `.perfil`
   file.

Every conversion declares the result: profile name, CRC32, applied
layers and the **origin of each decision**, plus declared limits.
If a number or a policy surprises you, the report says which layer
it came from.

## The `.perfil` file format

Plain text, one decision per line, `chave = valor` (key = value).
`#` comments (whole line or after the value), blank lines are
ignored. Keys and values are unaccented Portuguese, like the code's
identifiers. Full example:

```ini
# My profile for a mapper-0 game with a stubborn HUD
nome = meu-jogo
espelhamento = vertical
tela.politica = faixa-window
apresentacao.faixa_hud = sim
som.tick_desacoplado = automatico
desempenho.teto_fila_nmi = 32
desempenho.teto_ticks_audio = 3
desempenho.rede_neural = nao
descoberta.quadros_trace = 1800
limite = free text declaring a known limit
```

A partial file is valid: declare only what changes and the rest
inherits from the previous layers. `limite` may repeat — each line
becomes a declared limit in the report (identical repeated limits
are deduplicated during resolution).

## Keys

| Key | Values | Default | What it decides |
|---|---|---|---|
| `nome` | non-empty text | `generico` | profile name in the report |
| `espelhamento` | `cabecalho`, `horizontal`, `vertical`, `quatro-telas` | `cabecalho` | nametable mirroring: follow the iNES header or force |
| `tela.politica` | `faixa-window`, `corte`, `camera` | `faixa-window` | 256×240 → 160×144 adaptation policy (see below) |
| `apresentacao.faixa_hud` | `sim`, `nao` | `sim` | compressed HUD/logo strip on the Window layer on or off |
| `som.tick_desacoplado` | `automatico`, `ligado`, `desligado` | `automatico` | sound-driver tick decoupled from logic (see below) |
| `desempenho.teto_fila_nmi` | integer 1–63 | `32` | cap on the pending-NMI queue in the runtime |
| `desempenho.teto_ticks_audio` | integer 1–16 | `3` | cap on queued audio ticks |
| `desempenho.rede_neural` | `sim`, `nao` | `nao` | local neural network orders equivalence attempts on the PC (see below) |
| `descoberta.quadros_trace` | integer 60–360000 | `1800` | frames of the oracle script guiding discovery/IR |
| `limite` | non-empty text, repeatable | — | declared limit, printed in the report |

Notes per key:

- **`espelhamento = cabecalho`** trusts the iNES header. Forcing
  `vertical`/`horizontal`/`quatro-telas` is for a board that
  disagrees with the header (the Antarctic case) or a ROM with a
  wrong header.
- **`tela.politica`**: only `faixa-window` is implemented and
  measured (compressed Window strip + scene window, see
  [`graphics-presentation.md`](graphics-presentation.md)). `corte`
  (direct crop of the visible window) and `camera` (camera
  following the main sprite) are recognized in the format as
  declared future policies: asking for one is a **clear error** at
  conversion, never silence or a silent fallback to another policy.
- **`apresentacao.faixa_hud = nao`** turns the HUD/logo strip off.
  Useful for a game with no fixed HUD or for comparison; the game's
  HUD, if any, stops being presented through the strip.
- **`som.tick_desacoplado`** (see [`sound.md`](sound.md)):
  `automatico` enables the screen-rate tick only if IR analysis
  proves the driver pattern (single caller inside the NMI, atomic
  command, exclusive scratch, one external reader); without the
  proof, the tick follows logic frames as in the original.
  `ligado` **requires** the proof — without it, conversion refuses
  with the reason. `desligado` never decouples: tempo follows logic.
- **`desempenho.teto_fila_nmi`** above 63 is refused because the
  audio-tick bits would collide. A smaller cap drops pending NMIs
  earlier under load; a larger one holds more delayed work.
- **`desempenho.teto_ticks_audio`** caps the sound-driver tick
  queue; under load the queue saturates at the cap (declared cost
  in [`sound.md`](sound.md)).
- **`desempenho.rede_neural = sim`** enables the local neural
  network (`rede_neural` crate, pure Rust, no external dependency):
  it classifies IR blocks and orders native-equivalence attempts on
  the PC. Hard rule: the network only proposes; the deterministic
  proof gate (exact pattern recognition) disposes, and nothing it
  orders changes the ROM without passing the proof. Measured in
  stage 10 on Antarctic Adventure: ~231 ms training, byte-identical
  ROM with and without the network — zero conversion gain, so the
  default is `nao`.
- **`descoberta.quadros_trace`** larger covers more of the game in
  the oracle script (more addresses executed and lifted, see
  [`semantic-ir.md`](semantic-ir.md)), at the cost of conversion
  time on the PC. It does not change the generated ROM's
  performance.

`apresentacao.faixa_hud` also accepts `true`/`false`, `1`/`0` and
`ligado`/`desligado`; the canonical exported form is `sim`/`nao`.

## Commands

```bash
# Show a ROM's detected/resolved profile without converting:
# layers, each decision with origin, declared limits.
./target/release/nes2gbc perfil jogo.nes

# Export the resolved profile as an editable .perfil (losslessly
# re-importable):
./target/release/nes2gbc perfil exportar jogo.nes jogo.perfil

# Convert with a chosen profile and manual adjustments:
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --perfil meu-jogo.perfil
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --perfil generico
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --ajuste espelhamento=vertical --ajuste desempenho.teto_fila_nmi=16
```

`perfil` and `perfil exportar` also accept `--perfil` and
`--ajuste`, to view/export exactly what a conversion would use. The
GUI has a profile selector (automatic, generic, per mapper, known
game or `.perfil` file), a button to view the detected profile with
each decision's origin, and export to file; the GUI also has a
pt/en/es language selector.

Typical flow for a new game: `perfil jogo.nes` to see what was
detected → `perfil exportar` → edit the `.perfil` → convert with
`--perfil jogo.perfil` → if it works, the file is the reproducible
recipe for that conversion.

## Errors

A profile error is clear, in pt-BR, and stops the conversion —
nothing is silently ignored:

- **Unknown key** — lists the valid keys.
- **Invalid value** — states the received value and the accepted
  ones (e.g. `espelhamento invalido: diagonal (use cabecalho, horizontal, vertical ou quatro-telas)`).
- **Out of range** — states the range (e.g.
  `desempenho.teto_fila_nmi fora da faixa: 99 (use de 1 a 63; ...)`).
- **Line without `=`** — `esperado 'chave = valor'`, with the
  content.
- In a file, every error carries the **line number**:
  `perfil invalido na linha 2: chave desconhecida: ...`.
- **Unknown built-in name** in `--perfil` that is also not a
  readable file: lists the built-in names and the path tried.
- **`--ajuste` without `=`**: asks for the `chave=valor` format with
  an example.
- **Unimplemented screen policy** (`corte`/`camera`): clear error at
  conversion, without generating a ROM with another policy instead.
- **`som.tick_desacoplado = ligado` without the IR proof**:
  conversion refuses, declaring the reason, instead of decoupling
  blind.

## Declared limits

- Game profile exists today only for Antarctic Adventure (known
  CRC32s); other games use default + mapper until they get their
  own profile — coverage and limits stay declared per game.
- `tela.politica` only has `faixa-window` implemented; `corte` and
  `camera` are reserved format, not a feature.
- A profile does not fix what is a hardware or discovery limit:
  256×240→160×144 geometry, 64→40 sprites and jumps to undiscovered
  code remain what they are (see
  [`faq-limitations.md`](faq-limitations.md)).

## Presentation (stage 12)

| Key | Values | Generic default |
|---|---|---|
| `apresentacao.hud` | `automatico`, `refluxo`, `compacto`, `faixa-comprimida`, `desligado` | `automatico` |
| `apresentacao.hud_fonte` | `original`, `propria-se-provada`, `propria` | `original` |
| `apresentacao.hud_linhas_max` | integer 1–6 | `3` |
| `apresentacao.hud_posicao` | `original`, `topo`, `base` | `original` |
| `apresentacao.hud_confianca_minima` | `provado`, `provavel` | `provado` |
| `apresentacao.logo` | `automatico`, `recompor`, `comprimido`, `original` | `automatico` |
| `apresentacao.texto_tela_cheia` | `nao`, `refluxo` | `nao` |
| `apresentacao.paleta` | `viva-lcd`, `fiel`, `legada` | `viva-lcd` |
| `apresentacao.hud_campo` | repeatable: `linha=3 colunas=2-10 destino=0,0` | — |
| `descoberta.quadros_apresentacao` | integer 60–360000 | inherits `descoberta.quadros_trace` |

Automatic without proof falls back to `faixa-comprimida`, declared
in the report; required `refluxo` without proof refuses with a
reason. `apresentacao.faixa_hud = nao` is still accepted and equals
`apresentacao.hud = desligado`; declaring both in the same layer is
a conflict error. Antarctic declares `hud = refluxo`,
`logo = recompor` and `hud_linhas_max = 4`. See
[`semantic-machine-stage-12.md`](semantic-machine-stage-12.md).

Color (stage 13): `apresentacao.paleta = viva-lcd` (default)
pre-compensates the GBC reflective LCD so the color seen on real
hardware lands near the NES reference — in an emulator it looks
oversaturated; `fiel` is the closest RGB555 to the reference
(monitor); `legada` is the table up to stage 12. With
`desempenho.rede_neural = sim`, the color network proposes table
entries and only suggestions with smaller exact color error get in
(proof gate); off by default. See
[`semantic-machine-stage-13.md`](semantic-machine-stage-13.md).

## Per-game neural network and problem reports (stage 15)

The profile accepts 13 `rede.<front> = sim|nao` keys (7 from stage
14 + `ilegais`, `mapper_irq`, `camera_jogador`, `audio_detalhe`,
`sram_bateria`, `especiais`), all `nao` by default; enabling a new
front never refuses conversion. Per-ROM training state (CRC) lives
in the companion `<profile>.rede` (or `<rom>.perfil.rede`),
versioned local text with per-front precision/rule/confidence/
weights/counterexamples and problem reports; `rede treinar|estado|
exportar|importar` and `relato registrar|listar|estado` are the GUI
contract. Precision below the deterministic rule turns the front
off and declares the fallback. Details and numbers in
[`neural-network-curriculum.md`](neural-network-curriculum.md).
