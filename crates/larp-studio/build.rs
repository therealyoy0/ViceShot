//! Makes the programs of `shaders/studio.hlsl` with the DirectX shader compiler: `DXC`, or the one that is in the path.
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROGRAMS: &[(&str, &str)] = &[
    ("vs_6_0", "corner"),
    ("ps_6_0", "texel"),
    ("ps_6_0", "small"),
    ("ps_6_0", "soft"),
    ("ps_6_0", "near_streak"),
    ("ps_6_0", "streak"),
    ("ps_6_0", "nearness"),
    ("ps_6_0", "closed"),
    ("ps_6_0", "marked"),
    ("ps_6_0", "unmixed"),
    ("ps_6_0", "nearest"),
    ("ps_6_0", "comes_by"),
    ("ps_6_0", "as_it_mirrors"),
    ("ps_6_0", "passed"),
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shaders/studio.hlsl");
    println!("cargo:rerun-if-env-changed=DXC");
    let dxc = env::var_os("DXC").unwrap_or_else(|| "dxc".into());
    if Path::new(&dxc).is_absolute() {
        println!("cargo:rerun-if-changed={}", dxc.to_string_lossy());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    for (kind, entry) in PROGRAMS {
        let made = Command::new(&dxc)
            .args(["-T", kind, "-E", entry, "-Fo"])
            .arg(out.join(format!("{entry}.dxil")))
            .arg("shaders/studio.hlsl")
            .status()
            .expect("the DirectX shader compiler: name it in DXC");
        assert!(made.success(), "{entry} of shaders/studio.hlsl is not made");
    }
}
