//! Embeds the application icon into the Windows executable so Explorer, the
//! taskbar and installers show it. Does nothing on other platforms.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/myterm.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/icon/myterm.ico");
        resource
            .compile()
            .expect("failed to embed the Windows icon resource");
    }
}
