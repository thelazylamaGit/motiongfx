# Scenery integration migration

The migration preserves inline signal/computed inputs through integration-owned
authoring builders. Scenery's objects remain plain data with no MotionGfx
dependency. `scenery_motiongfx` owns authoring, animation adapters and timeline
playback; standalone audio and native windowing belong to Scenery.

## Authoring baseline

Recorded before moving authoring or audio, against `0f19f48`, using the
`scripts/callgrind/authoring` gungraun harness in WSL. It creates 1k/10k
circles, one tenth with computed radii, then authors staggered moves, scales,
colours, opacity and springs plus a shared signal animation. Painting and GPU
work are excluded. Compiling/baking and sampling are measured separately;
the forward and backward cases sample the entire animation in 120 steps.

| Case | 1k circles | 10k circles |
| --- | ---: | ---: |
| Object creation | 781,630 | 7,073,155 |
| Author/lower/compile/bake | 68,381,923 | 761,282,866 |
| Forward sweep | 105,942,173 | 276,625,135 |
| Backward sweep | 118,872,246 | 403,269,959 |

These are instruction counts, not elapsed times. All cases return their owned
state so destruction is outside the measured region. Object creation includes
its allocations. The initial working-tree A/B had identical compile and
sampling counts. Use the same comparison name to retain its baseline paths.

```powershell
wsl -d Ubuntu -- bash -lc 'bash /mnt/c/Files/Code/Rust/voxell/motiongfx/scripts/callgrind/ab.sh authoring-native 0f19f48 scripts/callgrind/authoring motiongfx motiongfx_interp motiongfx_authoring:scenery_motiongfx motiongfx_2d peniko_motiongfx scenery_text scenery_render scenery_render_vello scenery_2d'
```

`ab.sh` accepts `old_name:new_name` for crates renamed during a comparison.
The same harness source and workload are used on both sides.
