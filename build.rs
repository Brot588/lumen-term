fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/logo.ico");
        // Icon embedding is best-effort: if rc.exe is unavailable the build still succeeds.
        let _ = res.compile();
    }
}
