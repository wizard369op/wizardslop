//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`. Only a Windows target has D3D12.

fn main() {
    println!("cargo:rerun-if-changed=d3d12ma");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false);
    // `cc` defines no NDEBUG, so D3D12MA's `assert`s would run on every
    // allocation in the release and diag builds too; only a debug build
    // keeps them.
    if std::env::var("PROFILE").as_deref() != Ok("debug") {
        build.define("NDEBUG", None);
    }
    build.compile("larp_d3d12ma");
}
