# Musicer: Specification for an Integrated Music Composition Environment

| | |
|---|---|
| **Status** | Draft 2 |
| **Date** | 2026-12-06 |
| **Language** | Rust (stable, edition 2024) |
| **Name** | Musicer |
| **Platform** | Linux |
| **License** | GPL-3.0-or-later |

**Changes in draft 2:** the project license is GPL-3.0-or-later. Linux is the only platform (JACK/PipeWire and ALSA backends, Wayland/X11 handling, Linux packaging). CLAP and VST3 are both first-class. New §7.21 covers the factory library, which is produced as content-as-code. Ableton Link and Rubber Band are adopted. §13 now records decisions.

---

## Table of contents

1. [Vision](#1-vision)
2. [Design principles](#2-design-principles)
3. [Users and core scenarios](#3-users-and-core-scenarios)
4. [Scope](#4-scope)
5. [Core concepts and glossary](#5-core-concepts-and-glossary)
6. [User experience](#6-user-experience)
7. [Functional specification](#7-functional-specification)
8. [Technical architecture](#8-technical-architecture)
9. [Non-functional requirements](#9-non-functional-requirements)
10. [Quality and testing](#10-quality-and-testing)
11. [Roadmap](#11-roadmap)
12. [Risks and mitigations](#12-risks-and-mitigations)
13. [Decisions and open questions](#13-decisions-and-open-questions)

---

## 1. Vision

Musicer is a self-contained environment for taking a song from a first idea to a finished, mastered file. Synthesis, sampling, sample editing, sequencing, arrangement, mixing and export all live in **one coherent model** with one set of gestures.

The product is judged by one question: **how quickly does an idea become sound, and how rarely does the tool interrupt the person making it?**

Three things set it apart:

1. **Nothing is ever lost.** Input is always being captured, every edit can be undone (branches included), and any moment can be saved as a variation to compare against later.
2. **Everything can modulate everything.** One modulation system covers every built-in device, so sound design, sequencing and mixing share one mental model.
3. **Sketch first, then structure.** You can loop and jam freely, then move to a linear arrangement, and go back and forth at any time without converting anything.

---

## 2. Design principles

These principles settle design disputes. When two of them conflict, the one listed first wins.

| # | Principle | What it means in practice |
|---|---|---|
| P1 | **Sound never stops** | No edit, dialog, save, plugin scan or file import may cause an audio dropout. Structural edits during playback are glitch-free. |
| P2 | **Never lose an idea** | Autosave, crash recovery, retrospective capture, an undo history that branches, and non-destructive editing everywhere. |
| P3 | **Immediate feedback** | Every change is audible and visible within one audio buffer or one UI frame. Browsing previews sounds in the project's key and tempo. |
| P4 | **Direct manipulation** | You edit the thing you see: drag waveforms, draw curves, grab notes. Numeric entry is always possible but never required. |
| P5 | **One way of doing things** | The same gestures work in every editor: Alt-drag duplicates, double-click creates or opens, Shift gives fine control. |
| P6 | **Progressive disclosure** | Defaults sound good and look simple. Depth (mod matrices, routing, advanced options) shows up on demand and never on first sight. |
| P7 | **Fast for the hands** | Every action can be done with the mouse alone *and* with the keyboard alone. Every command is in the command palette and can be rebound. |
| P8 | **No modal traps** | Modal dialogs only for destructive or irreversible actions. Everything else happens inline or in panels you can dismiss. |
| P9 | **Musical, not technical** | Use musical language first (bars, beats, key, "brighter") and show technical detail (Hz, ms, dB) on hover or in the inspector. |

---

## 3. Users and core scenarios

### 3.1 Personas

- **The sketcher.** Has a melody in their head and 10 minutes. Needs sound within seconds and a way to capture the idea without "setting up."
- **The producer.** Builds full tracks in electronic, hip-hop or pop. Lives in loops, drums, samples and sound design, and needs speed and depth.
- **The songwriter.** Records voice and guitar and arranges around them. Needs solid recording, comping and an arrangement view with song sections.
- **The sound designer.** Spends hours inside synths and samplers. Needs deep modulation, resampling and sample editing.

### 3.2 Core scenarios (acceptance stories)

Each scenario must be possible end-to-end in v1 without leaving the application.

| ID | Scenario | Success criterion |
|---|---|---|
| S1 | **Cold start to sound.** Launch the app, play notes on the computer keyboard, hear a good-sounding instrument. | ≤ 3 s from launch, zero clicks. |
| S2 | **Capture the noodle.** Play for a while without recording, then decide that the last 8 bars were good. | One action ("Capture") makes a clip of the last phrase, tempo-detected if the transport was stopped. |
| S3 | **Beat in five minutes.** Build a drum loop from the built-in kit, add bass and chords, loop it. | Possible with the sketch grid, drum editor, piano roll and chord tool only. |
| S4 | **Chop a sample.** Drag in a vocal or break, slice it to pads, play it back rearranged. | Drag to the drum machine slices on transients automatically. Slices are editable. |
| S5 | **Design a sound.** Start from an init patch, build a pad with evolving modulation, save it as a preset. | Drag a modulator onto any knob. Preset is saved with tags and appears in the browser. |
| S6 | **Arrange the song.** Turn a set of loops into a 3-minute song with intro, verse, chorus and outro. | Drag scenes into the timeline, then use section markers to duplicate, move and reorder whole sections. |
| S7 | **Record and comp vocals.** Loop-record 5 takes and build one comp from the best phrases. | Take lanes, swipe-to-comp, crossfades applied automatically. |
| S8 | **Mix.** Balance levels, EQ, compress, use sidechain, send to reverb, automate a filter sweep. | All with built-in devices. Automation drawn or recorded. |
| S9 | **Master and export.** Bring the song to streaming loudness and export WAV, FLAC and MP3 plus stems. | Loudness meter (LUFS, true peak), limiter, one export dialog for everything. |
| S10 | **Try a variation.** Make a radical change, compare A/B with the earlier state, keep whichever is better. | Variations snapshot the whole project instantly. A/B switching is seamless during playback. |

---

## 4. Scope

### 4.1 In scope for v1.0

- Audio and MIDI sequencing: a clip grid (sketch) and a linear timeline (arrangement).
- Built-in instruments: subtractive/virtual-analog synth, wavetable synth, FM synth, multisample sampler, drum machine, granular sampler.
- Built-in effects: a complete mixing and mastering suite (see §7.10).
- A sample editor with non-destructive editing, slicing, warping and analysis.
- Audio recording with loop takes and comping.
- A mixer with buses, sends, sidechain, groups, plugin delay compensation and metering.
- Automation and a universal modulation system.
- CLAP and VST3 plugin hosting, both first-class.
- Note input from the computer keyboard (§6.6.1). MIDI hardware comes after v1.0 (§4.2).
- Export: WAV, FLAC, MP3, Ogg/Opus, stems, MIDI.
- Tempo sync with other apps and devices: Ableton Link and JACK transport.
- A factory library of presets, drum kits, samples, loops, wavetables and impulse responses (§7.21).
- Linux only (§9.5).

### 4.2 Planned after v1.0

- A modular "Patch" device (node-based synthesis and effects built inside the app).
- Scripting for MIDI generators and editing tools.
- Spectral editing (paint and remove in the spectrogram).
- **MIDI hardware**: MIDI keyboards and controllers, MPE controllers, MIDI learn, controller profiles (knobs following the selected device's macros), MIDI output to external instruments, MIDI clock, and control surfaces (Mackie Control, OSC, grid controllers). The engine's event model already carries MIDI and per-note expression data (§8.6.5), and hardware arrives as another live input source next to the computer keyboard (§7.16). It adds input and output plumbing, not new internals.
- Surround and immersive buses (the architecture supports N-channel buses from day one, see §8.6).
- LV2 hosting.
- Score/notation view.

### 4.3 Non-goals

- Video editing or scoring to picture (beyond a possible reference-video window later).
- Real-time network collaboration.
- macOS, Windows and mobile, for the foreseeable future (§9.5).
- Recreating the look or workflow of any specific existing DAW. We borrow proven ideas, not designs.

---

## 5. Core concepts and glossary

| Term | Definition |
|---|---|
| **Project** | One song or piece: tracks, clips, devices, media references, history and variations. |
| **Track** | A horizontal lane that holds clips and a device chain and feeds a mixer channel. Types: *Instrument*, *Audio*, *Bus*, *Return*, *Master*, *Folder*, *VCA*. |
| **Clip** | A container of musical content: *Note clip* (notes, per-note expressions, CC), *Audio clip* (a region of a sample plus edits and warp markers) or *Automation clip*. A clip can live in the sketch grid, on the timeline, or both (as linked instances). |
| **Scene** | A row in the sketch grid: a set of clips launched together. |
| **Section** | A named region of the timeline (Intro, Verse, ...). Sections are first-class: moving or duplicating a section moves everything inside it on every track, including automation. |
| **Device** | A processing unit in a track's chain: an instrument, effect, MIDI effect or plugin. |
| **Rack** | A device that contains parallel chains of devices (multiband, layered instruments, drum pads). |
| **Parameter** | Any value that can be automated or modulated. Stored normalized `0..1`, with a display mapping. |
| **Modulator** | A signal source (LFO, envelope, step sequencer, random, follower, MIDI, macro) that can be routed to any parameter with a depth. |
| **Macro** | A user-facing knob on a track or rack that drives any number of parameters. |
| **Automation** | Changes to a parameter's base value over time, drawn on the timeline. Modulation is applied *on top of* automation. |
| **Variation** | A named snapshot of the whole project state, switchable instantly. |
| **Capture** | Turning recently played (not recorded) MIDI or audio into a clip, after the fact. |
| **Media** | An immutable audio file the project references by content hash. |
| **Render plan** | The compiled, real-time-safe form of the project that the audio engine executes. |

---

## 6. User experience

### 6.1 Main window layout

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ Top bar: ◀▶ ■ ● ⟲  |  120.00 BPM  4/4  |  Key: A minor  |  ◉ Capture  | CPU ▮▮▯ │
├──────────┬───────────────────────────────────────────────────────┬───────────┤
│          │  [ Sketch ]  [ Arrange ]  [ Mix ]       (Tab cycles)   │           │
│ Browser  │                                                       │ Inspector │
│          │                 Main workspace                        │ (context: │
│ Sounds   │   Sketch grid  /  Timeline  /  Mixer                  │  clip,    │
│ Samples  │                                                       │  track,   │
│ Devices  │                                                       │  device,  │
│ Presets  │                                                       │  note)    │
│ Project  │                                                       │           │
│ Plugins  ├───────────────────────────────────────────────────────┤           │
│          │ Detail panel: editor for the current selection         │           │
│          │ (piano roll | drum editor | sample editor | devices)   │           │
└──────────┴───────────────────────────────────────────────────────┴───────────┘
  Status line: hints for the hovered control · key shortcut · background tasks
```

Rules:

- **Browser**, **Inspector** and **Detail panel** can each be collapsed with one key (`B`, `I`, `D`). Their sizes are remembered per view.
- **Focus mode** (`F11` or a double-click on any panel header) maximizes the panel under the mouse. The same action again restores the layout.
- The **Detail panel always follows the selection.** Select a note clip and it shows the piano roll. Select a track header and it shows the device chain. Select an audio clip and it shows the sample editor. You can *pin* it to stop it following.
- Panels can be torn off into separate windows for multi-monitor setups. The layout is saved per user and can optionally be saved per project.
- Every window sets a stable app ID and a descriptive title (`Musicer — Plugin: <name>`), so tiling Wayland compositors and X11 window managers can match them with window rules, for example to float plugin windows.

### 6.2 Views

#### 6.2.1 Sketch view (clip grid)

- Columns are tracks and rows are scenes. Each cell is an empty slot or a clip.
- Clicking a clip launches it. Launches are **quantized** (default: 1 bar, can be set per clip). Clicking a scene launches the whole row.
- Clips loop independently and can have different lengths (polymeter is allowed and encouraged).
- **Follow actions** per clip: next, previous, random, any, return to first, with probability and repeat count.
- An empty slot on an armed track records when clicked. Recording length is open-ended, or fixed (1/2/4/8 bars) with auto-launch on completion.
- **"Arrange from performance"**: while the transport runs, launches can be recorded into the timeline, so a jam becomes an arrangement.
- Drag a clip, or a whole scene, from the grid to the timeline. By default this makes **linked instances**: edit one and the others change too. Alt-drag makes an independent copy.

#### 6.2.2 Arrange view (timeline)

- Track headers sit on the left (name, color, mute/solo/arm, a mini meter, and a collapsed device summary). Lanes are on the right.
- A **section lane** sits at the top. Sections are colored, named regions. Selecting a section header selects everything inside it. Dragging moves the section and closes or opens gaps (ripple). Alt-drag duplicates the section.
- Also at the top: a **marker lane**, a **tempo lane** and a **time-signature lane**. These are collapsible.
- Each track can expand into **automation lanes** and **take lanes**.
- **Arrangement overview**: a thin minimap of the whole song sits above the timeline. Drag in it to scroll or zoom.
- **Smart tool**: one tool whose action depends on where you point. Clip body moves, clip edges trim, top corners fade, the top edge sets clip gain, the lower half of an empty lane draws a clip, and Alt splits. Dedicated tools (draw, split, erase, mute) are available but optional.
- Snapping is adaptive to zoom (it snaps to the visible grid). Holding `Shift` while dragging bypasses it. Snap targets include grid, clip edges, markers, transients and the playhead.

#### 6.2.3 Mix view

- Vertical channel strips with an input/output selector, insert device slots (compact list), sends, pan, width, a fader, meters, mute/solo/arm/monitor, color and name.
- Group (folder) tracks fold their children.
- Each strip has a **mini-EQ curve** and a **gain reduction** indicator, so you can read the state of the mix at a glance.
- A routing overview (graph mode) shows every track, bus, send and sidechain as nodes and edges. Edges are editable: drag from an output to an input.

### 6.3 Detail panel editors

| Selection | Editor |
|---|---|
| Note clip | Piano roll (§7.4), or the drum editor (§7.5) if the track's instrument is a drum machine. Switchable. |
| Audio clip | Clip-level sample editor (§7.7): gain, fades, warp markers, transpose, reverse, slices. |
| Track | Device chain: devices laid out horizontally, each with its main controls. Modulators are shown under the device that owns them. |
| Device | That device expanded to its full interface. |
| Media in the browser | Sample editor in *file mode* (preview, trim, analyze, then drag the selection out as a clip). |

### 6.4 Interaction conventions (global)

These conventions apply in **every** editor and are not negotiable.

| Gesture | Meaning |
|---|---|
| Click | Select |
| Double-click empty space | Create (note, clip, automation point, device slot) |
| Double-click object | Open or edit (clip → detail editor, device → expand, parameter → type a value) |
| Drag | Move or adjust |
| `Alt`+drag | Duplicate (objects). Reset to default (parameters, with a double-click as alternative). |
| `Shift`+drag | Fine adjustment / bypass snap / constrain axis |
| `Ctrl`+click | Add to or remove from the selection |
| `Ctrl`+drag on a parameter | Set modulation depth instead of the base value |
| Right-click | Context menu. Every entry shows its keyboard shortcut. |
| Mouse wheel | Scroll. `Ctrl`+wheel zooms horizontally, `Alt`+wheel zooms vertically. Wheel over a parameter adjusts it if "wheel adjusts" is enabled. |
| `Space` | Play/stop, global (works even with text fields focused if they are empty) |
| `Esc` | Cancel the current drag or operation, then clear the selection |

Every parameter control (knob, slider, field) supports:

- Drag (vertical, with `Shift` for fine control), wheel, typed entry, and keyboard arrows when focused.
- Units in typed entry: `-6db`, `2k` (Hz), `1/8` (sync), `C4` (pitch).
- A right-click menu: *Automate*, *Modulate with...*, *Map to macro*, *Reset*, *Copy value*, *Paste value*.
- A ring that shows modulation depth and live modulated value, animated.

### 6.5 Creativity features

These features are the core of the product and are first-class, not extras.

#### 6.5.1 Retrospective capture

- The engine keeps a **ring buffer of all live note input** (always: default 10 minutes, configurable) and, optionally, **audio input from armed tracks** (default 2 minutes, configurable, limited by memory).
- **Capture** (`Ctrl+Shift+R` or the top-bar button) creates a clip from the most recent playing:
  - If the transport was running: the clip is aligned to the timeline and loop-length-detected.
  - If the transport was stopped: tempo is estimated from the played material. The project tempo is set to match (if the project is empty) or the clip is fitted to the project tempo (otherwise). Phrase boundaries are detected from gaps in the playing.
- A **capture history** popover lists the last N captured phrases with mini previews. Drag any of them into the project.

#### 6.5.2 Variations and branching history

- **Undo history is a tree.** Undoing and then making a new edit creates a branch instead of throwing the redo path away. A history panel shows the tree with timestamps and plain-language labels ("Moved 4 notes", "Changed Cutoff on Bass"). Click any node to go to that state.
- **Variations** are named snapshots of the whole project. Making one is instant (structural sharing, §8.4). Switching between variations during playback is seamless: the engine crossfades over 10 ms if the device graph changes.
- **A/B mode**: two variations are pinned to A and B, and one key toggles between them in sync with playback, with optional loudness matching.
- **Device-level A/B**: every device has A/B states and a "compare to saved preset" toggle.

#### 6.5.3 Harmonic tools

- The project has a **key and scale** (it can change over time on a key lane). They drive:
  - Highlighting of in-scale rows in the piano roll, with an optional *fold to scale* view.
  - **Scale lock** for drawing, dragging and live note input. Incoming notes can be snapped, filtered or remapped (white keys to scale).
  - Suggestions in the chord tool.
  - Browser previews: melodic loops are transposed to the project key.
- **Chord tool**: a palette of diatonic chords for the current key (I, ii, iii... with names), plus borrowed and secondary chords on request. Click to audition. Drag or paint into the piano roll. Voicing options include inversion, spread, drop-2 and voice leading (minimum movement from the previous chord).
- **Chord track** (optional lane): the chord progression of the song. Note clips can *follow* the chord track (re-voice automatically when chords change), which is useful for bass lines and arpeggios.
- **Strum**, **arpeggiate** and **humanize** as editing operations on notes, not just as real-time effects.

#### 6.5.4 Generators and controlled randomness

- **Euclidean rhythm** generation in the drum editor and piano roll (hits, steps, rotation).
- **Note probability**, **condition** (play on the 1st of 4 loops, not on the 2nd, only if the previous note played, fill) and **ratchet** (repeat N times within the step) per note.
- **Mutate**: apply a seeded random variation to selected notes (pitch within scale, timing, velocity, length, density) with strength control. Each mutation is one undoable step. "Mutate again" (`Ctrl+M`) tries a new seed, and you can step back through the seeds.
- **Randomize device**: every built-in device has a randomize button with per-section locks (randomize oscillators, keep the filter). The result is always level-normalized to avoid ear damage.
- **MIDI effects** (real-time, non-destructive): arpeggiator, chord, scale, note echo, velocity curve, random, note length, pitch, MIDI-to-CC. Any MIDI effect's output can be *printed* to a clip.

#### 6.5.5 Resampling and bouncing

- **Bounce in place**: render a clip, a selection or a track (with or without effects) to audio. The original is kept, hidden and restorable.
- **Freeze**: render a track to save CPU. Its parameters become read-only until unfrozen. Freeze happens in the background.
- **Resample track**: a track whose input is any other track or the master. Recording into it is the classic resampling workflow.
- **Drag device output to browser**: renders N bars of the current sound as a new sample in the library.

#### 6.5.6 Instant gratification details

- The default template contains: one instrument track with the subtractive synth (a pleasant patch), one drum track with a kit, one return with reverb, one return with delay, and a master limiter set to a safe level. The first instrument track is armed. Templates can be edited.
- Dragging a sample onto:
  - an empty area → a new audio track with the clip
  - an instrument track → a sampler with the sample mapped across the keyboard
  - a drum pad → assigns it to that pad
  - the drum machine body → slices it across pads
  - a sampler zone → replaces that zone
- **Browser auditioning** plays in sync with the transport, in key, through the selected track's effects (optional).
- **Tap tempo** and a **metronome** with count-in and per-beat accent options.

### 6.6 Keyboard and command palette

- **Command palette** (`Ctrl+K`): fuzzy search over every command, device, preset, track and setting. Results show their shortcut. Recently used commands rank higher.
- **Every command can be rebound.** Keymaps are stored as TOML. Built-in presets ship with the app. Conflicts are detected and shown.
- **Contextual keys**: keys mean the same thing everywhere when it makes sense (`Ctrl+D` duplicates in every editor, `0` toggles mute on the selection, `S` solos, `R` arms).
- **Computer keyboard as instrument**: see §6.6.1. In play mode, single-key shortcuts take `Alt` (`Alt+R`, `Alt+S`, `Alt+0`...), so every command stays reachable.
- A **shortcut overlay** (hold `?` or `Ctrl+/`) shows the keys that apply to the panel under the mouse.

Core default bindings (indicative):

| Action | Key |
|---|---|
| Play / stop | `Space` |
| Play from selection | `Shift+Space` |
| Record | `R` (with transport) / `F9` |
| Capture | `Ctrl+Shift+R` |
| Loop on/off | `L` |
| Loop to selection | `Ctrl+L` |
| Cycle views | `Tab` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Duplicate | `Ctrl+D` |
| Split at playhead/cursor | `Ctrl+E` |
| Consolidate selection to clip | `Ctrl+J` |
| Quantize | `Q` |
| New variation | `Ctrl+Alt+V` |
| Toggle A/B | `Ctrl+Alt+B` |
| Command palette | `Ctrl+K` |
| Play mode on/off | The key left of `1` (`` ` `` on US layouts) |

#### 6.6.1 Computer keyboard as instrument (play mode)

The computer keyboard is Musicer's note input. It uses the two-row layout known from trackers: two letter rows are the white keys, and the row above each is the black keys.

```
  2   3       5   6   7       9   0       =      black keys
Q   W   E   R   T   Y   U   I   O   P   [   ]    white keys
C   D   E   F   G   A   B   C   D   E   F   G    from base octave + 1

  S   D       G   H   J       L   ;              black keys
Z   X   C   V   B   N   M   ,   .   /            white keys
C   D   E   F   G   A   B   C   D   E            from base octave
```

**Note map**

- **Physical positions, not characters.** Keys are read as physical key codes, so the map is in the same place on every layout (QWERTY, QWERTZ, AZERTY, Nordic...). Labels shown on screen come from the active XKB layout. On a Nordic layout, for example, the `[` position shows `Å`.
- **Range**: the lower row starts at C of the base octave (default C3 = MIDI 48, with middle C = C4 = 60). The upper row starts one octave higher. Together they span C3–G5, and the rows overlap on C–E so either hand can play there.
- **Octave**: `←` / `→` shift both rows down or up by an octave, limited so that every note stays within MIDI range. Held notes keep their pitch and release correctly after a shift.
- **Velocity**: the computer keyboard isn't touch-sensitive, so velocity is a setting. `↓` / `↑` step through 8 levels (16 to 127, default 100). The current level is shown in the top bar. An optional *velocity spread* (±0–20, seeded) makes repeated notes less mechanical.
- **Sustain**: holding `Shift` acts as a sustain pedal.
- **Key repeat**: operating-system auto-repeat is ignored. Holding a key holds the note.
- **Chords**: you can play as many keys at once as the keyboard reports. Many keyboards drop certain 3- and 4-key combinations (hardware ghosting). The on-screen overlay shows which keys registered, so a missing note is never a mystery.
- **Scale lock** applies (§6.5.3). In *remap* mode the white-key rows play only notes of the current scale, so every key is in key.
- **Free keys**: positions with no note (`1`, `4`, `8`, `-`, `A`, `F`, `K`, `'`) do nothing in play mode, so a slip never triggers a command.

**Play mode**

- Toggle play mode with the key left of `1` or the keyboard button in the top bar. **It is on by default**, so S1 works with zero clicks.
- In play mode, unmodified character keys play notes. Arrow keys control octave and velocity. Everything with `Ctrl` or `Alt`, plus `Space`, `Tab`, `Enter`, `Esc`, `Backspace`, `Delete` and the function keys, keeps its command meaning. Single-key shortcuts take `Alt`.
- A focused text field always wins: keys type text, and held notes are released.
- Play mode is always visible: the top-bar button is lit and the status line reads "Play mode: keys play notes".
- **Stuck notes are impossible by design**: losing window focus, focusing a text field or leaving play mode releases every held note.

**Where the notes go**

- Notes go to armed tracks. **Arm follows selection** (default on): selecting an instrument track arms it, so you click a track and play. Ctrl-click the arm buttons to layer several tracks.
- The computer keyboard is a live input source called "Computer keyboard" in track input selectors. It is recorded, captured (§6.5.1) and step-input (§7.4) exactly like any other note input will be.
- **On-screen keyboard** (`Ctrl+Shift+K`): a strip in the detail panel showing a piano with the key labels on it, held keys lit, and the current octave and velocity. In play mode the piano roll's keyboard also shows key labels.
- **Pad layout** (optional, off by default): on drum machine tracks, a 4×4 grid `1 2 3 4` / `Q W E R` / `A S D F` / `Z X C V` that matches the on-screen pad grid, with `Z` as pad 1 and `←` / `→` switching banks.

### 6.7 First run and learning

- First launch asks one question only: the audio device (with a test tone and automatic latency measurement). Everything else uses defaults. Play mode is on and the first instrument track is selected, so the computer keyboard plays straight away.
- First launch also runs a **real-time system check**: permission for real-time scheduling (rtkit or `rtprio` limits), the memory-lock limit, the CPU frequency governor, PipeWire quantum settings and the kernel preemption model. Problems are listed with plain-language explanations and copyable fixes. The check never blocks startup and can be rerun from the preferences.
- **No tutorial walls.** Instead, use contextual *hint cards* the first time a feature is visible, which can be dismissed and turned off globally.
- **Hover help**: the status line describes whatever is under the mouse, including its shortcut. Holding `F1` over a control opens its documentation page in an in-app help panel (offline, bundled).
- Demo projects ship with the app to show workflows.

### 6.8 Visual design and accessibility

- **Rendering**: GPU-accelerated, resolution independent, crisp at any scale factor. Interface scale from 75% to 250%.
- **Themes**: dark (default), light and high-contrast. Themes are TOML files with color tokens, and users can edit them.
- **Color**: tracks get colors from a palette tested for color vision deficiencies. Meaning is never carried by color alone (mute = icon and color, clipping = color and indicator text).
- **Motion**: meters and modulation animations run at display refresh. A "reduced motion" setting turns off non-essential animation.
- **Screen readers**: the UI exposes an accessibility tree via AccessKit. Every control has a role, a label and a value. All views can be navigated with the keyboard alone.
- **Typography**: one UI font with tabular numerals for counters and values. Minimum 11 px at 100% scale.
- **Density**: a "compact" and a "comfortable" density setting.

---

## 7. Functional specification

### 7.1 Transport and timing

- Play, stop, record, loop, punch in/out, return to start, and "return to where play started" on stop (optional).
- **Tempo**: 20–999 BPM with 0.01 precision. A **tempo map** supports step changes and linear and curved ramps.
- **Time signature map**: any numerator/denominator. Changes at bar lines.
- **Timeline position display**: bars.beats.ticks, minutes:seconds.ms, samples, or SMPTE timecode. Two displays at once.
- **Metronome**: separate output routing, custom sounds, accent, count-in of 0/1/2/4 bars, "only during record."
- **Groove**: global swing plus groove templates (extractable from any clip, audio or MIDI). Grooves apply non-destructively per clip with strength.
- **Sync**: Ableton Link (tempo, beat and phase with other apps and devices on the local network, off by default) and JACK transport (follow or lead). MIDI clock comes with MIDI hardware (§4.2).

### 7.2 Tracks and routing

| Type | Content | Audio | Notes |
|---|---|---|---|
| Instrument | Note clips | Generated by the instrument | MIDI effects → instrument → audio effects |
| Audio | Audio clips | Clip playback + input | Mono, stereo or N-channel |
| Bus (Group) | Child tracks | Sum of children | Folder and bus in one. The bus can be disabled to make it a pure folder. |
| Return | None | Fed by sends | Pre/post-fader sends |
| Master | None | Final sum | One per project |
| VCA | None | None | Controls the gain of assigned tracks without summing |
| Resample | Audio clips | Input = any track or master | Convenience preset of an audio track |

- **Routing**: any track output → any bus or hardware output. Any track → any device's sidechain input. Feedback loops are rejected with an explanation (except through an explicit "feedback send" device that inserts one block of delay; later).
- **Sends**: unlimited per track, pre-fader, post-fader or post-pan. Send levels can be automated.
- **Mute/solo**: solo-in-place, solo-safe for returns, exclusive solo (Ctrl-click), mute/solo latch. *Listen* solo (pre-fader monitoring) for later.
- **Monitoring**: Auto (monitor when armed and not playing back), In, Off.
- **Channel config**: tracks are mono or stereo. Buses carry N channels (stereo in v1 UI, N-channel in the engine).
- **Pan laws**: -3 dB (default), -4.5 dB, -6 dB, 0 dB. Stereo tracks have balance or dual-pan modes.

### 7.3 Clips

Common clip properties: name, color, start/end, loop on/off, loop region, offset, launch quantize, follow actions, gain, mute, groove, linked-instance identity.

**Note clip**
- Notes: pitch (0–127 plus a fine offset in cents), start, length, velocity (0–1, high resolution), release velocity, probability, condition, ratchet, mute, color.
- **Per-note expressions** (MPE / CLAP note expressions): pitch bend, pressure, timbre (CC74), pan, volume, as curves per note.
- CC lanes, pitch bend, channel pressure, program change.
- Clip envelopes: per-clip modulation curves for any parameter on the track, looping with the clip or unlinked (its own length, for polyrhythmic modulation).

**Audio clip**
- References media (by content hash) plus a region (start/end in the source).
- Non-destructive edit list: gain, fades (curve shape), reverse, transpose (semitones/cents), warp mode and warp markers, slices.
- Warp modes: *Off* (resample, changes pitch with tempo), *Beats* (transient-segmented, best for drums), *Tonal* (phase vocoder, transient-preserving, for melodic material), *Texture* (granular, for pads and creative use), *Repitch* (varispeed tied to tempo).
- Tempo and key detection on import (§7.7.5). The user can override.

**Automation clip**
- Automation curves for parameters, used in the sketch grid (for example, a filter sweep that launches with a scene).

**Linked instances**
- Clips in the grid and on the timeline can share content. The UI shows linked clips with a link badge. *Make unique* breaks the link.

### 7.4 Piano roll

- Vertical keyboard on the left (click to audition, drag to select a pitch range). Optional drum-name mapping.
- Tools: select/move, draw (click to place, drag for length), paint (drag across to place repeated notes on the grid), erase, split, glue, velocity paint, mute.
- **Scale highlighting** and **fold modes**: fold to scale, fold to used notes.
- **Ghost notes**: show notes from other clips (same track or chosen tracks) faintly, to write harmony against.
- **Lanes below**: velocity (bars, drag to draw ramps), release velocity, probability, per-note expressions (select a note to edit its curve), CC, pitch bend. Lanes are added from a menu and remembered per track.
- **Note operations** (menu, shortcut, palette): quantize (grid, strength, swing, start/end/both, iterative), legato, fix length, reverse, invert (around pitch), transpose (chromatic/diatonic), double/halve speed, strum, arpeggiate, humanize, chordify, split chords to voices, randomize/mutate, consolidate, insert/delete time.
- **Step input**: with the transport stopped, playing a note key (§6.6.1) inserts a note at the cursor and advances by the grid. Chords are recognized. `Enter` adds a rest (moves on one step without a note), `Backspace` deletes the previous step, and clicking places the cursor.
- **Overdub and replace** recording modes. Loop recording can merge or make take lanes (setting).
- **Multi-clip editing**: select several clips and edit them together, with clips colored distinctly and an active clip.
- **Note color modes**: by velocity, pitch class, channel, clip, or scale degree.
- **Fit**: `Z` zooms to the selection, double-click the ruler to fit the clip.

### 7.5 Drum editor (step sequencer)

- Used for drum-machine tracks (and optionally any track). Rows are pads or notes, and columns are steps.
- Variable step resolution (1/4 down to 1/64, plus triplets and dotted) and **per-row length**, so polymeter is possible.
- Click a step to toggle it. Drag vertically on a step to set velocity. Per-step probability, condition, ratchet, nudge (micro-timing offset) and per-step parameter locks (any pad parameter can be set per step, for example a different pitch or decay).
- Row controls: mute, solo, row length, row swing, euclidean generator, randomize row, shift left/right.
- The same data is a note clip underneath. The drum editor and piano roll are two views of one clip.

### 7.6 Audio clips and warping

- Clip waveforms render from cached multi-resolution peak files (§8.12), with gain changes and fades reflected live.
- **Warp markers**: auto-generated from beat detection on import. Drag a marker to stretch time. Double-click a transient to make it a marker. Markers snap to the grid when moved with snap enabled.
- **Clip transpose** is independent of warping in the *Tonal* and *Texture* modes. Formant preservation is available in *Tonal*.
- **Quantize audio**: snap warp markers to the grid (with strength).
- **Slice to new MIDI track**: create a sampler/drum machine with slices and a note clip that plays them back in order.
- **Audio to MIDI**: monophonic melody (pitch tracking), drums (onset + classification into kick/snare/hat), polyphonic (best-effort harmony detection, after v1).
- **Crossfades**: overlapping clips on one lane crossfade automatically, with an editable fade curve and length.

### 7.7 Sample editor

The sample editor works in two contexts: **clip mode** (editing an audio clip's edit list) and **file mode** (editing media from the browser, which creates new media on commit).

#### 7.7.1 Display
- A waveform with smooth zoom from the whole file to individual samples, rendered as a sample-dot line at extreme zoom.
- Stereo display (L/R, or mid/side), an optional **spectrogram** view or overlay (linear/log/mel frequency scale), and an RMS overlay.
- Rulers in time, bars/beats (if a tempo is known) and samples. A zero-crossing indicator.

#### 7.7.2 Selection and navigation
- Drag to select. Selections can snap to zero crossings, transients, grid or slice boundaries.
- Tab moves the selection edge to the next transient.
- **Loop preview of the selection** with a configurable crossfade, to find loops by ear.

#### 7.7.3 Operations (all non-destructive until committed)
- Trim/crop, delete, silence, insert silence.
- Gain (fixed or drawn envelope), normalize (peak / RMS / LUFS), fade in/out with curves (linear, exponential, logarithmic, S-curve, equal power).
- Reverse, invert polarity, DC offset removal.
- Pitch shift and time stretch with mode selection (§7.3).
- Resample to rate, change bit depth with dither (on export or commit).
- Mono/stereo conversion, swap channels, mid/side encode/decode.
- **Process with device**: apply any built-in or plugin effect to the selection (offline render, preview first).
- **Loop tools**: set loop points, auto-find loop (correlation search near a selection), crossfade loop (makes a seamless loop using a crossfade of configurable length and shape).

#### 7.7.4 Slicing
- Slice modes: by transient (sensitivity slider, live preview of slice lines), by grid (beat divisions, if a tempo is known), equal divisions, manual.
- Slices can be moved, added, deleted and auditioned (click to play each).
- Export slices to: drum machine pads, sampler keyzones, separate files, or a new note clip that plays them.

#### 7.7.5 Analysis
- Tempo detection (onset strength + autocorrelation, with confidence and half/double options).
- Key detection (chroma + key profiles).
- Onset/transient detection, pitch tracking (pYIN), loudness (integrated LUFS, short-term, true peak), spectrum.
- Analysis runs in the background on import and is cached by media hash.

#### 7.7.6 Committing
- "Commit" renders the edit list into **new** media (originals are never modified). The clip is repointed. Old media is kept until garbage-collected on save (with "collect and save" options).

### 7.8 Recording

- Arm multiple tracks and record them together. Input selection per track (hardware channel(s), another track, resample from master).
- **Latency compensation** for recording using the measured round-trip latency (automatic measurement with a loopback test, or manual offset).
- **Punch** in/out with pre-roll and post-roll.
- **Loop recording** creates **take lanes**. Comping: swipe across a take lane to choose that region. The comp lane is shown on top, with automatic crossfades at comp boundaries (default 10 ms equal-power, editable).
- MIDI loop recording: overdub (merge), replace, or new take.
- **Input monitoring with effects** at the device's latency. A "low-latency monitoring" toggle bypasses latency-inducing plugins on armed tracks.
- Recording format: 32-bit float WAV (default) or 24-bit WAV. Files are written to the project's media folder through a dedicated disk-writer thread (§8.3). The recorder pre-allocates and never blocks the audio thread.
- **Recovery**: if the app crashes during recording, the partially written file is recovered on next launch (the WAV header is fixed up).

### 7.9 Built-in instruments

All built-in instruments share:

- Polyphony settings (voices, voice stealing mode: oldest/quietest/same-note), mono, legato, glide (time/rate, always/legato only).
- Per-note expressions (pitch bend, pressure, timbre) from note clips, with configurable bend range. MPE controllers can drive the same paths once MIDI hardware arrives (§4.2).
- Per-voice and global modulation (§7.11).
- A preset system with tags, favorites, random, and init.
- An output stage with level, pan, and an optional soft clipper.
- A "Character" macro panel with 8 macros pre-mapped in every factory preset.
- Oversampling options (1x/2x/4x) where aliasing matters. Live = 1x/2x, render = 2x/4x (configurable).

#### 7.9.1 Subtractive synth ("Analog")
- 3 oscillators + sub + noise. Waveforms: saw, square/pulse (PWM), triangle, sine, and morphable shape. Anti-aliased with PolyBLEP/BLAMP or minBLEP.
- Per-oscillator: octave, semi, fine, level, pan, phase (free/reset), sync (hard sync to osc 1), FM/ring from osc 1, unison (up to 16 voices with detune, spread, blend).
- 2 filters, serial/parallel/split routing. Types: ladder (12/24 dB, with drive), state-variable (LP/HP/BP/notch/peak), comb, formant. Key tracking, envelope amount, drive.
- 3 envelopes (ADSR with curves, plus optional delay and hold), 2 LFOs (shapes, sync, retrigger modes, fade-in), and a mod matrix.
- Analog drift amount (per-voice slight random pitch and filter variation).

#### 7.9.2 Wavetable synth ("Table")
- 2 wavetable oscillators + sub + noise. Up to 256 frames per table, frame interpolation, and mip-mapped band-limited playback.
- Wavetable import (WAV with frame size detection, single-cycle folders), creation from any audio sample (resynthesis via FFT into N frames), and a **drawing editor** (draw a single cycle, harmonics editor, morph between keyframes).
- Warp modes per oscillator: bend, sync, mirror, PWM-style, FM from the other oscillator, phase distortion, quantize (bit), formant.
- The same filter, envelope and LFO section as the subtractive synth.

#### 7.9.3 FM synth ("FM6")
- 6 operators, each a sine (with optional additional waveforms) with ratio/fixed frequency, level, its own envelope (multi-stage: DAHDSR with curves), velocity and key scaling.
- Algorithm presets plus a free **routing matrix** (any operator can modulate any other, with self-feedback).
- Global filter, LFO and pitch envelope. Visual feedback shows the algorithm as a graph.

#### 7.9.4 Sampler ("Sampler")
- **Multisample zones**: key range, velocity range, root key, fine tune, round-robin groups, random groups, crossfades between velocity layers.
- Drag several files at once: auto-map by detected pitch (from analysis or filename such as `Piano_C4.wav`).
- Per-zone: start, end, loop (forward, ping-pong, reverse, with crossfade), and playback mode (one-shot, gate, loop-until-release, then release).
- Time-stretch playback (warp modes from §7.3) for tempo-synced loops on a key.
- Filter, amp and modulation section shared with the synths.
- Import of SFZ (core opcodes) and simple folder layouts. Disk streaming for large libraries (preloads the attack portion of each zone, §8.12).

#### 7.9.5 Drum machine ("Drums")
- 16 pads per bank, 8 banks (128 pads). Each pad is either a **sample voice** (mini sampler: start, end, pitch, envelope, filter, reverse) or a **synth voice** (kick, snare, hat, tom, clap, noise, and an FM percussion generator).
- Choke groups, per-pad output (to separate mixer channels, optional), per-pad effect chain (each pad is a chain in a rack).
- Velocity layers and round-robin per sample pad.
- Pad grid UI: drag samples in, click to audition, drag pad to pad to swap or (with Alt) copy.

#### 7.9.6 Granular sampler ("Grain")
- Source: any sample (or live input, after v1). Grain parameters: position, spray, size, density, pitch, pitch spread, pan spread, envelope shape, direction (forward/reverse/random), freeze.
- Up to 4 grain streams. Position can be scanned with an LFO or played from the keyboard.

### 7.10 Built-in effects

All effects have dry/wet (where meaningful), input/output gain, bypass, A/B and presets. Dynamics and filters support a sidechain input. Effects with latency report it for compensation.

| Category | Device | Key features |
|---|---|---|
| EQ | **EQ** | Up to 24 bands. Bell, shelves, cut (6–96 dB/oct), notch, tilt, band-pass. Per band: stereo/mid/side/left/right, dynamic mode (threshold, ratio, attack, release). Zero-latency (minimum phase), natural phase, or linear phase. Real-time spectrum analyzer with pre/post overlay and sidechain overlay. Drag bands on the graph. Solo a band to listen. |
| Dynamics | **Compressor** | Threshold, ratio, knee, attack, release (incl. auto), makeup (incl. auto-gain), lookahead, RMS/peak detection, character modes (clean, vintage-style opto, vintage-style FET, bus glue), sidechain with filter, mix. Transfer curve and gain-reduction history display. |
| | **Limiter** | True-peak (oversampled) brickwall, lookahead, release, ceiling, stereo link, character. Loudness meter integrated. |
| | **Gate / Expander** | Threshold, range, hysteresis, attack/hold/release, sidechain, lookahead. |
| | **Transient shaper** | Attack, sustain, output. |
| | **Multiband dynamics** | 3–4 bands with Linkwitz-Riley crossovers. Per band: compress up/down and expand. |
| | **De-esser** | Split-band, frequency, threshold, listen mode. |
| Saturation | **Drive** | Tape, tube, diode, hard/soft clip, foldback, rectify. Pre/post tone, oversampling. |
| | **Bitcrusher** | Bit depth, sample-rate reduction, jitter. |
| Modulation | **Chorus / Ensemble**, **Flanger**, **Phaser**, **Tremolo / Auto-pan**, **Ring modulator**, **Frequency shifter** | Sync options, stereo spread. |
| Time | **Delay** | Stereo, ping-pong, tape mode (wow/flutter, saturation), filter in feedback, sync, freeze, ducking. |
| | **Reverb** | Algorithmic (feedback delay network). Room/hall/plate/spring modes, pre-delay, size, decay, damping, diffusion, modulation, early/late balance, freeze. |
| | **Convolution reverb** | Load any impulse response (with bundled IRs), stretch, pre-delay, EQ. Partitioned FFT convolution, zero-latency mode. |
| Filters | **Filter** | The synth filter types as an effect. Envelope follower and LFO built in. |
| Pitch | **Pitch shifter** | Real-time, with formant option. |
| | **Vocoder** | Carrier from sidechain or internal, band count, formant shift. |
| Utility | **Utility** | Gain, pan, width (including mono below frequency), phase invert per channel, channel swap, DC filter. |
| | **Volume shaper** | Drawn, tempo-synced gain curve (for pumping effects) with sidechain trigger option. |
| | **Tuner**, **Spectrum analyzer**, **Oscilloscope**, **Loudness meter**, **Phase/correlation meter** | Analysis devices with large displays. |
| Racks | **Audio rack**, **Instrument rack**, **MIDI rack** | Parallel chains, multiband split mode (in audio racks), key/velocity zones (in instrument racks), chain selector, and 8–16 macros. |

**Reference track**: a special track that bypasses the master chain for A/B comparison, with automatic loudness matching.

### 7.11 Modulation system

This is the backbone of the sound design workflow.

- **Sources**: LFO (shapes plus drawable, sync, retrigger), envelope (ADSR / multi-stage drawable), step sequencer (up to 64 steps, glide, sync), random (sample-and-hold, smooth, with seed), envelope follower (from any audio, including sidechain), MIDI sources (velocity, release velocity, key, aftertouch, pressure, timbre, mod wheel, any CC, pitch bend), macros, and math (combine two sources: add, multiply, min, max, crossfade).
- **Targets**: any parameter of any built-in device. CLAP plugin parameters that support modulation get non-destructive modulation. Other plugin parameters get modulation via automation-like value writes.
- **Assignment**: drag a modulator's handle onto a parameter, or `Ctrl`+drag the parameter to set depth for the selected modulator. Depth is bipolar. Each modulation route also has an optional curve and a polarity.
- **Scope**: modulators live on a device (local), a rack (shared by chains) or a track (shared by all devices on the track). Modulators inside an instrument are **per-voice** (polyphonic). Track-level modulators are **global** (monophonic) and can be retriggered by notes.
- **Visualization**: a modulated parameter shows a ring for depth and a live indicator of its current value. Hovering over a modulator highlights all its targets, and hovering over a parameter highlights its sources.
- **Evaluation rate**: per-voice modulation at control rate (every 16 samples by default, smoothed), with audio-rate modulation for selected targets (oscillator pitch/FM, filter cutoff) as a per-route option.

### 7.12 Automation

- Any parameter of any device, the mixer (volume, pan, sends, mute) and plugin parameters can be automated.
- **Drawing**: click to add points. Each segment has a curve (linear, exponential, S-curve, step, hold). Drag a segment to bend its curve. A pencil tool draws freehand (simplified to points by the Ramer-Douglas-Peucker algorithm). Shape-draw tools draw sine, triangle, square, saw and random over a selection, synced to the grid.
- **Recording modes**: read, touch (records while you hold the control), latch (records from touch until stop), write (overwrites everything). The global arm button for automation is separate from the record arm.
- **Editing**: select points, move, scale (vertical and horizontal, with handles on the selection box), copy/paste, thin, and "lock to clip" (automation moves with clips).
- **Automation follows sections**: moving a section moves its automation.
- **Override state**: if a parameter is changed by hand during playback of automation, the parameter enters "overridden" state (shown clearly) until "re-enable automation" (one key).

### 7.13 Mixer details

- **Faders**: dB scale from -∞ to +6 dB (gain range +12 dB via the utility device). Sample-accurate ramps (no zipper noise) for all gain changes.
- **Meters**: peak + RMS (or LUFS momentary, configurable) per channel, with peak hold and clip indicator. The master has a loudness meter (integrated, short-term, momentary, LRA, true peak) and a correlation meter.
- **Plugin delay compensation** (PDC): automatic across the whole graph, including sends and sidechains. Reported in the track inspector.
- **Track delay**: manual positive or negative offset per track in ms or samples.
- **Mix snapshots**: part of variations (§6.5.2).
- **Gain staging helper**: "auto-level" analyzes a track's playback and sets the input trim to a target RMS.

### 7.14 Browser and library

- Categories: *Sounds* (instrument presets), *Drums* (kits and one-shots), *Samples*, *Loops*, *Devices*, *Presets* (effect presets), *Plugins*, *Project* (media used in this project), *Places* (user folders, watched for changes).
- **Search**: instant, fuzzy, over names, tags, folders and analysis data (search "128 bpm A minor loop").
- **Tags**: auto-tags from analysis (tempo, key, type: one-shot/loop, category guess: kick/snare/bass/pad) plus user tags. Favorites and color labels.
- **Similar sounds**: rank samples by audio feature similarity to a chosen sample (MFCC plus spectral features, after v1 if needed).
- **Preview**: click to play. Arrow keys move and auto-preview. Previews sync to tempo and key (§6.5.6). Preview volume is separate.
- **Library index**: SQLite database (§8.15) with background scanning and file watching. Scanning never blocks the UI.

### 7.15 Plugin hosting

- **Formats**: CLAP and VST3, both first-class in v1. Instrument, effect and note-effect plugin types (VST3 MIDI effects via event buses).
- **Search paths**: CLAP: `~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap` and `$CLAP_PATH`. VST3: `~/.vst3`, `/usr/lib/vst3`, `/usr/local/lib/vst3`. Users can add folders.
- **Bridged Windows plugins**: Windows plugins bridged with yabridge appear as ordinary Linux VST3 or CLAP plugins. They are part of the compatibility matrix (§10) and get longer scan timeouts.
- **Scanning**: in a separate process with a timeout per plugin. Crashing plugins are blacklisted with a visible "retry" option. A cache keyed by file path, modification time and size.
- **Plugin windows**: native editor windows (embedded or floating). A generic parameter UI when a plugin has no editor.
- **Features**: parameter automation (both formats), non-destructive parameter modulation (CLAP), note expressions (CLAP and VST3), polyphonic modulation (CLAP), sidechain inputs, multiple outputs (routed to new mixer channels on request), state save/restore, presets (format-native and our own), latency reporting (PDC), tail length, and offline rendering mode.
- **Crash isolation**: in v1, plugins run in-process by default. The architecture (§8.13) allows out-of-process hosting per plugin ("sandbox this plugin"), which is planned for v1.x.
- **CPU and safety**: if a plugin causes repeated deadline misses, it is reported in a performance panel per device.

### 7.16 Note input

- **v1.0**: the computer keyboard is the only live note input (§6.6.1). Notes can also be drawn, painted, step-entered and generated in the editors.
- All live input goes through one **input layer** (`musicer-midi`): each source produces timestamped note events with note IDs and per-note expression fields. Track input selectors, arming, recording, capture, scale lock and step input work on this layer, not on any particular source.
- **After v1.0**: MIDI hardware plugs into the same layer as additional sources, adding MIDI device input and output, MPE, MIDI learn, controller profiles and MIDI clock (§4.2). No editor or engine changes are needed for that.

### 7.17 Export and rendering

- **One export dialog**: what (master, selected tracks as stems, all tracks as stems, groups as stems, selection/loop/song/sections), formats (several at once), sample rate, bit depth, dither (TPDF, noise-shaped), normalization (peak or LUFS target), tail handling.
- Formats: WAV (16/24/32f), FLAC (16/24), MP3 (CBR/VBR), Ogg Vorbis, Opus. MIDI export (type 1, one track per instrument track). Project archive export (project plus all media, zipped).
- **Faster-than-real-time offline rendering** using all cores, deterministic (§9.3). Real-time render mode for external hardware.
- Metadata: title, artist, album, artwork, ISRC (in formats that support it).
- Rendering happens in the background with progress. The app stays usable (playback is paused during render to give it full CPU, which is configurable).

### 7.18 Project management, autosave and recovery

- **Project structure**: a folder (§8.15). "Save" is cheap (incremental: only changed state is written).
- **Autosave**: every 60 s of idle time and on significant actions, into a recovery journal (not over the user's saved project unless they enable "always save").
- **Crash recovery**: on launch after a crash, offer to restore the last autosave and show a diff summary ("12 edits after your last save").
- **Templates**: save any project as a template. Choose the default template.
- **Collect and save**: copy all external media into the project folder. **Clean up**: remove unused media (with a preview list and confirmation).
- **Recent projects** screen with a waveform thumbnail of the master and the date of the last edit.

### 7.19 Undo and history

- Every change to the document can be undone: edits, mixer moves, device parameter changes, routing, plugin state (CLAP/VST3 state chunks when the plugin reports a change).
- Continuous gestures (a knob drag, a fader move) coalesce into one undo step per gesture. Typing in a field is one step per committed value.
- Selection changes and view changes (zoom, scroll) are **not** in the undo history, but there is a separate "view back/forward" (`Alt+←/→`).
- History is saved with the project (bounded, configurable, default last 500 steps per session) so undo works after reopening.
- History tree and variations are described in §6.5.2.

### 7.20 Preferences

- **Audio**: backend (JACK, which also covers PipeWire's JACK interface, or ALSA direct), device, sample rate (44.1–192 kHz), buffer size (or follow the JACK/PipeWire quantum), port names and auto-connect rules, latency measurement, multicore processing (number of audio worker threads), real-time system check (§6.7).
- **Note input**: base octave, velocity levels and spread, sustain key behavior, arm follows selection, pad layout for drum tracks.
- **Library**: watched folders, scan settings, preview behavior.
- **Plugins**: folders, rescan, blacklist, sandbox defaults.
- **Interface**: theme, scale, density, fonts, reduced motion, hint cards, language.
- **Editing**: default grid, snap, quantize settings, wheel behavior, keymaps.
- **Recording**: file format, bit depth, pre-roll, count-in, capture buffer sizes.
- **Files**: default project location, autosave interval, history size.
- All preferences are stored as TOML in `$XDG_CONFIG_HOME/musicer/` and are human-editable.

### 7.21 Factory content

The factory library is made by the project itself as **content-as-code**. Every preset, kit, sample, loop, wavetable and impulse response is defined by source files in the repository and rendered by the app's own engine through a headless build tool (`musicer-content`). The library contains no third-party recordings, unless a CC0 supplement is decided (§13.2).

#### 7.21.1 Principles

- **Reproducible**: `cargo xtask content build` regenerates the whole library bit-identically from its sources, using deterministic offline rendering (§9.3). Rendered audio is a build artifact and is not committed to git.
- **Reviewable**: sources are text. Presets and kits are RON, rendered material is described by TOML recipes, and procedural generators are small Rust modules. Content changes go through normal code review.
- **Showcases the instruments**: content is made with the built-in devices, so every sound can be opened and tweaked in the app. Rendered samples link back to the preset that made them ("Open source patch").
- **Useful first**: everyday sounds (basses, keys, pads, leads, plucks, kits) come before exotic ones. Every preset should sit in a mix without needing fixes.

#### 7.21.2 How each kind of content is made

| Content | Method |
|---|---|
| Synth presets (Analog, Table, FM6, Grain) | Hand-authored parameter sets in RON. Each is auditioned by rendering reference phrases for its category (bass line, chord progression, lead melody, held chord). |
| Drum one-shots | Synthesized offline: models of classic analog drum circuits (resonant-filter kicks, noise-plus-tone snares, metallic oscillator-bank hats), FM and modal percussion, and physical models of membranes and plates. Layering and processing chains (saturation, transient shaping, room) add character. Round-robin and velocity variations come from seeded parameter variation. |
| Drum kits | Drum machine presets that combine one-shots and synth voices with per-pad processing, choke groups and macros. |
| Melodic multisamples (Sampler) | Rendered across the keyboard (every 3 semitones, 3–5 velocity layers) from synthesis and physical models: plucked strings (waveguide/Karplus-Strong), mallets and bells (modal synthesis), electric pianos (tine and reed models), organs (additive, with drawbars and key click) and choir pads (formant synthesis). |
| Loops | Rendered from MIDI patterns (drums, bass, chords, arpeggios, textures) played by factory presets, and tagged with tempo, key and genre. Each loop also ships as its MIDI clip plus preset, so it can be edited. |
| Wavetables | Generated procedurally: additive series and spectral morphs, vowel/formant sweeps, FM, phase-distortion and sync sweeps, resynthesis of factory one-shots and textures, and hand-drawn tables. |
| Impulse responses | Synthetic: image-source and ray-traced room models (small rooms to large halls) with statistical late tails, plate and spring models, and creative non-physical IRs (reversed, gated, filtered). Stereo, and true stereo where useful. |
| Textures and FX | Granular and spectral processing of factory material, plus sculpted noise: risers, downlifters, impacts, sweeps, atmospheres. |
| Effect presets | Hand-authored per device and named by task, for example "Vocal – Presence", "Drum bus – Glue" and "Master – Gentle limit". |
| Grooves and MIDI | Groove templates (swing and shuffle feels, humanized timing), chord progressions in every key tagged by mood, drum patterns by genre, and arpeggio and bass-line patterns. |
| Templates and demos | Project templates (default, beat making, songwriting with recording, sound design, mixing, mastering) and demo songs in several genres. The demo songs double as golden-render integration tests (§10). |

#### 7.21.3 Library size targets for v1.0

| Content | Target |
|---|---|
| Analog presets | 150 |
| Table presets / wavetables | 150 / 200 |
| FM6 presets | 100 |
| Grain presets | 50 |
| Sampler instruments | 30 |
| Drum kits / one-shots | 40 / 1,500 |
| Loops | 300 (each with MIDI and preset) |
| Effect and rack presets | 250 |
| Impulse responses | 60 |
| Textures and FX samples | 200 |
| Grooves / MIDI patterns and progressions | 50 / 500 |
| Project templates / demo songs | 8 / 5 |
| Installed size | ≤ 4 GB (FLAC), with a "core" subset ≤ 500 MB |

#### 7.21.4 Quality gates (content CI)

Every library build runs these checks automatically:

- Every preset loads in the current device version and produces non-silent output for its reference phrase.
- **Loudness**: instrument presets render their reference phrase at -18 LUFS short-term (±2 LU). One-shots are normalized to -1 dBTP. Loops sit at -14 LUFS integrated (±2 LU). No preset exceeds 0 dBTP when playing an 8-note chord at velocity 127.
- No DC offset, no clicks at the start or end, no NaN or denormal output, and tails decay below -90 dBFS within the declared tail length.
- Every preset has a name, a category, at least three tags, and all 8 macros mapped to useful ranges. Each macro must make an audible difference (spectral and level change above a threshold).
- Loops are exactly bar-length at their tempo and loop without a discontinuity at the boundary.
- Naming follows `Category – Name` (for example `Bass – Rubber Sub`), with no duplicates and no trademarked product or artist names.
- Per-voice CPU cost is measured. Presets above a threshold are marked "CPU heavy" in the browser.

The automated checks catch technical faults, not taste. Each batch of content gets a listening review by the project owner before it ships, and feedback goes straight back into the sources.

#### 7.21.5 Production schedule

Content grows with the devices it depends on:

| Milestone | Content |
|---|---|
| M1 | Default template, 30 Analog presets, 3 drum kits from synthesized one-shots, 10 presets per core effect, 20 drum patterns. |
| M2 | 10 Sampler instruments, 50 loops, songwriting template, 10 IRs. |
| M3 | Table and FM6 presets, wavetables, Grain presets and textures, 15 more kits, the remaining Sampler instruments. |
| M4 | The full effect and rack preset set, all IRs, mixing and mastering templates. |
| M5 | Chord progressions, MIDI patterns, grooves, the remaining loops and kits, demo songs, and a final quality pass over everything. |

#### 7.21.6 License

Factory content is released under CC0, separately from the GPL application, so music made with it can be released without restrictions. The license is shown in the browser and included in the installed library folder.

---

## 8. Technical architecture

### 8.1 Overview

```
                        ┌───────────────────────────────────────────┐
                        │                UI thread                   │
                        │  egui shell + custom wgpu canvases         │
 input (mouse/kbd) ───▶ │  reads Document snapshot, emits Commands   │
                        └──────────────┬────────────────────────────┘
                                       │ Command
                                       ▼
┌──────────────┐   new Document  ┌─────────────────┐  RenderPlan (Arc)  ┌───────────────────┐
│  History /   │ ◀────────────── │  Model thread   │ ─────────────────▶ │   Audio thread    │
│  Variations  │                 │  (apply edits,  │   param events     │  (RT: executes    │
└──────────────┘                 │  compile plan)  │ ─────────────────▶ │   RenderPlan)     │
                                 └────────┬────────┘ ◀───────────────── └──────┬────────────┘
                                          │          meters, playhead,         │ worker
                                          │          capture, status           │ threads (RT)
                                          ▼                                    ▼
                        ┌────────────────────────────┐     ┌──────────────────────────────┐
                        │ Background pool            │     │ Disk I/O threads             │
                        │ analysis, peaks, offline   │     │ streaming read, record write │
                        │ render, scanning, autosave │     └──────────────────────────────┘
                        └────────────────────────────┘
                                          │
                                          ▼
                        ┌────────────────────────────┐
                        │ Plugin scanner (process)   │
                        └────────────────────────────┘
```

The central idea: **the Document is an immutable value, and the engine never sees the Document.** Edits produce a new Document. A compiler turns the Document into a `RenderPlan`, which is a flat, pre-allocated, real-time-safe structure that the audio thread swaps in atomically. Continuous parameter changes bypass recompilation and travel as events.

### 8.2 Workspace layout

A Cargo workspace. Crates have strict dependency direction (lower rows never depend on higher rows).

| Crate | Responsibility | Depends on |
|---|---|---|
| `musicer-app` | Binary (`musicer`). Startup, CLI flags, logging. | session, ui, audio |
| `musicer-ui` | Views, editors, widgets, theming, input mapping, command palette. | session, model, engine-api, widgets |
| `musicer-session` | Owns a running project: the model thread (commands, history, compile, save/load), the engine handles and the audio stream. The UI's only way in. | model, project, compiler, engine, audio |
| `musicer-audio` | Audio backends (JACK/PipeWire, ALSA, null) behind one `OpenBackend` trait; real-time thread setup. | engine-api |
| `musicer-widgets` | Reusable audio widgets (knob, fader, meter, waveform, envelope editor, curve editor) on egui + wgpu. | dsp (for display math) |
| `musicer-model` | Document types, commands, history, variations, validation, selection logic. **No audio, no UI.** | time, core |
| `musicer-project` | Serialization, file format, migrations, autosave, recovery. | model, media |
| `musicer-compiler` | Document → RenderPlan compilation, graph sorting, PDC computation, incremental updates. | model, engine |
| `musicer-engine` | The real-time engine: audio graph executor, transport, scheduling, voice management, event routing, metering, capture buffers. | dsp, devices, plugin-host, time |
| `musicer-engine-api` | Messages between UI/model and engine (meter frames, playhead, commands). | time |
| `musicer-devices` | Built-in instruments and effects, implementing the `Processor` trait. | dsp, engine-api, time |
| `musicer-dsp` | DSP primitives: oscillators, filters, envelopes, FFT, resamplers, delay lines, convolution, smoothing, oversampling, SIMD helpers. **No allocation in process paths.** | (minimal) |
| `musicer-analysis` | Offline analysis: onset, tempo, key, pitch, loudness, peaks, features. | dsp |
| `musicer-media` | Audio file decode/encode, media store (content hashing), peak files, disk streaming. | dsp |
| `musicer-plugin-host` | CLAP and VST3 hosting, scanning, plugin process protocol. | engine-api, time |
| `musicer-midi` | The live input layer (computer keyboard now, MIDI devices later) and MIDI file import/export. | time |
| `musicer-time` | Musical/sample time types, tempo map, time-signature map, conversions. | — |
| `musicer-core` | IDs, small shared utilities, error types, RT-safe collections. | — |
| `musicer-content` | Headless tool that renders the factory library from its sources and runs content CI (§7.21). Not shipped in the app binary. | engine, devices, analysis, media, project |

Built-in devices are written against the same `Processor` trait used for plugin wrappers, so the engine treats all devices uniformly.

### 8.3 Threading model

| Thread | Priority | Allowed to | Never allowed to |
|---|---|---|---|
| **Audio callback** (from the audio host) | Real-time | Read RenderPlan, process audio, push to lock-free queues | Allocate or free memory, lock a mutex, do I/O or syscalls, block, wait unbounded, panic |
| **Audio workers** (N, default = physical cores − 1, at least 0) | Real-time (`SCHED_FIFO`, one step below the callback thread) | Process graph nodes in parallel within one cycle | Same as the audio callback |
| **UI** | Normal | Render, handle input, read snapshots | Wait on the audio thread |
| **Model** | Normal | Apply commands, keep history, compile plans, free old plans | — |
| **Disk read** | High (non-RT) | Prefetch streaming audio into ring buffers | — |
| **Disk write** | High (non-RT) | Drain recording ring buffers to files | — |
| **Background pool** (rayon) | Low | Analysis, peaks, offline render, autosave, library scan | Touch engine state directly |
| **Garbage collector** | Low | Drop objects released by the audio thread | — |

Real-time scheduling on Linux: with JACK or PipeWire the callback thread is already real-time. Worker threads request `SCHED_FIFO` directly when `RLIMIT_RTPRIO` allows it, and fall back to rtkit over D-Bus. With the ALSA backend the engine creates its own real-time callback thread the same way. The engine calls `mlockall` (when the memlock limit allows) so audio memory is never paged out. Pinning workers to cores is optional and off by default.

Communication:

- UI → Model: a command channel (crossbeam, unbounded).
- UI → Audio (live notes): computer-keyboard note events go straight to the audio thread over their own SPSC ring, bypassing the model thread to keep latency low. Each event carries its arrival timestamp, which the engine converts to a sample offset (§8.6.2).
- Model → Audio: `rtrb` SPSC ring buffers for `EngineMessage` (plan swap pointers, transport commands, parameter events). Bounded. If full, the model thread waits (never the audio thread).
- Audio → UI: SPSC ring for meter frames, playhead position, capture notifications and xrun reports. The UI reads the latest values each frame. A triple buffer for high-rate data such as spectrum and scope.
- Audio → GC: retired `Arc`s and boxed objects are sent back over an SPSC ring and dropped on the GC thread (pattern similar to the `basedrop` crate).
- Enforce in debug builds: wrap the audio callback in `assert_no_alloc`, so any allocation on the audio thread panics in tests and debug runs.

### 8.4 Document model

The Document is a tree of immutable nodes with structural sharing. An edit clones only the path from the root to the changed node (`Arc::make_mut` style, or persistent collections from the `imbl` crate). This makes undo snapshots, variations and the history tree cheap: each is just an `Arc<Document>`.

```rust
pub struct Document {
    pub meta: Arc<ProjectMeta>,
    pub time: Arc<TimeMaps>,               // tempo, time signature, key/scale, chord track
    pub tracks: imbl::Vector<Arc<Track>>,  // ordered tree via parent ids
    pub scenes: imbl::Vector<Arc<Scene>>,
    pub sections: imbl::Vector<Arc<Section>>,
    pub clips: imbl::HashMap<ClipId, Arc<Clip>>,       // content, shared by linked instances
    pub devices: imbl::HashMap<DeviceId, Arc<Device>>,
    pub routing: Arc<Routing>,
    pub media: imbl::HashMap<MediaId, Arc<MediaRef>>,
}

pub struct Track {
    pub id: TrackId,
    pub kind: TrackKind,           // Instrument | Audio | Bus | Return | Master | Vca | Folder
    pub name: String,
    pub color: Color,
    pub parent: Option<TrackId>,
    pub chain: Vec<DeviceId>,      // MIDI fx → instrument → audio fx
    pub mixer: MixerState,         // volume, pan, width, mute, solo, sends
    pub lanes: Vec<Arc<Lane>>,     // timeline clip instances, automation, takes
    pub slots: Vec<Option<ClipInstanceId>>, // sketch-grid cells, one per scene
    pub modulators: Vec<Modulator>,
}

pub struct ClipInstance {
    pub id: ClipInstanceId,
    pub clip: ClipId,              // shared content (linked instances point to the same ClipId)
    pub start: MusicalTime,        // position on the timeline (timeline instances only)
    pub length: MusicalTime,
    pub offset: MusicalTime,
    pub launch: LaunchSettings,
}

pub enum ClipContent {
    Notes(NoteSeq),                // notes sorted by start, plus expressions and CC
    Audio(AudioRegion),            // media + region + edit list + warp markers
    Automation(AutomationSet),
}

pub struct Note {
    pub id: NoteId,
    pub start: MusicalTime,
    pub length: MusicalTime,
    pub pitch: u8,
    pub detune_cents: f32,
    pub velocity: f32,             // 0..1
    pub release_velocity: f32,
    pub probability: f32,
    pub condition: NoteCondition,
    pub ratchet: u8,
    pub muted: bool,
    pub expressions: Option<Arc<NoteExpressions>>,
}

pub struct Device {
    pub id: DeviceId,
    pub kind: DeviceKind,          // Builtin { type_id, version } | Clap { id } | Vst3 { cid }
    pub params: ParamValues,       // base values (normalized), keyed by stable ParamId
    pub state: Option<Arc<[u8]>>,  // opaque state for plugins and complex devices
    pub modulation: Vec<ModRoute>,
    pub enabled: bool,
}
```

Identity rules:
- Every entity has a stable, random `u64` ID (generated per session from a seeded generator, unique within a project). IDs are never reused within a project.
- `ParamId` for built-in devices is a stable hash of a string key (`"filter1.cutoff"`). Never an index. This keeps presets and automation valid across device versions.

### 8.5 Commands, history and collaboration-readiness

- All changes go through `Command`s. `Command` is a serializable enum, so the full set is visible in one place and every command can be logged and replayed:

```rust
pub enum Command {
    SetTempo { bpm: f64 },
    AddNote { clip: ClipId, note: Note },
    SetParam { device: DeviceId, key: String, value: f32 },
    // …
}
impl Command {
    pub fn label(&self) -> String;                                   // "Add note"
    pub fn apply(&self, doc: &Document) -> Result<Document, CommandError>;
}
```

- Gestures (a fader drag, a knob turn) are coalesced by a `GestureId` passed alongside the command: consecutive commands with the same gesture replace one history step instead of adding new ones.

- The model thread applies the command, validates invariants (debug builds re-validate the whole document), pushes the new root onto the **history tree**, and then diffs old and new roots to decide what to recompile (§8.6.3).
- **Undo** sets the current root to the parent node. **Redo** follows the most recent child. Because states are stored (not inverse operations), undo can never get out of sync.
- History memory: the tree stores `Arc<Document>`. Structural sharing keeps the cost to roughly the changed nodes per step. A budget (memory and count) prunes the oldest non-variation nodes.
- Commands are serializable (serde) so they can be logged for debugging and replay, and to allow collaboration later.

### 8.6 Audio engine

#### 8.6.1 Graph and RenderPlan

The compiler turns the Document into a `RenderPlan`:

```rust
pub struct RenderPlan {
    pub nodes: Box<[NodeSlot]>,        // processors with pre-allocated buffers
    pub schedule: Schedule,            // topologically sorted, with dependency counts for parallelism
    pub buffers: BufferPool,           // pre-allocated audio/event buffers, sized for max block
    pub sequences: Box<[TrackSequencer]>, // per-track event sources (timeline + launcher)
    pub latency: LatencyMap,           // PDC delays inserted per edge
    pub param_map: ParamRouting,       // ParamId → (node, param index)
    pub generation: u64,
}
```

- **Nodes**: one per device, plus internal nodes for track mixers, sends, summing, metering, PDC delay lines and the master output.
- **Edges**: audio (N channels) and events (notes, parameter changes, expressions). Sidechains are just additional audio inputs.
- **Schedule**: a topological order where each node has a dependency counter. The engine runs nodes with zero remaining dependencies in parallel across workers (lock-free counters, a work-stealing deque with pre-allocated capacity). Single-threaded mode is a valid configuration and is the default for buffers < 64 samples on machines where synchronization costs exceed gains (measured at startup).
- **Plan swaps**: the model sends `Box<RenderPlan>` over the ring buffer. The audio thread swaps at the start of a cycle and sends the old plan to the GC thread. Processor *instances* are carried over between plans (moved out of the old plan into the new one by node ID) so that DSP state (filters, reverb tails, voices) is preserved across edits. New processors are created and initialized (`activate` with sample rate and max block size) **on the model thread** before the swap.

#### 8.6.2 Processing cycle

For each audio callback of `N` frames:

1. Drain the message queue (bounded work per cycle: max messages per cycle, to keep the time bounded).
2. Advance the transport. Compute the musical time range for this block using the tempo map (handles tempo ramps and loop wrap-around by splitting the block).
3. Sequencers emit events for the block, each with a sample offset: timeline clips, launcher clips (with launch quantization), automation values (as parameter events at a control rate of 64 samples, and at breakpoints), and live note input (timestamped and offset to the block. A setting chooses between lowest latency and consistent timing, which delays live input by one block so the spacing between notes is preserved exactly).
4. Run the schedule. Each node receives input buffers, an event list sorted by sample offset, and transport info.
5. Mix to the hardware output. Write meter frames, the capture ring buffers and recording ring buffers.
6. Publish the playhead and status to the UI ring.

Block size inside the graph equals the host buffer size, capped at a maximum of 1024 (larger host buffers are split). Devices that need fixed blocks (FFT-based) buffer internally and report the latency.

#### 8.6.3 Incremental compilation

Recompiling everything for every edit is too slow for large projects. The compiler diffs the old and new Document (cheap thanks to `Arc::ptr_eq` on unchanged subtrees) and produces one of:

| Change | Action |
|---|---|
| Parameter base value | No recompile. Send `ParamEvent` (with ramp). |
| Note edit in clip X | Recompile only the event sequence for clip X (send a new `Arc<ClipEvents>`, swapped in at block start). |
| Clip moved, added or removed on timeline | Recompile that track's sequencer. |
| Device added or removed, routing changed | Recompile the graph. Carry processor instances over. |
| Tempo map changed | Recompile time maps and all sequencers (still cheap: events are stored in musical time, and conversion happens at play time). |

Target: every incremental update ready within 5 ms on the model thread for a 100-track project (§9.1).

#### 8.6.4 Processor API

```rust
pub trait Processor: Send {
    /// Called off the audio thread. May allocate.
    fn activate(&mut self, cfg: &ProcessConfig) -> Result<(), ActivateError>;
    fn deactivate(&mut self) {}

    /// Called on the audio thread. Must be real-time safe.
    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus;

    /// Current latency in samples (may change only between activations or via a request).
    fn latency(&self) -> u32 { 0 }
    fn tail(&self) -> Tail { Tail::None }

    /// Reset DSP state (e.g. on transport jump, if requested).
    fn reset(&mut self) {}

    /// Opaque state (presets, project save). Called off the audio thread.
    fn save_state(&self) -> Vec<u8> { Vec::new() }
    fn load_state(&mut self, data: &[u8]) -> Result<(), StateError> { Ok(()) }
}

pub struct ProcessContext<'a> {
    pub inputs: &'a [AudioBus<'a>],         // read-only
    pub outputs: &'a mut [AudioBusMut<'a>],
    pub events_in: &'a EventList,           // sorted by sample offset
    pub events_out: &'a mut EventSink,      // pre-allocated, bounded
    pub transport: &'a TransportInfo,       // tempo, position (samples + musical), playing, loop
    pub frames: u32,
}

pub enum ProcessStatus { Continue, ContinueIfNotQuiet, Tail(u32), Sleep }
```

- `ProcessStatus::Sleep` lets idle instruments and effects skip processing until new events or input arrives (silence detection), saving a lot of CPU in large projects.
- Built-in devices also implement a `DeviceDescriptor` (parameters with ranges, units, display formatting, groups, modulation capability) used by the UI to auto-generate the inspector and the generic view, and by the modulation system.

#### 8.6.5 Event model

```rust
pub struct Event { pub offset: u32, pub kind: EventKind }

pub enum EventKind {
    NoteOn  { note_id: u32, channel: u8, key: u8, velocity: f32, tuning: f32 },
    NoteOff { note_id: u32, channel: u8, key: u8, velocity: f32 },
    NoteExpression { note_id: u32, expr: Expression, value: f32 }, // pitch, pressure, timbre, pan, volume
    Param { param: ParamIndex, value: f32, ramp: u32 },            // base value change
    ParamMod { param: ParamIndex, note_id: Option<u32>, amount: f32 }, // modulation offset (global or per voice)
    Midi1 { data: [u8; 3] },
    MidiSysex { handle: SysexHandle },                             // payload in a pre-allocated pool
    Transport(TransportEvent),
}
```

- Note IDs follow the CLAP model, so per-note expressions and polyphonic modulation map directly onto CLAP plugins. For VST3 the host translates (VST3 note IDs + note expression). For MIDI 1 output, MPE channel rotation is applied.

#### 8.6.6 Parameters and smoothing

- Every parameter has a normalized value `0..1`, a `ParamMapping` (linear, exponential/frequency, dB, stepped/enum, bool), and a smoothing policy (default: 5–20 ms one-pole or linear ramp per type).
- The final value at audio time = mapping(clamp(base (automation or user) + Σ modulation offsets)). Modulation is applied in normalized space by default, or in mapped space for routes that want it (e.g., semitones for pitch).
- Parameter events carry a ramp length, so automation and UI changes are sample-accurate and free of zipper noise.

#### 8.6.7 Voices and polyphony

- Built-in instruments use a shared `VoiceAllocator` (fixed capacity, pre-allocated voices, configurable stealing with a 2–5 ms steal fade).
- Voices are processed in blocks of up to 64 samples, with modulation evaluated per sub-block (16 samples default), and smoothed.
- SIMD: voice processing is vectorized across voices where possible (4–8 voices per SIMD lane group), using the `wide` crate or `std::simd` when it is stable. Runtime CPU feature dispatch (`multiversion` crate) for AVX2/AVX-512/NEON.

#### 8.6.8 Capture buffers

- Note capture: a fixed-capacity ring of timestamped events (sample time + musical time when the transport is running). 10 minutes at a dense playing rate is well under 10 MB.
- Audio capture: per armed track, a ring of `f32` frames (2 min stereo at 48 kHz ≈ 46 MB per track). Allocated when the track is armed (off the audio thread), freed when disarmed.
- On *Capture*, the model thread copies from the rings (the audio thread publishes write positions atomically) and runs phrase/tempo detection in the background pool.

### 8.7 Time representation

- **Musical time**: `MusicalTime(i64)` in ticks, with **705,600 ticks per quarter note** (2⁶·3²·5²·7²). This divides evenly by every common tuplet (3, 5, 6, 7, 9, 10...) and every power-of-two subdivision down to 1/256 notes, so tuplets never accumulate rounding error. Range: about 1.3·10¹³ beats.
- **Sample time**: `SampleTime(i64)` at the session sample rate.
- **Real time**: `f64` seconds only for display.
- **Tempo map**: piecewise segments (constant or ramped). Musical ↔ sample conversion uses precomputed segment start positions plus closed-form integration of the tempo curve for ramps. All conversions are deterministic and have unit tests for round-trip error ≤ 1 sample.
- Notes and automation are stored in musical time. Audio clip content is stored in source sample time, with warp markers mapping between source samples and musical time.

### 8.8 DSP guidelines

- Process in `f32`. Use `f64` where precision matters (oscillator phase accumulators, long feedback filters at low frequency, tempo-map integration, biquad coefficients for low-frequency shelves).
- Flush denormals at the start of every audio callback (FTZ/DAZ on x86, FZ on ARM), restored on exit.
- Anti-aliasing: oscillators are band-limited (PolyBLEP, minBLEP or mip-mapped wavetables). Nonlinearities use oversampling (polyphase half-band filters, 2x/4x/8x) with ADAA (anti-derivative anti-aliasing) where practical.
- Filters: topology-preserving transform (TPT/zero-delay feedback) designs for synth filters (stable under fast modulation). Biquads (transposed direct form II) for static EQ.
- Smoothing: all user-facing parameters are smoothed. Mixing gain uses linear ramps over the block.
- Delay lines: power-of-two ring buffers with fractional read (linear, Lagrange or allpass interpolation, by quality setting).
- FFT: `realfft`/`rustfft` with plans created at activation. Partitioned convolution (uniform and non-uniform) for IRs.
- Time stretch: Rubber Band (GPL, via FFI to `librubberband`) is the default for *Tonal*, with formant preservation. Its R3 engine is used for quality (offline and commits) and the lighter R2 engine for real-time playback when CPU is tight. `signalsmith-stretch` is evaluated as an alternative real-time engine. *Beats* uses an in-house transient-segmenting algorithm and *Texture* uses granular synthesis. All engines sit behind a `Stretcher` trait.
- Resampling: `rubato` for offline. A polyphase sinc interpolator in `musicer-dsp` for real-time playback at arbitrary ratios (sampler pitch, varispeed).
- Every DSP module has a reference test (expected output within tolerance) and a benchmark (§10).

### 8.9 Media and disk streaming

- **Media store**: imported files are referenced by `MediaId = blake3(content)`. On import, files are optionally copied into the project folder (default: copy). Formats decoded by `symphonia` (WAV, AIFF, FLAC, MP3, Ogg Vorbis, AAC/M4A, ALAC where supported).
- **Peaks**: multi-resolution min/max/RMS pyramids (every 2^k samples, k = 4..16), stored as `.peaks` files in a cache keyed by media hash. Generated in the background on import. The UI draws from the nearest level.
- **RAM vs stream**: files shorter than a threshold (default 30 s, configurable by memory budget) are loaded fully into memory (decoded to `f32`). Longer files stream from disk.
- **Streaming**: each streaming voice has a pre-allocated ring buffer (default 2 s). The disk thread reads ahead based on the playhead and upcoming clip starts (it looks ahead in the sequence, so clip starts are always buffered). The first 0.5 s of each streamed clip (and of each sampler zone) is preloaded so starts are instant. On underrun the engine outputs silence for that voice and reports it (never blocks).
- **Recording**: the audio thread writes to a pre-allocated ring per armed input. The disk-write thread drains to WAV files and periodically updates headers for crash safety.

### 8.10 Plugin host internals

- **CLAP**: via `clack-host` (Rust bindings for the CLAP host side). Support for the `params`, `note-ports`, `audio-ports`, `state`, `latency`, `tail`, `gui`, `note-name`, `voice-info`, `thread-pool` (mapped to the engine's workers) and `timer-support`/`posix-fd-support` (on the UI thread's event loop) extensions.
- **VST3**: via the `vst3` crate (Rust bindings to the VST3 SDK's COM-style interfaces; the SDK license is GPL-compatible). Host `IComponent`, `IAudioProcessor` and `IEditController`, including plugins with separate component and controller classes, connected through `IConnectionPoint`. `IComponentHandler` (begin/perform/end edit, restart flags) maps onto our parameter and command system. Event buses carry notes and note-expression events. `IUnitInfo` and program lists expose plugin programs as presets.
- **VST3 on Linux**: the host implements `Linux::IRunLoop` (timers and file-descriptor handlers dispatched on the UI event loop), which VST3 plugin GUIs need. `IPlugView` attaches to an X11 window (`kPlatformTypeX11EmbedWindowID`), resizes through `IPlugFrame::resizeView`, and gets the UI scale through `IPlugViewContentScaleSupport`.
- Each plugin is wrapped in a `PluginProcessor` that implements `Processor`. Parameter changes from the plugin GUI arrive through the host callback, are queued to the model thread, become Commands (so they are undoable, coalesced per gesture via begin/end edit), and are reflected in the Document.
- **Out-of-process hosting (v1.x)**: a `musicer-plugin-bridge` process per sandboxed plugin (or per group). Audio and events are exchanged through shared memory ring buffers, with a futex/semaphore handshake per block. This adds one block of latency (reported as plugin latency so PDC compensates). If the bridge crashes, the node outputs silence, the UI shows "Plugin crashed – Reload", and the rest of the project keeps playing.
- **Scanning**: a `musicer-plugin-scan` executable is launched per plugin file with a 20 s timeout. Results are cached in the library database.

### 8.11 UI architecture

**Decision**: `egui` (via `eframe` with the `wgpu` backend) for application structure, panels, inspector, dialogs, browser and settings. Performance-critical views (timeline, piano roll, waveform/sample editor, mixer meters, spectrum, modulation rings) are **custom wgpu renderers** embedded in egui via paint callbacks, using instanced rendering for thousands of notes and clips, and GPU-side waveform drawing from peak textures.

Rationale:
- egui gives fast iteration, AccessKit integration, a mature text and input system, and good portability.
- Custom canvases avoid immediate-mode overhead where there are thousands of objects, and give full visual control.
- The UI layer never holds engine state. It reads (1) an `Arc<Document>` snapshot (updated when the model thread publishes a new root) and (2) a `UiFeed` with the latest playhead, meters and analysis frames. This keeps the UI stateless with respect to the domain, which simplifies undo and variations.
- **Risk mitigation**: views talk to the model through a `ViewModel` layer (pure functions that turn Document + view state into draw lists and turn input into Commands). If egui becomes limiting, the shell can be replaced without rewriting view logic. Alternatives evaluated: `vizia` (good audio focus, smaller ecosystem), `iced` (Elm-style, retained, weaker for dense custom canvases), `slint` (declarative, licensing considerations), fully custom on `vello` (most control, most effort).

UI performance rules:
- Redraw only on change (input, new document, feed update at display rate while playing).
- No allocation in steady-state per-frame paths for canvases (reuse instance buffers).
- Every document query used by views is O(visible items): clips and notes are spatially indexed per lane (interval tree or sorted vectors with binary search).
- Text layout is cached.

Plugin GUIs: CLAP and VST3 GUIs on Linux are X11 windows. On a Wayland session the app runs natively on Wayland by default (crisp fractional scaling), and plugin GUIs open as floating top-level windows through XWayland, placed near the device and marked as belonging to the main window. A setting runs the whole app under XWayland instead, which allows plugin GUIs to dock inside the device chain. On an X11 session, docking is the default.

### 8.12 Project file format

A project is a folder:

```
MySong.musicer/
├── project.json            # manifest: format version, app version, title, created/modified
├── document.ron            # the Document (serde), or document.msgpack.zst for large projects
├── history/
│   ├── tree.bin            # history tree + variations (zstd-compressed, delta-encoded nodes)
├── media/                  # copied/recorded audio, named <blake3>.wav|.flac
├── plugin-state/           # large plugin state blobs, named by device id
├── cache/                  # peaks, analysis (can be deleted; rebuilt on demand)
├── recovery/               # autosave journal
└── thumbnails/
```

- **Text format** (`RON`, pretty-printed) by default so projects diff well in git. Above a size threshold, switch to compressed MessagePack (with the same serde model).
- **Versioning**: `format_version` in the manifest. Each version bump comes with a migration function `vN → vN+1` operating on a dynamic value tree (`serde_value`/`ron::Value`). Old projects always open. Newer projects in older apps open read-only with a warning, if the major version matches.
- **Atomic saves**: write to temporary files, `fsync`, then rename. Never leave a half-written project.
- **Media references**: by hash with a fallback path. Missing media triggers a "relink" dialog that searches watched folders by hash and name.
- **Presets**: devices store presets as `.mpreset` files (RON with device type, version, params by string key, optional state blob).
- **Library database**: SQLite (`rusqlite`, bundled, FTS5 enabled) in `$XDG_DATA_HOME/musicer/`. Caches for library files (peaks, analysis) go in `$XDG_CACHE_HOME/musicer/`.

### 8.13 Dependencies (candidates)

| Area | Crate(s) | Notes |
|---|---|---|
| Audio I/O | `jack`, `alsa` | Behind an `AudioBackend` trait. The JACK API is primary: it works with PipeWire's JACK implementation (the default on current distributions) and with JACK2, and gives ports and routing to other apps. Direct ALSA is the fallback for systems without a JACK server. A native PipeWire backend (`pipewire` crate) is a later option. |
| RT thread priority | `libc` (`sched_setscheduler`, `mlockall`), `zbus` (rtkit) | Real-time scheduling for workers. `audio_thread_priority` is an alternative. |
| MIDI | `midly` (MIDI files), `wmidi` (event types). After v1.0: JACK MIDI ports and `midir` (ALSA sequencer) for hardware. | |
| Keyboard | `winit` physical key codes, `xkbcommon` | Physical note map, and key labels from the active layout (§6.6.1). |
| Network sync | `rusty_link` (bindings to Ableton Link, GPL-2.0-or-later) | Off by default. |
| Lock-free | `rtrb`, `crossbeam`, `triple_buffer`, `basedrop` (or in-house GC queue) | |
| RT safety checks | `assert_no_alloc` | Debug and test builds. |
| Persistent data | `imbl` | Structural sharing for the Document. |
| Serialization | `serde`, `ron`, `rmp-serde`, `zstd` | |
| Hashing | `blake3` | Media identity. |
| Decode/encode | `symphonia`, `hound`, `flacenc`, `mp3lame-encoder` (LAME, LGPL), `vorbis_rs`, `opus` | |
| DSP | `realfft`, `rustfft`, `rubato`, `wide`, `multiversion` | |
| Time stretch | `librubberband` (FFI), `signalsmith-stretch` (evaluate) | Rubber Band is usable because the project is GPL-3.0-or-later. |
| UI | `eframe`/`egui`, `egui-wgpu`, `wgpu`, `winit`, `accesskit` | |
| Plugins | `clack-host`, `vst3` | |
| Database | `rusqlite` (bundled, FTS5) | |
| File watching | `notify` | |
| Logging/tracing | `tracing`, `tracing-subscriber` | Never log on the audio thread. Use a lock-free trace ring flushed by a background thread. |
| Errors | `thiserror` (libraries), `anyhow` (app) | |
| Testing | `proptest`, `insta`, `criterion`, `cargo-fuzz` | |
| License checks | `cargo-deny` | Fails CI on any dependency license that is incompatible with GPL-3.0-or-later. |

---

## 9. Non-functional requirements

### 9.1 Performance targets

Reference machine: a 2023 mid-range laptop (8 cores, 16 GB RAM).

| Metric | Target |
|---|---|
| Cold start to playable instrument | ≤ 3 s (≤ 1.5 s to window shown) |
| Lowest stable buffer size (built-in devices, 32 tracks) | 64 samples at 48 kHz (1.3 ms), no xruns over 1 hour |
| Built-in subtractive synth voice (2x unison, filter) | ≤ 0.5% of one core per voice at 48 kHz |
| Typical project (40 tracks, 120 devices) at 256 samples | ≤ 50% DSP load |
| UI frame time | ≤ 8 ms at 1080p, ≤ 16 ms at 4K, while playing, with 10,000 visible notes |
| Incremental edit → audible | ≤ 1 audio buffer + 5 ms |
| Computer-keyboard key press → sound | ≤ 1 audio buffer + 2 ms after the key event reaches the app |
| Project open (100 tracks, 2 GB media) | ≤ 3 s to playable (peaks loaded lazily) |
| Save | ≤ 200 ms for typical projects (incremental) |
| Offline render | ≥ 10x real time for a typical project on 8 cores |
| Memory | ≤ 500 MB baseline plus media (excluding sample libraries) |

### 9.2 Real-time safety

- The audio thread performs **no allocation, deallocation, locking, I/O or syscalls**, verified by `assert_no_alloc` in all test runs and by a CI job that runs scripted sessions in debug mode.
- No `panic` on the audio thread in release builds: processing code avoids indexing panics (use iterators and checked access where indices come from data). If a node panics anyway (caught with `catch_unwind` at the node boundary), it is disabled and outputs silence, and the user sees a notice. Debug builds abort to surface bugs.
- Bounded work per cycle: message draining, event generation and voice counts all have caps.
- An xrun/deadline-miss monitor records per-node timing (cheap timestamp counters) and shows a performance panel (which devices cost the most).

### 9.3 Determinism

- Offline rendering of the same project with the same settings produces **bit-identical** output on the same machine and build. All random sources (random modulators, mutate, humanize, round-robin random) are seeded from the project and are position-dependent, not time-dependent.
- Real-time playback uses the same code paths as offline rendering (only the scheduling differs).

### 9.4 Reliability

- No data loss on crash: autosave journal plus recording recovery.
- Corrupt or partially written files never prevent opening a project: load what can be loaded and report what failed.
- Fuzzed project loading and media decoding (`cargo-fuzz`).
- Plugin failures are contained (scan isolation in v1, process isolation in v1.x).

### 9.5 Platform: Linux

- **Linux only** for the foreseeable future. Architectures: x86_64 (primary) and aarch64.
- **Distributions**: current releases of mainstream distributions (Arch, Fedora, Ubuntu LTS, Debian stable) running PipeWire or JACK2. A `PREEMPT_DYNAMIC` (with `preempt=full`) or `PREEMPT_RT` kernel is recommended but not required.
- **Display**: Wayland (native, via winit) and X11. Plugin GUIs as described in §8.11.
- **System integration**: XDG base directories, a `.desktop` entry, a MIME type for `.musicer` projects (open by double-click, file-manager thumbnails from the project's `thumbnails/`), desktop notifications for finished background jobs, and file dialogs through the XDG desktop portal.
- **Packaging**: native packages come first, because plugin folders and real-time scheduling work there without workarounds: an Arch package (PKGBUILD, AUR), `.deb` and `.rpm`, plus an AppImage. A Flatpak comes later and is documented as limited: its sandbox hides system plugin folders and complicates real-time priority.
- **Portability**: no speculative cross-platform abstractions. OS-specific code (audio backends, real-time scheduling, plugin window embedding, paths) is kept in small modules behind traits, so a port would not touch the engine, model or DSP.
- CI builds and tests on x86_64 and aarch64 Linux.

### 9.6 Security and privacy

- No network access by default. Ableton Link, when the user enables it, uses only the local network. No telemetry unless the user explicitly opts in. Update checks are opt-in.
- Plugins and projects are untrusted input: parsers are fuzzed, and file paths in projects are sanitized (no writing outside the project folder).

### 9.7 Internationalization

- All user-facing strings go through a localization layer (`fluent`). English ships first. Layout is tested with long strings.

---

## 10. Quality and testing

| Level | What | Tools |
|---|---|---|
| Unit | Time conversions, tempo map, model commands, DSP primitives | `cargo test` |
| Property | Undo/redo restores identical documents. Serialization round-trips. Musical↔sample time round-trips. Command application never violates invariants. | `proptest` |
| DSP reference | Filters (frequency response vs analytic), oscillators (aliasing below threshold via FFT), dynamics (static curve), reverb (energy decay), resampler (THD+N) | Custom harness + golden data |
| Golden render | Render test projects offline and compare to stored output (bit-exact on the same CPU architecture and build, within tolerance between x86_64 and aarch64) | `insta`-style snapshot of hashes plus audio diff tool |
| Null tests | Mixer summing, PDC (latency-inducing device on one of two identical tracks with one inverted → silence), automation timing | Test projects |
| RT safety | Engine runs scripted sessions (edits during playback, plan swaps, plugin load) with `assert_no_alloc` | CI job |
| Performance | Per-device benchmarks. Engine load for reference projects. UI frame time for reference views. Regression thresholds fail CI (with a margin). | `criterion`, custom harness |
| Computer keyboard input | Note map on several XKB layouts, repeat suppression, no stuck notes on focus loss or text-field focus, play-mode shortcut routing | Unit tests with synthetic key events |
| Fuzz | Project loading, preset loading, media decoding, MIDI file import | `cargo-fuzz` |
| UI | ViewModel logic tested without a GPU. Screenshot tests for key views (tolerant diffs). | `insta`, `egui_kittest` |
| Plugin compatibility | A matrix of free Linux-native CLAP and VST3 plugins (instrument, effect, multi-out, sidechain, MIDI effect), plus yabridge-bridged Windows plugins: loaded, automated, GUI opened, saved and restored | Nightly CI |
| Factory content | Content CI (§7.21.4) on every library build | `musicer-content` |
| Usability | Time-to-task studies on scenarios S1–S10 with 5+ users per milestone | Manual |

Definition of done for any feature: spec section updated, tests at the appropriate levels, no new allocation on the audio thread, documented in in-app help, keyboard-accessible, and undoable.

---

## 11. Roadmap

Each milestone ends with a usable build and a scenario check. Factory content is produced alongside each milestone (§7.21.5).

| Milestone | Theme | Contents | Exit criterion |
|---|---|---|---|
| **M0 – Foundations** | Skeleton that makes sound | Workspace, `musicer-time`, Document + Commands + history tree, engine with plan swaps and GC, JACK and ALSA output, transport, metronome, computer-keyboard play mode (§6.6.1), simple sine instrument, project save/load (RON), basic egui shell, CI with RT-safety checks | Play notes from the computer keyboard. Edits while playing don't glitch. Undo works. |
| **M1 – Sketch** | Make a loop | Sketch grid, note clips, piano roll (core tools), subtractive synth, drum machine (sample pads), browser (files only), mixer basics (volume, pan, mute, solo), core effects (EQ, compressor, delay, reverb, utility), WAV export, retrospective MIDI capture | Scenarios S1, S2, S3 |
| **M2 – Song** | Make a full song | Arrange view, sections, linked instances, audio tracks and clips, warp (Beats, Repitch), recording with take lanes and comping, automation (draw and record), sends and returns, buses, sampler, MIDI file import/export, autosave and recovery | Scenarios S6, S7 |
| **M3 – Sound design** | Deep sounds | Modulation system everywhere, wavetable synth, FM synth, granular sampler, sample editor (full), slicing, analysis (tempo/key/onset), Tonal and Texture warp modes, racks and macros, presets with tags, library database and search | Scenarios S4, S5 |
| **M4 – Mix & master** | Professional output | Full effects suite, sidechain, PDC everywhere, metering and loudness, reference track, CLAP + VST3 hosting, freeze/bounce/resample, stems, FLAC/MP3/Ogg/Opus export, multicore engine, Ableton Link | Scenarios S8, S9 |
| **M5 – Flow** | Creativity and polish | Variations and A/B, chord tool and chord track, scale lock everywhere, generators (euclidean, mutate, probability, conditions), MIDI effects, step-input, command palette complete, keymaps, hint cards, help system, accessibility audit, performance pass | Scenario S10. Usability study passes on all scenarios. |
| **v1.0** | Release | Linux packages (AUR, `.deb`, `.rpm`, AppImage), documentation, demo songs, complete factory library (§7.21) | |
| **v1.x** | Extend | MIDI hardware (§4.2), out-of-process plugins, Patch modular device, scripting, spectral editing, control surfaces, audio-to-MIDI polyphonic, LV2, Flatpak | |

### 11.1 M0 implementation notes

M0 is implemented. Simplifications compared with the full architecture, to be lifted in later milestones:

- **Meters** use per-strip atomic peak slots (`MeterSlot`) that the UI drains each frame, not an SPSC meter-frame ring. Playhead, DSP load and xrun counts are atomics in `EngineStatus`.
- **Buffers are stereo only**; the engine runs single-threaded (no worker pool yet).
- **Live input** has only the low-latency mode (events applied at the start of the next block); the "consistent timing" mode of §8.6.2 is not implemented.
- **Real-time setup**: `SCHED_FIFO` is requested directly; rtkit and `mlockall` are not used yet. Under PipeWire the app asks for its period via `PIPEWIRE_LATENCY` (default 256 frames) unless the user set it.
- **History** is not saved with the project.
- **Key labels** in play mode assume US-QWERTY; layout-aware labels need xkbcommon. Note mapping already uses physical keys, so playing works on every layout.
- **File dialogs** are text fields with a default path (no portal dialog yet). New projects are saved under `~/Music/Musicer/`.
- **Note editing** in M0 is a step grid (sixteenth notes, click to add/remove, drag to draw longer notes) for the selected track's first clip, not the piano roll of §7.4.
- **Debug builds** install `assert_no_alloc`'s allocator for the whole app: an allocation on the audio thread aborts the process with a message.

### 11.2 M1 progress

M1 is built in steps, one pull request each: (1) the Analog synth, (2) mixer basics and the core effects, (3) the sketch grid, (4) the piano roll, (5) the drum machine with synthesized kits, (6) retrospective capture, (7) the file browser and WAV export, (8) the M1 factory content (§7.21.5).

**Step 1, Analog (§7.9.1), is implemented** and is the default instrument for new tracks (`musicer.analog`). Projects with M0's `musicer.sine` still open and play. What it has: three PolyBLEP/BLAMP oscillators (sine, triangle, saw, pulse with PWM, and a sine → triangle → saw → pulse morph) with octave, semitone, fine, level, pan, free or reset phase, unison up to 16 with detune, spread and blend, and hard sync, FM (phase modulation) and ring modulation from osc 1; a sub oscillator and colored noise; two filters (ladder 24/12 dB with drive, state-variable LP/HP/BP/notch/peak, comb ±, formant) in serial, parallel or split routing (osc 1 and sub to filter 1, the rest to filter 2) with key tracking and envelope amount; three DAHDSR envelopes with attack and decay/release curves; two LFOs (seven shapes, tempo sync, free or per-note, start phase, fade-in); an 8-slot mod matrix; poly (1–32 voices, oldest/quietest/same-note stealing), mono and legato modes, glide (always or legato, by time or rate), pitch bend, mod wheel, aftertouch and sustain; per-note drift; and an output stage with level, pan and soft clipper. The device panel shows parameters as grouped knobs and option lists.

Simplifications, to be lifted later:

- **No oversampling.** PolyBLEP keeps the oscillators clean, but driven filters and FM alias slightly at high notes. 2x/4x oversampling comes with the render settings in M4.
- **Hard sync** smooths only the samples after each reset (half of a full PolyBLEP correction).
- **Modulation** is the device's own 8-slot matrix with fixed per-destination ranges (pitch ±24 semitones, cutoff ±8 octaves). The general modulation system (§7.11, drag a modulator onto any knob) replaces it in M3. Free-running LFOs ignore rate modulation, because their phase is shared by all voices.
- **Per-note expressions** (bend, pressure and timbre per note) are not implemented. Bend, mod wheel and aftertouch are per channel, from MIDI 1.0 messages.
- **No presets or Character macros yet.** The preset system and the 30 factory presets come with step 8; macros come with racks in M3.
- **Drift** is a fixed random offset per note (pitch and cutoff), not a slow wander.

**Step 2, mixer basics and the core effects (§7.10), is implemented.** Volume, pan, mute and solo per track and a master fader came with M0. Step 2 adds device chains you can edit, on every track and on the master: add an effect from the device panel's **+ Effect** menu, turn devices on and off (off means bypassed), move them earlier or later, and remove them, all undoable. The master chain processes the sum of all tracks before the master fader. A track's notes go to its first enabled instrument, so effects never receive notes. Five effects:

- **EQ**: eight bands of bell, low and high shelf, low and high cut (12, 24 or 48 dB/oct), notch, band-pass and tilt, each on both channels, mid, side, left or right, plus output gain. Bands are trapezoidal state-variable filters, so they can be swept while playing. The panel draws the response curve, and each band has a handle on it that sets frequency and gain when dragged.
- **Compressor**: threshold, ratio, soft knee, attack, release, peak or RMS detection, stereo link, a high-pass filter on the detector, makeup (manual or automatic) and mix. The panel draws the transfer curve.
- **Delay**: tempo-synced (1/64 to 2 bars, with dotted and triplet values) or free times up to 4 s, linked or separate left and right times, stereo or ping-pong, low and high cut and drive in the feedback path, wow, freeze, ducking, width, mix and output gain. A changed delay time crossfades to the new time in 50 ms instead of jumping.
- **Reverb**: an eight-line feedback delay network with room, hall and plate modes, size, pre-delay, decay time (0.2–20 s), diffusion, modulation, freeze, input low cut, damping, early/late balance, width, mix and output gain.
- **Utility**: gain (±36 dB), balance, width (0–400 %) with mono and mono bass below a crossover, channel mode (stereo, left, right, swap), phase invert per channel and a DC filter.

Effects sleep once their input is silent and their tails have died away, so idle effects cost nothing. Together the five take under 3 % of one core at 48 kHz.

Simplifications, to be lifted later:

- **EQ** has 8 bands, not 24, and no dynamic bands, linear or natural phase, spectrum analyzer or band solo. The curve ignores each band's channel setting.
- **Compressor** has no lookahead, character modes, external sidechain (M4) or gain-reduction display.
- **Delay** has no separate tape mode: wow and drive cover it.
- **Reverb** has no spring mode.
- **No input gain, A/B or presets** on effects yet. Presets come with the preset system.
- **Bypassing** a device rebuilds the render plan, and the device starts afresh when turned back on (a reverb's tail stops).
- **No mix view** (§6.2.3) or sends yet: the track list holds the faders, and sends and returns come in M2.
- **The master is not a track** (§8.4) yet: its fader is the document's `master` and its effects are `master_chain`. It becomes a track of kind `Master` with buses in M2.

**Step 3, the sketch grid (§6.2.1), is implemented.** The grid sits above the note editor: tracks are columns and scenes are rows, eight in a new project. Click a clip's ▶ (or press `Enter`) to launch it, and click its body to select it; the note editor below shows the selected clip. Double-click an empty cell to create a one-bar clip. Drag a clip to move it, with `Ctrl` or `Alt` to copy it; `Ctrl+D` duplicates it into the next empty cell below (or a new scene), and `Delete` removes it. The column on the right launches scenes (tracks with an empty cell in the row stop) and has rename, insert, duplicate and delete in its context menu. Each column has a stop button, and *Stop all* stops every clip.

- **Launching** waits for the next multiple of the clip's launch quantization (none, 1/16 to 1/2, or 1 to 8 bars), or of the project's (1 bar by default, set in the transport bar). Launching while stopped starts the transport. Playing clips are drawn bright with a progress line, queued clips blink, and cued clips have an outlined ▶.
- **Clips loop** from the moment they were launched, on a launcher clock of their own, so polymeter works and the timeline loop region never restarts them. Switching clips cuts the old clip's notes at the launch point.
- **Follow actions** per clip: next, previous, first, random other, any, or stop, after 1–64 loops, with a chance (otherwise the clip plays as many loops again before the action is considered again).
- **Stopping the transport** keeps the launched clips cued: the next play starts them from their beginning. A project opens with its first scene cued, so pressing play in a new project still plays its pattern.
- **The engine** gets the grid as a `Launcher` table (notes per cell, rebuilt when cells or their clips change) and keeps each track's launch state across table swaps. It publishes per-track state (`LaunchStatus` atomics) for the UI. A deleted clip stops at once.
- **Project format 2** stores scenes, cells (`Track::slots`) and launch settings. Format 1 projects open with each track's timeline clips moved into the grid, the first into scene 1.

Simplifications, to be lifted later:

- **Clicking a clip selects it** rather than launching it (§6.2.1), so that clicking always selects (§6.4); the ▶ on each clip launches.
- **No recording into empty cells** yet. It comes with retrospective capture (step 6).
- **No "arrange from performance"** and no dragging clips or scenes to the timeline: both need the arrange view (M2). Tracks keep their timeline clips in the model; a track playing a grid clip ignores its timeline (decided per block segment), and there is no *back to arrangement* button.
- **Launch quantization** uses the time signature at the start of the song and counts from where playback started. Locating while playing doesn't move the launcher clock.
- **Follow actions** have a single action per clip (no A/B pair with chances) and fire after whole loops only. Launches always restart the clip (no legato or toggle launch modes).
- **No scene or clip colors** (clips take their track's color), no scene tempo or time signature, and no keyboard navigation between cells.
- **The step grid** now uses sixteenth-note steps, as §11.1 describes; it used quarter notes before.

### 11.3 Early spikes

Recommended early spikes (before or during M0), each time-boxed to a few days:

1. **Engine spike**: JACK callback + plan swap + GC + `assert_no_alloc`, measuring the timing jitter of 64-sample buffers under PipeWire and JACK2.
2. **Canvas spike**: egui + custom wgpu canvas drawing 50,000 notes and 200 waveforms at 120 fps.
3. **Plugin hosting spike**: load a free CLAP synth with `clack-host` and a free VST3 synth with `vst3`. Open both GUIs (docked on X11, floating under XWayland), automate a parameter, save and restore state.
4. **Document spike**: `imbl`-based Document with 100 tracks / 100,000 notes, measure edit + diff + history memory.

---

## 12. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Scope is very large | Never ships | Strict milestones with usable builds. Each milestone cuts scope before it slips the date. Built-in content can start small. |
| UI framework limits (egui) at DAW density | Slow or ugly views | Custom wgpu canvases for heavy views from day one. A ViewModel layer keeps the shell replaceable. Canvas spike in M0. |
| Plugin hosting complexity (VST3 especially) and plugin crashes | Instability, user frustration | Hosting spike for both formats before M0 ends. Scan isolation in v1, process isolation in v1.x. Compatibility matrix that includes bridged plugins. |
| Linux audio stack variability (PipeWire/JACK/ALSA) | Xruns, latency issues | Engine spike measures early. Offer JACK and ALSA directly. Native PipeWire backend if needed. |
| Wayland and plugin GUI embedding | Plugin UIs don't dock | Floating plugin windows through XWayland, plus an X11 mode for docking. Track the CLAP and VST3 Wayland work upstream. |
| Time-stretch quality | Poor audio warping | Evaluate `signalsmith-stretch` early. Keep warp algorithms behind a trait so they can be swapped. |
| Real-time bugs (allocations, priority inversion) | Dropouts | `assert_no_alloc` in CI, per-node timing, strict review checklist for engine code. |
| License compliance | Legal problems | The project is GPL-3.0-or-later (§13.1). `cargo-deny` checks every dependency's license in CI. Factory content has its own license (§7.21.6). |
| Determinism across CPU architectures | Flaky golden tests | Bit-exact only on the same architecture. Tolerance-based comparisons between x86_64 and aarch64. |
| Factory content quality, especially acoustic instruments | Weak first impression | Synthesis and physical modeling suit electronic sounds best. Content CI enforces technical quality, and every batch gets a listening review. Acoustic gaps could be filled with vetted CC0 recordings (§13.2). |
| Linux-only limits the audience | Fewer users | Accepted trade-off. OS-specific code stays behind traits (§9.5). |

---

## 13. Decisions and open questions

### 13.1 Decisions

| Decision | Consequences in this spec |
|---|---|
| **License: GPL-3.0-or-later** | GPL components are allowed: Rubber Band for time stretching (§8.8), Ableton Link for sync (§7.1), LAME (LGPL) for MP3. Code from GPL-compatible projects may be reused with attribution. The CLAP and VST3 SDKs are compatible. `cargo-deny` enforces compatibility (§8.13). |
| **Platform: Linux only** | JACK (including PipeWire's JACK interface) and ALSA backends, real-time setup checks, Wayland/X11 handling of plugin GUIs, XDG integration, Linux packaging. No macOS or Windows backends, packaging or CI (§9.5). |
| **Plugin formats: CLAP and VST3 in v1** | Both formats get equal treatment in hosting, the M0 spike and the compatibility matrix (§7.15, §8.10, §10). LV2 stays in v1.x. |
| **Note input: computer keyboard for now** | Tracker-style two-row layout with play mode (§6.6.1). MIDI hardware, including keyboards, controllers and MPE, moves to after v1.0 (§4.2) and plugs into the same input layer (§7.16). |
| **Name: Musicer** | Used for the binary, crates (`musicer-*`), project bundles (`.musicer`), XDG folders and the app ID. |
| **Factory content: produced by Claude** | Built as content-as-code with the app's own engine, with automated quality gates and a listening review of each batch by the project owner (§7.21). |

### 13.2 Open questions

1. **Acoustic content**: is synthesized and physically modeled content enough, or should the library include vetted CC0 recordings for sounds where synthesis falls short (acoustic piano, acoustic drum kits, vocals)?
2. **First package**: which distribution package should come first (this decides the CI images)? The suggestion is Arch (AUR), then `.deb`.
3. **Scripting language** (v1.x): Rhai (Rust-native, sandboxed), Lua (`mlua`, familiar) or WASM (any language, best sandboxing)?
