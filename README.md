<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/ebb-lockup.svg">
    <img src="assets/logo/ebb-lockup-ink.svg" alt="Ebb" height="53">
  </picture>
</h1>

**Draw your own pump.**

Ebb is a sidechain ducking plugin for FL Studio on Windows, available as CLAP and VST3. It turns your audio down and back up in a repeating shape, the classic "pumping" sound. Unlike tools with fixed preset curves, Ebb lets you draw the shape yourself, the same way you edit an FL Studio automation clip.

The shape restarts in time with the song, on each kick from a sidechain input, or on each incoming MIDI note.

Ebb was inspired by Nicky Romero Kickstart.

## Status

Early development. Ebb ducks in time with the song. The pump shape is a curve made of points, saved with your project, and eight factory presets are built in: Classic Pump, Hard Cut, Soft Swell, Long Breath, Gate, Double Pump, Reverse and Flat. You can set the mix, the length of each pump (from a 1/16 note to four bars), an offset that slides the pump earlier or later, and the smoothing.

Draw your own pump right in Ebb's window, the way you edit an FL Studio automation clip: drag points, right-click to add or delete them, switch a segment between a curve and a hold, and bend it with the handle in its middle. Shift gives fine control, and Snap (in the settings panel) puts points on a 1/16 grid. A playhead shows where the music is in the cycle.

Pick a factory preset from the menu, or save your own curves; they are JSON files in `%APPDATA%\Ebb\presets`, easy to share. The sidechain and MIDI triggers come later.

## Building

You need Rust (stable, 1.88 or newer) with the MSVC toolchain and the Visual Studio C++ build tools.

```powershell
cargo xtask bundle ebb --release
```

This writes `Ebb.clap` and `Ebb.vst3` to `target\bundled\`.

## License

Licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
