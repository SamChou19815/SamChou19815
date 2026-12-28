//! Pure-Rust macOS `.app` bundler for the unified Sam Apps mega app.
//!
//! Builds the release `sam-apps` binary, writes `Contents/{MacOS,Resources,Info.plist}`,
//! produces `.icns` icons from the existing app PNG icons using macOS `sips` +
//! `iconutil`, ad-hoc code-signs bundles so Gatekeeper on Apple Silicon allows
//! local execution, installs them into `/Applications` (and `target/macos`),
//! and registers them with LaunchServices.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

struct AppSpec {
    bin: &'static str,
    app_name: &'static str,
    exec_name: &'static str,
    bundle_id: &'static str,
    icon_png: &'static str,
    category: &'static str,
    version: &'static str,
}

const APPS: &[AppSpec] = &[AppSpec {
    bin: "sam-apps",
    app_name: "Sam Apps.app",
    exec_name: "sam-apps",
    bundle_id: "com.developersam.sam-apps",
    icon_png: "packages/www/public/app-icons/random-small-apps-512.png",
    category: "public.app-category.productivity",
    version: "1.0.0",
}];

fn run_status(cmd: &mut Command) -> io::Result<ExitStatus> {
    cmd.status()
}

fn check_status(cmd: &mut Command, label: &str) -> Result<(), String> {
    let st = run_status(cmd).map_err(|e| format!("failed to run {label}: {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("{label} exited with status {st}"))
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn info_plist(spec: &AppSpec) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD Property List 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>{display}</string>
	<key>CFBundleExecutable</key>
	<string>{exec}</string>
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>
	<key>CFBundleIconName</key>
	<string>AppIcon</string>
	<key>CFBundleIdentifier</key>
	<string>{id}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>LSApplicationCategoryType</key>
	<string>{category}</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
	<key>NSRequiresAquaSystemAppearance</key>
	<false/>
</dict>
</plist>
"#,
        display = xml_escape(spec.app_name.trim_end_matches(".app")),
        exec = xml_escape(spec.exec_name),
        id = xml_escape(spec.bundle_id),
        name = xml_escape(spec.app_name.trim_end_matches(".app")),
        version = xml_escape(spec.version),
        category = xml_escape(spec.category),
    )
}

fn make_icns(png: &Path, resources: &Path, work: &Path) -> Result<(), String> {
    let iconset = work.join(format!("icon-{}.iconset", std::process::id()));
    if iconset.exists() {
        fs::remove_dir_all(&iconset).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&iconset).map_err(|e| e.to_string())?;

    let variants: [(u32, u32, &str); 10] = [
        (16, 16, "icon_16x16.png"),
        (32, 16, "icon_16x16@2x.png"),
        (32, 32, "icon_32x32.png"),
        (64, 32, "icon_32x32@2x.png"),
        (128, 128, "icon_128x128.png"),
        (256, 128, "icon_128x128@2x.png"),
        (256, 256, "icon_256x256.png"),
        (512, 256, "icon_256x256@2x.png"),
        (512, 512, "icon_512x512.png"),
        (1024, 512, "icon_512x512@2x.png"),
    ];
    for (px, _, name) in variants {
        check_status(
            Command::new("sips")
                .arg("-z")
                .arg(px.to_string())
                .arg(px.to_string())
                .arg(png)
                .arg("--out")
                .arg(iconset.join(name)),
            "sips",
        )?;
    }
    let icns = resources.join("AppIcon.icns");
    check_status(
        Command::new("iconutil")
            .arg("-c")
            .arg("icns")
            .arg(&iconset)
            .arg("-o")
            .arg(&icns),
        "iconutil",
    )?;
    fs::remove_dir_all(&iconset).ok();
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    if dst.exists() {
        fs::remove_dir_all(dst)?;
    }
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf();
    std::env::set_current_dir(&repo).map_err(|e| e.to_string())?;

    let only_package = std::env::args().any(|a| a == "--no-build");
    if !only_package {
        println!("Building Sam Apps release binary (pure Rust / Metal)...");
        let mut cargo = Command::new("cargo");
        cargo
            .arg("build")
            .arg("--release")
            .arg("-p")
            .arg("sam-desktop");
        for app in APPS {
            cargo.arg("--bin").arg(app.bin);
        }
        check_status(&mut cargo, "cargo build --release")?;
    }

    let out_root = repo.join("target/macos");
    fs::create_dir_all(&out_root).map_err(|e| e.to_string())?;
    let home_apps = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/Users/Shared"))
        .join("Applications");
    fs::create_dir_all(&home_apps).ok();

    let apps_dir = PathBuf::from("/Applications");
    let can_install_system = apps_dir.exists() && is_writable(&apps_dir);

    for spec in APPS {
        let bin_src = repo.join("target/release").join(spec.exec_name);
        if !bin_src.exists() {
            return Err(format!("missing release binary {}", bin_src.display()));
        }
        let staging = out_root.join(spec.app_name);
        if staging.exists() {
            fs::remove_dir_all(&staging).map_err(|e| e.to_string())?;
        }
        let contents = staging.join("Contents");
        let macos_dir = contents.join("MacOS");
        let resources = contents.join("Resources");
        fs::create_dir_all(&macos_dir).map_err(|e| e.to_string())?;
        fs::create_dir_all(&resources).map_err(|e| e.to_string())?;
        fs::copy(&bin_src, macos_dir.join(spec.exec_name)).map_err(|e| e.to_string())?;
        fs::write(contents.join("Info.plist"), info_plist(spec)).map_err(|e| e.to_string())?;
        let png = repo.join(spec.icon_png);
        make_icns(&png, &resources, &out_root)?;

        // PkgInfo for classic Finder polish.
        fs::write(contents.join("PkgInfo"), b"APPL????").map_err(|e| e.to_string())?;

        check_status(
            Command::new("codesign")
                .arg("--force")
                .arg("--deep")
                .arg("--sign")
                .arg("-")
                .arg(&staging),
            "codesign",
        )?;
        check_status(
            Command::new("codesign")
                .arg("--verify")
                .arg("--deep")
                .arg("--strict")
                .arg(&staging),
            "codesign --verify",
        )?;

        let dest_dir = if can_install_system {
            apps_dir.clone()
        } else {
            home_apps.clone()
        };
        let dest = dest_dir.join(spec.app_name);
        copy_dir_recursive(&staging, &dest)
            .map_err(|e| format!("installing {}: {e}", dest.display()))?;
        let _ = Command::new("touch").arg(&dest).status();
        register_launch_services(&dest);
        println!(
            "Installed and signed {} (verified via codesign)",
            dest.display()
        );
    }

    Ok(())
}

fn is_writable(dir: &Path) -> bool {
    // Safe writability check by testing a temporary file in the directory.
    let probe = dir.join(format!(".sam-desktop-write-probe-{}", std::process::id()));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn register_launch_services(app: &Path) {
    let lsregister = "/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/Support/lsregister";
    if Path::new(lsregister).exists() {
        let _ = Command::new(lsregister).arg("-f").arg(app).status();
    }
}
