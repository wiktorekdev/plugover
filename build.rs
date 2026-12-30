//! Puts the punktfunk plugin package inside the binary when PLUGOVER_PLUGIN points at it (as
//! scripts/build.sh does), so `plugover setup` installs everything from one file. PLUGOVER_WINDOW
//! points at a build with the `window` feature, which a static Linux build carries packed to open
//! the window.
//!
//! Also sets PLUGOVER_VERSION: the crate's version, with `+<commit>` added for a build that is not
//! of the release tag (or PLUGOVER_RELEASE, set by scripts/build.sh), so two builds that differ
//! never say the same version.

use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rustc-env=PLUGOVER_VERSION={}", version());
    println!("cargo:rerun-if-env-changed=PLUGOVER_PLUGIN");
    println!("cargo:rerun-if-env-changed=PLUGOVER_WINDOW");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let out = out_dir.join("plugin.tgz");
    match env::var_os("PLUGOVER_PLUGIN").filter(|p| !p.is_empty()) {
        Some(p) => {
            println!("cargo:rerun-if-changed={}", p.to_string_lossy());
            fs::copy(&p, &out).expect("PLUGOVER_PLUGIN points at the plugin package");
        }
        None => fs::write(&out, b"").expect("writing to OUT_DIR"),
    }

    let packed = match env::var_os("PLUGOVER_WINDOW").filter(|p| !p.is_empty()) {
        Some(p) => {
            println!("cargo:rerun-if-changed={}", p.to_string_lossy());
            miniz_oxide::deflate::compress_to_vec(&fs::read(&p).expect("PLUGOVER_WINDOW points at a build with the window"), 9)
        }
        None => Vec::new(),
    };
    fs::write(out_dir.join("window.z"), packed).expect("writing to OUT_DIR");

    if env::var("CARGO_CFG_WINDOWS").is_ok() {
        println!("cargo:rerun-if-changed=data/app.ico");
        let res = out_dir.join("plugover.res");
        fs::write(&res, resources(&fs::read("data/app.ico").expect("the icon is in data"))).expect("writing to OUT_DIR");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}

/// The icon and the version details as compiled resources (.res), which linkers for Windows take as
/// they are. Written here because resource compilers are not at hand when building on Linux.
fn resources(ico: &[u8]) -> Vec<u8> {
    const ICON: u16 = 3;
    const GROUP: u16 = 14;
    const VERSION: u16 = 16;
    let mut out = Vec::new();
    let mut add = |kind: u16, id: u16, flags: u16, data: &[u8]| {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for word in [0xffff, kind, 0xffff, id, 0, 0, flags, if kind == 0 { 0 } else { 0x409 }, 0, 0, 0, 0] {
            out.extend(u16::to_le_bytes(word));
        }
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    };
    add(0, 0, 0, &[]);
    let mut group = ico[..6].to_vec();
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    for (id, entry) in (1..=count).zip(ico[6..].chunks(16)) {
        let at = |i: usize| u32::from_le_bytes(entry[i..i + 4].try_into().unwrap()) as usize;
        add(ICON, id, 0x1010, &ico[at(12)..at(12) + at(8)]);
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    add(GROUP, 1, 0x1030, &group);
    add(VERSION, 1, 0x0030, &version_info());
    out
}

/// What Windows shows under Properties, Details, as a VS_VERSIONINFO structure.
fn version_info() -> Vec<u8> {
    let wide = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    // Each block: its length, its value's length, whether that is text, its name, the value and
    // the blocks inside, all on 4-byte boundaries.
    let block = |name: &str, text: bool, value: &[u8], inside: &[Vec<u8>]| {
        let mut out = vec![0; 6];
        out.extend(wide(name));
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(value);
        for b in inside {
            out.resize(out.len().next_multiple_of(4), 0);
            out.extend(b);
        }
        let length = out.len() as u16;
        let value = (if text { value.len() / 2 } else { value.len() }) as u16;
        for (at, n) in [(0, length), (2, value), (4, u16::from(text))] {
            out[at..at + 2].copy_from_slice(&n.to_le_bytes());
        }
        out
    };
    let number = |part: &str| env::var(format!("CARGO_PKG_VERSION_{part}")).expect("cargo sets the version").parse::<u32>().expect("a number");
    let (high, low) = (number("MAJOR") << 16 | number("MINOR"), number("PATCH") << 16);
    // VS_FIXEDFILEINFO: signature, layout, file and product version, flags, Windows NT, a program.
    let fixed: Vec<u8> = [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let version = version();
    let strings: Vec<Vec<u8>> = [
        ("CompanyName", "wiktorekdev"),
        ("FileDescription", "Plugover"),
        ("FileVersion", &version),
        ("InternalName", "plugover"),
        ("LegalCopyright", "Copyright (c) 2026 wiktorekdev, GPL-3.0-or-later"),
        ("OriginalFilename", "plugover.exe"),
        ("ProductName", "Plugover"),
        ("ProductVersion", &version),
    ]
    .iter()
    .map(|(name, value)| block(name, true, &wide(value), &[]))
    .collect();
    // US English, UTF-16.
    let strings = block("StringFileInfo", true, &[], &[block("040904b0", true, &[], &strings)]);
    let languages = block("VarFileInfo", true, &[], &[block("Translation", false, &[0x09, 0x04, 0xb0, 0x04], &[])]);
    block("VS_VERSION_INFO", false, &fixed, &[strings, languages])
}

fn version() -> String {
    let release = env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    println!("cargo:rerun-if-env-changed=PLUGOVER_RELEASE");
    if env::var_os("PLUGOVER_RELEASE").is_some() {
        return release;
    }
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    // Not from a checkout (a source tarball): nothing to tell builds apart by.
    let Some(dir) = git(&["rev-parse", "--git-dir"]) else { return release };
    println!("cargo:rerun-if-changed={dir}/HEAD");
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        println!("cargo:rerun-if-changed={dir}/{r}");
    }
    println!("cargo:rerun-if-changed={dir}/packed-refs");
    if git(&["describe", "--tags", "--exact-match", "HEAD"]).as_deref() == Some(&format!("v{release}")) {
        return release;
    }
    match git(&["rev-parse", "--short=7", "HEAD"]) {
        Some(commit) => format!("{release}+{commit}"),
        None => release,
    }
}
