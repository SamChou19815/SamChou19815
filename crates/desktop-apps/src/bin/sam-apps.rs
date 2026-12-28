fn main() {
    #[cfg(target_os = "macos")]
    let result = sam_desktop::native::run();
    #[cfg(not(target_os = "macos"))]
    let result = sam_desktop::mega::run();

    if let Err(e) = result {
        eprintln!("Sam Apps failed: {e}");
        std::process::exit(1);
    }
}
