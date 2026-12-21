# Sound: APU → GBC channel conversion

Channel-by-channel conversion, with what the game actually uses
measured in the oracle — not assumed. In Antarctic Adventure:
pulse 1, pulse 2 and triangle; noise and DMC never, sweep never
enabled. Noise is implemented generically anyway.

## Channel map

| NES (APU) | GBC | Conversion |
|---|---|---|
| Pulse 1 | CH1 | direct duty, constant volume and decay envelope (`$F0\|pace`), exact frequency `2048 − round(1.171742·(t+1))` |
| Pulse 2 | CH2 | same |
| Triangle | CH3 (wave) | quantized triangle wave in wave RAM, NR32=100%, linear counter → NR31 |
| Noise | CH4 | NR43 table from the NES period |
| DMC | — | not implemented (declared) |

Details that have already been defects: the old shim silenced the
gameplay music (badly converted envelope); pause/`$4015` has
immediate gate-off; timer-lo writes update pitch **without
retrigger** (glissandos); master volume turned on once at boot.
Validation by audio capture in PyBoy with FFT against expected
notes (e.g. 523→524 Hz, triangle 164→164 Hz), decay and rests
verified. Gameplay music went from 0.02% non-zero samples
(practically mute) to actually playing.

Declared approximations: envelope/length are duration approximations
(~75–94% of the NES's), no sweep, no DMC, triangle without the
`$400B` length counter.

## The sound clock: decoupled tick

The game's sound driver advances one tick per NMI, i.e. per logic
frame. With logic at ~45–49/s against the NES's 60.1/s, each note
lasted 26–33% longer: measured tempo at ~79% of the original and
music out of sync with the action — the symptom Gabriel reported on
hardware.

The semantic machine solved it by classifying the driver in the IR:
tick with a single caller inside the NMI, atomic command between
boundaries, exclusive scratch, a single external state reader. With
the proof closed (detection only turns on if every condition
verifies in the IR; otherwise the tick follows logic frames as in
the original):

- GBC VBlank queues ticks at the **fixed screen rate** (cap 3, only
  when the original would tick).
- The loop-head boundary delivers the tick outside the logic flow —
  never mid-opcode/shim/command, with a reentrancy guard and saved
  resident state. Calling the tick directly from the IRQ was
  refuted: it would tear lowered code and command installation.
- The original call is suppressed; the external reader becomes
  read-and-clear of a latch, so slower logic does not lose the
  value.

Measured: a 13-tick effect in the oracle lasted 24–28 GBC frames
(stage 4) and lasts 12–13 (stage 5) — **~99% of the original
tempo**, confirmed on hardware by the 25.7 s loop identical to the
emulator's in Gabriel's video. Declared cost: the tick queue
saturates at the cap under load and the screen-rate tick costs work
per frame (see [`performance.md`](performance.md)). 3-channel music
and pause were not exercised by the measurement script; they stay
declared, not assumed.
