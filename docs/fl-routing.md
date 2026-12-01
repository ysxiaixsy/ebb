# Routing sidechain audio and MIDI into Ebb in FL Studio

Ebb's Audio and MIDI trigger modes need FL Studio to send a second audio
signal (the sidechain) or MIDI notes into an effect plugin. This page records
how to set that up, and the result of testing it.

## Result

Tested on 2026-11-30 in FL Studio 2026 (plugin wrapper version 2.7.0.5589),
with both formats loaded side by side on the same mixer track.

| Path | CLAP | VST3 |
|---|---|---|
| Plugin found by "Find installed plugins" | Yes | Yes |
| Sidechain audio reaches Ebb's aux input | Yes, 2 channels | Yes, 2 channels |
| MIDI note-on events reach Ebb | Yes | Yes |

Both formats behave the same way and need the same setup steps.

## Install (one time)

FL Studio only scans the system-wide plugin folders. Link them to the build
output once, from an administrator PowerShell in the repo folder:

```powershell
$repo = (Get-Location).Path
New-Item -ItemType SymbolicLink -Path "C:\Program Files\Common Files\CLAP\Ebb.clap" -Target "$repo\target\bundled\Ebb.clap"
New-Item -ItemType SymbolicLink -Path "C:\Program Files\Common Files\VST3\Ebb.vst3" -Target "$repo\target\bundled\Ebb.vst3"
```

Then in FL Studio: **Options > Manage plugins > Find installed plugins**.
After that, rebuilding the plugin is enough to update it. Remove Ebb from the
project (or close FL Studio) before you rebuild, because Windows locks a
plugin file while it is loaded.

## Sidechain audio

The sidechain is always a link between two mixer tracks. One track holds the
sound Ebb ducks, and another holds the sound that tells it when to duck (for
example a kick).

```
Kick ──► Insert 2 ──sidechain──┐
                               ▼
Pad  ──► Insert 1 [ Ebb ]   main input = pad, sidechain input = kick
```

1. Send the kick to its own mixer track, for example **Insert 2** (in the
   kick channel's settings, set the mixer track number).
2. Send the sound you want ducked to the track Ebb is on, for example
   **Insert 1**.
3. In the mixer, select **Insert 2**. Right-click the routing arrow at the
   bottom of **Insert 1** and choose **Sidechain to this track**.
4. Open Ebb and click the gear icon at the top left, then the **plugin
   options** tab (plug and gear icon), then **Processing**.
5. Under **Connections**, set **2. Sidechain** to **Insert 2**. Leave
   **1. Input** as it is.

Sidechain to this track adds an extra send. The kick still plays through its
own track to the master as usual. To use a sound only as a trigger, without
hearing it, either switch off its send to the master or use **Sidechain only
to this track** instead. Do not mute its track: a muted track sends nothing,
not even to the sidechain.

## MIDI

1. In the Channel Rack, add a **MIDI Out** channel. In MIDI Out itself, set
   **Port** to a number, for example **1**.
2. Open Ebb, click the gear icon, then the **plugin options** tab. Under
   **MIDI**, set **Input port** to the same number.
3. Play notes on the MIDI Out channel.

The port is like a cable: MIDI Out reaches every plugin whose input port has
the same number, wherever that plugin sits in the mixer. The port number has
nothing to do with mixer track numbers. The MIDI channel (1 to 16) does not
matter to Ebb: every note-on is a trigger, whatever its channel.

### Driving Ebb and an instrument with the same notes

Instruments such as FL Keys use the notes they receive and do not pass them
on. To play an instrument and trigger Ebb from one pattern, use a **Layer**
channel:

1. Add a **Layer** channel in the Channel Rack.
2. Select the instrument and the MIDI Out channel, then click **Set children**
   in the Layer channel.
3. Put the notes on the Layer channel. Each note now plays the instrument and
   goes to Ebb through MIDI Out.

## Things to know

- When an Ebb instance is switched off, FL Studio stops calling it, so it
  processes nothing. It carries on where it stopped when switched back on.
- **Allow smart disable** (plugin options > Processing) is on by default. It
  lets FL Studio stop processing a plugin while it is inactive, for example
  while its main input is silent. FL Studio's manual warns that this can make
  time-based plugins start late or drift. In host sync Ebb works out its
  position from the song position on every block, so it cannot drift. It has
  not been tested yet with the audio and MIDI triggers.
- To see how much CPU each Ebb instance uses, open **View > Plugin
  performance monitor**.
- Ebb's own window does not show its settings yet. To change Mix, Length,
  Offset or Smoothing, open **Browser > Current project > Effects > Ebb** (or
  the plugin menu's **Parameters > Browse parameters**), then right-click a
  parameter and choose **Create automation clip** or **Link to controller**.
