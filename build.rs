fn main() {
    #[cfg(windows)]
    {
        winres::WindowsResource::new()
            .set_icon("app-icon.ico")
            .compile()
            .expect("failed to embed Windows icon resource");
    }
}
