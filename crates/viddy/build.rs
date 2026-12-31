fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/main.slint", config).expect("Slint UI failed to compile");
    println!("cargo:rerun-if-env-changed=APP_BUILD");
    println!("cargo:rerun-if-env-changed=APP_CHANNEL");
}
