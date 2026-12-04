# organ-rs — tonewheel organ in Rust

A terminal-first Hammond-style organ in Rust.

**License:** MIT.

**Provenance.** The engine is an independent Rust implementation of the tonewheel
organ, written against the published model (Hammond service documentation and
the physics of a rotating speaker). Model data — gear ratios, wheel numbering,
key→wheel foldback, taper levels — is factual data and is not source code from
any GPL project. The setBfree repository (GPL-2.0-or-later) was used as a
reference implementation while developing, and `tools/oracle_setbfree.c`
(allowed to be built only against a setBfree checkout) is a test harness, not
part of the shipped library.

## Why port it

setBfree is the only free engine that *models* the instrument instead of
sampling it: a 91-wheel generator with gear-ratio tuning, key-contact taper and
foldback, crosstalk between wheels/transformers/terminal strip, key click,
scanner vibrato, tube overdrive, and `whirl` — a two-rotor Leslie with horn and
drum, Doppler delay, directivity and cabinet reflections. Its runtime is a
data-driven play matrix, which maps well onto Rust.

The port is not a transliteration: same model, same numbers, but the
`ListElement` allocation machinery becomes `Vec<Entry>`, and the CLI replaces
JACK with `cpal`/`midir`.

## Status (slice 1)

| module | source | state |
|---|---|---|
| tone generator frequencies (`tables.rs`) | `src/tonegen.c` `initOscillators()` | done, tested |
| wavetable synthesis (`wheel.rs`) | `fitWave()`, `writeSamples()` | done |
| play matrix (`assets/key_matrix.tsv`) | compiled matrix dumped from `DEBUG_TONEGEN_OSC` | extracted, 20,334 contacts × 160 keys |
| mixing runtime (`engine.rs`) | `oscGenerateFragment()` | first cut: no envelopes, no click, no percussion |
| scanner vibrato (`vibrato.c`, 400 loc) | | not ported |
| overdrive (`overdrive.c`, 620 loc) | | not ported |
| reverb (`reverb.c`, 317 loc) | | not ported |
| whirl / Leslie (`whirl.c`, 1650 loc) | | not ported |
| CLI (`cpal` + `midir`, REPL `drawbar 1 127`) | | not ported |

Known gap: the key→bus semantics (foldback and drawbar-to-bus order) do not
match the reference yet — the extracted matrix is right, the runtime's
interpretation of it is not. Reference renders differ.

## Reference oracle

`tools/oracle_setbfree.c` drives setBfree's engine offline (no JACK, no
realtime) and writes a WAV: tone generator → preamp → reverb → whirl. Build it
against a setBfree checkout:

```sh
cc -O2 -ffunction-sections -Isrc -Ib_whirl -Ib_overdrive -Ib_reverb \
   -DHAVE_MEMSTREAM -DVERSION='"x"' -o oracle tools/oracle_setbfree.c \
   src/tonegen.c src/vibrato.c src/midi.c src/state.c src/program.c \
   src/pgmParser.c src/cfgParser.c src/memstream.c \
   b_whirl/whirl.c b_whirl/eqcomp.c b_overdrive/overdrive.c b_reverb/reverb.c \
   -lm -Wl,--gc-sections
./oracle reference.wav 3.0
```

## Build and run

```sh
cargo build --release
cargo test --release
./target/release/b3 --render chord.wav --drawbars 888000000 --keys 12,16,19 --seconds 3
```

## Roadmap

1. Port the runtime properly: key envelopes (click/linear/shelf), bus
   accumulation, `swellPedalGain`/`outputLevelTrim` scaling, then A/B the
   matrix interpretation against the oracle until the render matches.
2. Port `vibrato.c` (scanner) — self-contained, 100 lines of DSP.
3. Port `overdrive.c` and `reverb.c`.
4. Port `whirl.c` — the point of the exercise: two rotors, Doppler, cabinet.
5. CLI: `b3` with `cpal` output (device by name) + `midir` input (port by
   name), REPL: `drawbar 1 127`, `rotary fast|slow|brake`, `perc on 3rd soft`,
   `vibrato c3`, `preset 888000000`.
