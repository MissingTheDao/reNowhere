//! the launcher's Windows version resource (0.4.0 A9: SmartScreen showed an empty version resource). Needs a windres
//! (x86_64-w64-mingw32-windres from mingw binutils or llvm-mingw); without one the build goes on with a warning.
//! RENOWHERE_VERSION=<release version> sets the version, else the crate's. Drafted by the local model; reviewed
//! (empty RENOWHERE_VERSION, IO errors warn instead of failing the build).
use std::env;
use std::fs::File;
use std::io::Write;
use std::process::Command;

fn parse_version(v: &str) -> [u16; 4] {
    let mut parts = [0u16; 4];
    let mut i = 0;
    for part in v.split('.') {
        if i >= 4 {
            break;
        }
        let num_str = part.chars().take_while(|c| c.is_ascii_digit()).collect::<String>();
        if !num_str.is_empty() {
            parts[i] = num_str.parse().unwrap_or(0).min(65535);
        }
        i += 1;
    }
    parts
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=RENOWHERE_VERSION");
    println!("cargo:rerun-if-env-changed=WINDRES");

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return Ok(());
    }

    let version = env::var("RENOWHERE_VERSION").ok().filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_default());
    let version_parts = parse_version(&version);

    let out_dir = env::var("OUT_DIR").unwrap();
    let rc_path = format!("{}/version.rc", out_dir);
    let o_path = format!("{}/version.o", out_dir);

    let sanitized_version = version
        .chars()
        .filter(|c| c.is_ascii())
        .map(|c| if c == '"' || c == '\\' { '_' } else { c })
        .collect::<String>();

    let rc_content = format!(
        r#"1 VERSIONINFO
FILEVERSION {},{}, {},{}
PRODUCTVERSION {},{}, {},{}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "reNowhere launcher"
            VALUE "FileVersion", "{}"
            VALUE "ProductName", "reNowhere"
            VALUE "ProductVersion", "{}"
            VALUE "OriginalFilename", "renowhere.exe"
            VALUE "InternalName", "renowhere"
            VALUE "LegalCopyright", "MIT OR Apache-2.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END"#,
        version_parts[0],
        version_parts[1],
        version_parts[2],
        version_parts[3],
        version_parts[0],
        version_parts[1],
        version_parts[2],
        version_parts[3],
        sanitized_version,
        sanitized_version
    );

    if let Err(e) = File::create(&rc_path).and_then(|mut f| f.write_all(rc_content.as_bytes())) {
        println!("cargo:warning=writing {rc_path} failed ({e}): renowhere.exe gets no version resource");
        return Ok(());
    }

    let candidates = [
        env::var("WINDRES").ok(),
        Some("x86_64-w64-mingw32-windres".to_string()),
        Some("windres".to_string()),
        Some("llvm-windres".to_string()),
    ];

    let mut success = false;
    for candidate in candidates.iter() {
        if let Some(tool) = candidate {
            let output = Command::new(tool)
                .args(&["--input", &rc_path, "--output", &o_path, "--output-format=coff"])
                .output();
            if let Ok(output) = output {
                if output.status.success() {
                    println!("cargo:rustc-link-arg-bins={}", o_path);
                    success = true;
                    break;
                }
            }
        }
    }

    if !success {
        println!("cargo:warning=no windres found: renowhere.exe gets no version resource (set WINDRES)");
    }

    Ok(())
}
