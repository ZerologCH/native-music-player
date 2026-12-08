fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "android" {
        // cpal -> oboe-sys compiles C++ (operator new/delete, exceptions, RTTI).
        // Pass -lc++_static -lc++abi directly to the Android NDK clang linker so
        // libnative_music_player_android.so has ZERO unresolved C++ symbols at dlopen()
        // time and needs no separate libc++_shared.so.
        println!("cargo:rustc-link-arg=-lc++_static");
        println!("cargo:rustc-link-arg=-lc++abi");
        // Android 16 (API 36) 16 KB ELF page-size alignment.
        println!("cargo:rustc-link-arg=-Wl,-z,max-page-size=16384");
    }
}
