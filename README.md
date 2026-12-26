# Sample Chopper for VioletOS

**Turn recordings into playable samples.**

Tap the **ⓘ** button at the top right of the main screen for a short guide with examples. Scroll to read more. Tap Back or swipe right from the left edge to return.

<img src="preview.png" width="245" alt="Sample Chopper in Violet Agent Preview"> <img src="guide.png" width="245" alt="First steps in the Sample Chopper guide">

[Download v0.2.0](https://github.com/padresb/chopper/releases/tag/v0.2.0) · [VioletOS mission #195](https://github.com/Immortal-Protocols/VioletOS/issues/195)

The two screens above are from the AArch64 build in Violet Agent Preview. All 16 host tests passed. The guide works offline and requires no additional permissions.

## Get started

Tap **Record**, allow microphone access and make a few sounds. Tap **Stop and slice** to open 12 playable pads. Each pad starts with a slice of your recording. Try tapping two pads together, then choose **Edit pad** to change the last one you played.

<details><summary>Earlier examples from v0.1.0</summary>

<img src="pads.png" width="270" alt="Twelve pads and a waveform highlighting the slice on pad seven"> <img src="editor.png" width="270" alt="Dark trim editor showing four-times zoom, pitch down three semitones, reverse and choke group A">

</details>

## Recording

Recordings run from half a second to six seconds. A red indicator, timer and level meter show when recording is active. **Discard take** cancels capture. Leaving the app during recording also cancels capture and keeps the previous kit. If permission is denied or the microphone is unavailable, you can still open a saved kit.

The recorder reads 16 kHz mono samples from `/dev/violet/mic`. It measures energy in 5 ms windows, looks for sudden increases, then picks the strongest separated attacks. When there are fewer attacks than pads, the longest remaining slices are split to fill the grid.

## Playing and editing

- Tap a pad to hear it through to the end. Multiple fingers can trigger separate pads. **Stop all** fades out the active voices.
- Choose **In** or **Out** and drag on the waveform. Zoom from 1× to 32× around that edge, or nudge it by 1 ms. Edits leave the source recording and neighboring pads intact.
- **Pitch** ranges from −12 to +12 semitones. Linear interpolation changes the playback rate, so higher pitches play faster. **Reverse** plays the slice backward.
- Cycle **Choke** through Off and A–D. Triggering a pad fades out other voices in the same group. Tapping the same pad again also fades out its previous hit.
- **Audition** plays the current edit. **Done** returns to the pads. The grid shows each pad’s pitch, an R for reverse and its group letter when assigned.

Playback uses 48 kHz stereo PCM through `/dev/violet/audio`. The mixer searches inward for nearby zero crossings at slice edges and applies short fades. It limits playback to 24 voices including release tails. Audio input, mixing and file operations run off the UI thread.

## Keeping a kit

The recording stays in memory until you tap **Save kit**. One local slot at `/data/chopper/kit.chp` holds the original samples, pad boundaries and settings. Replacing or deleting it requires a second tap. **Saved** opens the controls to reload or remove it. Unsaved changes are lost when the app exits. Sample Chopper has no network capability or bundled recordings.

## Build and test

Place this repository at `apps/chopper` in a Violet Agent Rust workspace. From the workspace root run

```sh
cargo test --offline -p chopper
./build chopper
```

Use the packaged build so it includes the microphone and audio output manifest. The host tests use synthetic impulses, simulated input and temporary files. They cover attack detection, interpolation, reverse playback, fades, simultaneous touches, choke groups, recording cancellation, trim controls and kit persistence. Set `CHOPPER_RENDER` to an existing directory to capture SDK test screens as BMPs.

The earlier examples are host renders with synthetic waveforms. The AArch64 package passed Violet’s build checks. Microphone capture, latency, audio quality and simultaneous touches on a physical phone remain unverified.

Built by [@padresb](https://github.com/padresb) for [Immortal-Protocols/VioletOS#195](https://github.com/Immortal-Protocols/VioletOS/issues/195).
