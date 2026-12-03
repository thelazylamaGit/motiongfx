# Vello Winit MotionGfx

Reusable native window/GPU host extracted from `vello_winit_example`.
`Window::new(title, canvas_size).run(animation)` fits the logical canvas into
the window, samples the shared `motiongfx_2d::CompiledScene`, paints it into a
frame's `vello::Scene` with a `motiongfx_2d::Painter` through
`scenery_render_vello::Recorder`. Pass a painter with extra
fonts through `Window::painter`.

Two backends draw the preview, chosen in code with `Window::backend`.
`Backend::Wgpu` (the default) draws simple shapes with
`scenery_render_wgpu`'s instanced pipeline and the rest through Vello;
`Backend::Vello` draws everything with Vello.
Both come through the Vello dependency the host already has, so neither
adds to an example's compile time beyond its own small crate. A custom
`VelloDemo` takes part by painting into a display list in `paint_list`;
otherwise it is drawn by `rebuild_scene` alone with either backend. Duration comes from
the track, including waits; the current preview requires a nonzero duration.

The existing play/pause and scrub controls are shared with all examples:
Space toggles playback, the bottom bar supports click/drag seeking, arrows
step by 250ms, and Home/End seek to the endpoints. Seeking pauses playback.

With the `audio` feature, `Window::new(..).audio().run(animation)` plays the
scene's sound events (notes and samples from `scenery_motiongfx::audio`) through the
default output device. Sound follows the clock: it plays while time moves,
continues across loop wraps and ping-pong turns, and stops on a pause, seek
or focus loss; resuming starts only events after the new time. Moving
backwards, the score plays mirrored: each event starts when the playhead
reaches its end, so notes come in reverse order but each sounds forwards.
At the natural end of a single play, the last notes ring out. If no device
can be opened, the preview runs silently and prints why to stderr. The
sound itself (scheduling, voices, the device stream) lives in
`scenery_motiongfx::audio`; this crate only connects it to the clock. Other hosts
driving the same `Playback` clock (such as `zgui_editor`) use the public
`audio::AudioSync` for the same behaviour.

`VelloDemo` and `VelloWinitApp` remain available for custom immediate drawing
and procedural demonstrations. Their playback clock is independent of an
animation timeline. No editor or alternate timeline compiler is introduced.
The legacy `labels::draw` helper is re-exported from the Vello crate's
temporary lettering renderer; new authored scenes should use `Text` objects.

Moxie's `crates/moxie/src/playback.rs` was inspected: its controls set an
existing MotionGfx timeline's target time and pause Bevy's `RealtimePlayer`.
Those UI systems depend on Bevy/Fynix, so this host retains its existing
Winit controls and the same target-time sampling approach.
