fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=locales");
    if let Err(e) = craft_i18n_build::Catalogs::new("translationcraft").app_dir("locales").write("craft_i18n.rs") {
        println!("cargo::error={e}");
    }
}
