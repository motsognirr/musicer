# Musicer

An integrated environment for composing music, written in Rust, for Linux.
See [SPEC.md](SPEC.md) for the full specification and roadmap.

**Status: M1 (sketch) in progress.** You can play "Analog", a subtractive
synth, from the computer keyboard, build loops in a sketch grid of clips and
scenes (quantized launches, follow actions), edit a clip's notes in a step
grid, mix tracks, put EQ, compressor, delay, reverb and utility effects on
tracks and the master, and save and open projects. Edits during playback are glitch-free, and
everything can be undone.

## Build and run

Requires Rust 1.95 or newer and the ALSA and JACK development files. JACK is
loaded at runtime, so Musicer still starts without a JACK server, but the
build needs its pkg-config file.

```sh
# Arch (pipewire-jack or jack2 provides JACK)
sudo pacman -S alsa-lib pipewire-jack pkgconf
# Debian / Ubuntu
sudo apt install libasound2-dev libjack-jackd2-dev pkg-config

cargo run --release
```

Audio goes through JACK (PipeWire's JACK layer works) if a server is running,
otherwise straight to ALSA. Useful options:

```sh
musicer --backend alsa          # or jack, null (no audio device)
musicer --period 128            # smaller buffer, lower latency
musicer --probe-audio           # open audio silently for 2 s and report
musicer ~/Music/Musicer/Song.musicer
musicer --help
```

Debug builds (`cargo run`) check real-time safety: any memory allocation on
the audio thread aborts with a message. Use `--release` for normal playing.

## Playing from the computer keyboard

Play mode is on at start (toggle with the key left of `1`). Two rows form a
piano, tracker-style:

```
  2   3       5   6   7       9   0       =        black keys
Q   W   E   R   T   Y   U   I   O   P   [   ]      C4 upwards

  S   D       G   H   J       L   ;                black keys
Z   X   C   V   B   N   M   ,   .   /              C3 upwards
```

| Key | Action |
|---|---|
| `←` `→` | Octave down / up |
| `↓` `↑` | Velocity down / up |
| Shift (hold) | Sustain |
| Space | Play / stop (stop twice to return to the start) |
| Shift+Space | Play from the start |
| Alt+L, Alt+M | Loop, metronome |
| Alt+0, Alt+S | Mute, solo the selected track |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo |
| Ctrl+S, Ctrl+O, Ctrl+N | Save, open, new |

Outside play mode the single-key shortcuts work without Alt. Help →
Keyboard shortcuts lists everything.

## Development

```sh
cargo test --workspace                               # debug, real-time checks on
cargo test --workspace --release -- --include-ignored
cargo clippy --workspace --all-targets
cargo fmt --all
```

The workspace is split into crates by responsibility (SPEC.md §8.2):
`musicer-model` (document, commands, history) has no audio or UI code;
`musicer-engine` is the real-time engine; `musicer-compiler` turns documents
into engine plans; `musicer-session` runs the model thread and owns the audio
stream; `musicer-ui` is the egui front end.

### Pull requests and review

Work happens on branches and lands on `master` through pull requests. Every
pull request from a branch in this repository gets two automated reviews from
[aider-code-review](https://github.com/motsognirr/aider-code-review)
(GPT and DeepSeek), posted as inline comments plus a summary, next to the
regular CI checks (format, clippy, debug and release tests). A new push
replaces each reviewer's previous comments. The API keys come from the
motsognirr organization's `OPENAI_API_KEY` and `DEEPSEEK_API_KEY` secrets.
Pull requests from forks get the CI checks but no AI review, because GitHub
does not give fork pull requests access to secrets.

## License

GPL-3.0-or-later.
