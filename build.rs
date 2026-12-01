fn main() {
    println!("cargo:rerun-if-changed=assets/ytm-lite.ico");
    #[cfg(target_os = "windows")]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/ytm-lite.ico");
            if let Err(err) = res.compile() {
                panic!("Falha ao embutir ícone do Windows (assets/ytm-lite.ico): {err}");
            }
        }
    }
}
