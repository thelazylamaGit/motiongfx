//! Scenery stays independent of MotionGfx, so the family can move to its
//! own repository without untangling anything: no `scenery_*` crate depends
//! on a `motiongfx` crate, except the integration crates
//! (`scenery_motiongfx*`), and `motiongfx_interp` (easing and springs, no
//! timeline) is allowed. See `docs/scenery-plan.md`, "Guard rule".

use std::fs;
use std::path::Path;

/// The dependency names in each `[*dependencies]` table of a manifest
/// (normal, dev, build and target-specific).
fn dependencies(manifest: &str) -> Vec<String> {
    let mut in_dependencies = false;
    let mut names = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if let Some(table) = line.strip_prefix('[') {
            let table = table.trim_end_matches(']');
            in_dependencies = table.ends_with("dependencies");
            continue;
        }
        if !in_dependencies
            || line.is_empty()
            || line.starts_with('#')
        {
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            // `name.workspace = true` names `name`.
            let name =
                key.trim().split('.').next().unwrap_or_default();
            names.push(name.trim_matches('"').to_owned());
        }
    }
    names
}

#[test]
fn no_scenery_crate_depends_on_motiongfx() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate sits in the workspace's crates folder");
    let mut checked = 0;
    for entry in
        fs::read_dir(crates).expect("the crates folder is readable")
    {
        let path = entry.expect("a readable folder entry").path();
        let name =
            path.file_name().unwrap_or_default().to_string_lossy();
        if !name.starts_with("scenery")
            || name.starts_with("scenery_motiongfx")
        {
            continue;
        }
        let manifest = fs::read_to_string(path.join("Cargo.toml"))
            .unwrap_or_else(|error| {
                panic!("reading {name}'s manifest: {error}")
            });
        let tangled: Vec<String> = dependencies(&manifest)
            .into_iter()
            .filter(|dependency| {
                dependency.contains("motiongfx")
                    && dependency != "motiongfx_interp"
            })
            .collect();
        assert!(
            tangled.is_empty(),
            "{name} depends on MotionGfx crates: {tangled:?}"
        );
        checked += 1;
    }
    assert!(checked >= 4, "found only {checked} scenery crates");
}

#[test]
fn reads_every_kind_of_dependency_table() {
    let manifest = r#"
[package]
name = "x"

[dependencies]
kurbo = "0.13"
scenery_render.workspace = true

[dev-dependencies]
motiongfx_2d = { workspace = true }

[target.'cfg(unix)'.dependencies]
"quoted" = "1"
"#;
    assert_eq!(
        dependencies(manifest),
        ["kurbo", "scenery_render", "motiongfx_2d", "quoted"]
    );
}
