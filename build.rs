//! Build script: compile `messages/messages.mc` via `mc.exe` (Windows SDK
//! message compiler), then link the produced .rc / .bin into `wsm.exe`
//! through the `embed-resource` crate. The result is a binary whose
//! Event Log message resource the registered `wsm` event source can
//! point at via the `EventMessageFile` registry value.
//!
//! Falls back gracefully on non-Windows targets and on Windows hosts
//! without the SDK: the wrapper-side ReportEventW calls still succeed,
//! they just appear in Event Viewer with a "description not found"
//! placeholder. CI runners (windows-latest) ship with the SDK.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if !cfg!(target_os = "windows") {
        return;
    }
    let mc_input = Path::new("messages/messages.mc");
    println!("cargo:rerun-if-changed={}", mc_input.display());

    let Some(mc_exe) = find_mc_exe() else {
        println!(
            "cargo:warning=mc.exe not found; building without embedded Event Log message resource. \
             Install the Windows SDK to enable polished Event Viewer output."
        );
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let status = Command::new(&mc_exe)
        .arg("-r")
        .arg(&out_dir)
        .arg("-h")
        .arg(&out_dir)
        .arg(mc_input)
        .status()
        .expect("failed to run mc.exe");
    if !status.success() {
        panic!(
            "mc.exe exited with {}: cannot compile Event Log message catalogue",
            status
        );
    }

    let rc_file = out_dir.join("messages.rc");
    embed_resource::compile(&rc_file, embed_resource::NONE)
        .manifest_required()
        .expect("embed_resource::compile failed");
}

fn find_mc_exe() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where").arg("mc.exe").output() {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = stdout.lines().next() {
                let p = PathBuf::from(line.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    for kits_root in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let Ok(entries) = std::fs::read_dir(kits_root) else {
            continue;
        };
        let mut versions: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| e.path())
            .collect();
        versions.sort();
        versions.reverse();
        for v in versions {
            for arch in ["x64", "x86"] {
                let p = v.join(arch).join("mc.exe");
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}
