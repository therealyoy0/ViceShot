//! Makes the programs of `shaders/door.hlsl`: `DXC`, or the compiler that is in the path.
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=shaders/door.hlsl");
    println!("cargo:rerun-if-env-changed=DXC");
    let dxc = std::env::var_os("DXC").unwrap_or_else(|| "dxc".into());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it"));
    for entry in ["level", "take", "take_depth", "take_guides", "give", "smaller"] {
        let made = Command::new(&dxc)
            .args(["-T", "cs_6_0", "-E", entry, "-Fo"])
            .arg(out.join(format!("{entry}.dxil")))
            .arg("shaders/door.hlsl")
            .status()
            .expect("the DirectX shader compiler: name it in DXC");
        assert!(made.success(), "{entry} is not made");
    }
}
