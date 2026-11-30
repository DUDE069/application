use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        println!("cargo:rerun-if-changed=assets/app.rc");
        println!("cargo:rerun-if-changed=assets/app_icon.ico");
        println!("cargo:rerun-if-changed=assets/app.manifest");

        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let res_path = out_dir.join("app.res");
        let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
        let rc_path = manifest_dir.join("assets").join("app.rc");

        // Run rc.exe
        let status = Command::new("rc.exe")
            .current_dir(manifest_dir.join("assets"))
            .arg(format!("/fo{}", res_path.display()))
            .arg(rc_path)
            .status();

        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bin=keyboard-sound-studio={}", res_path.display());
            }
            Ok(s) => {
                eprintln!("cargo:warning=rc.exe exited with error: {:?}", s);
            }
            Err(e) => {
                eprintln!("cargo:warning=Failed to execute rc.exe: {:?}", e);
            }
        }
    }
}
