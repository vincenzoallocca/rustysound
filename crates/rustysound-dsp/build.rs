use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/dfx_ffi.cpp");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64")
    {
        return;
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let repository_root = manifest_dir
        .ancestors()
        .nth(2)
        .expect("DSP crate must remain under crates/")
        .to_path_buf();
    let dsp_root = repository_root.join("dsp");
    let project = dsp_root.join("RustySoundDfxDsp.vcxproj");
    // Cargo scans these directories recursively.
    println!("cargo:rerun-if-changed={}", dsp_root.display());
    println!(
        "cargo:rerun-if-changed={}",
        repository_root.join("audiopassthru/include").display()
    );
    // Build outside dsp/, otherwise the outputs themselves trigger a rebuild.
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let library_dir = out_dir.join("dfxdsp");

    let msbuild = find_msbuild().expect(
        "FxSound DSP requires Visual Studio MSBuild. Install Visual Studio Build Tools with the C++ workload.",
    );
    let status = Command::new(msbuild)
        .arg(&project)
        .args(["/m", "/p:Configuration=Release", "/p:Platform=x64"])
        .arg(format!("/p:OutDir={}\\", library_dir.display()))
        .arg(format!("/p:IntDir={}\\", out_dir.join("obj").display()))
        // Compile the ~120 C/C++ files in parallel.
        .env("CL", "/MP")
        .status()
        .expect("failed to start MSBuild for the original FxSound DSP");
    assert!(status.success(), "building the original FxSound DSP failed");

    let library = library_dir.join("RustySoundDfxDsp.lib");
    assert!(
        library.exists(),
        "MSBuild succeeded but did not produce {}",
        library.display()
    );

    cc::Build::new()
        .cpp(true)
        .static_crt(false)
        .file(manifest_dir.join("src").join("dfx_ffi.cpp"))
        .include(repository_root.join("dsp").join("include"))
        .flag_if_supported("/EHsc")
        .compile("rustysound_dfx_ffi");

    println!("cargo:rustc-link-search=native={}", library_dir.display());
    println!("cargo:rustc-link-lib=static=RustySoundDfxDsp");
    for library in [
        "user32", "advapi32", "ole32", "winmm", "uuid", "shell32", "shlwapi",
    ] {
        println!("cargo:rustc-link-lib={library}");
    }
}

fn find_msbuild() -> Option<PathBuf> {
    if let Some(program_files) = env::var_os("ProgramFiles(x86)") {
        let vswhere = PathBuf::from(program_files)
            .join("Microsoft Visual Studio")
            .join("Installer")
            .join("vswhere.exe");
        if vswhere.exists() {
            for mode in [["-latest"], ["-all"]] {
                if let Ok(output) = Command::new(&vswhere)
                    .args(mode)
                    .args([
                        "-products",
                        "*",
                        "-requires",
                        "Microsoft.Component.MSBuild",
                        "-find",
                        "MSBuild\\**\\Bin\\MSBuild.exe",
                    ])
                    .output()
                {
                    if output.status.success() {
                        let stdout = String::from_utf8_lossy(&output.stdout);
                        if let Some(path) = stdout
                            .lines()
                            .map(str::trim)
                            .find(|line| !line.is_empty() && std::path::Path::new(line).exists())
                        {
                            return Some(PathBuf::from(path));
                        }
                    }
                }
            }
        }
    }

    Some(PathBuf::from("msbuild.exe"))
}
