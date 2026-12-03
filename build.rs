fn main() {
    let destination = cmake::Config::new("native").build();

    println!(
        "cargo:rustc-link-search=native={}/lib",
        destination.display()
    );
    println!("cargo:rustc-link-lib=static=photo_codecs");
    println!("cargo:rustc-link-lib=static=heif");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-lib=static=turbojpeg-static");
        println!("cargo:rustc-link-lib=static=libde265");
    } else {
        println!("cargo:rustc-link-lib=static=turbojpeg");
        println!("cargo:rustc-link-lib=static=de265");
    }
    match std::env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        "linux" => println!("cargo:rustc-link-lib=dylib=stdc++"),
        "macos" => println!("cargo:rustc-link-lib=dylib=c++"),
        _ => {}
    }

    println!("cargo:rerun-if-changed=native/CMakeLists.txt");
    println!("cargo:rerun-if-changed=native/photo_codecs.cpp");
}
