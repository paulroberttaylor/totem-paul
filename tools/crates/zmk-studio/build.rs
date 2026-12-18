//! Compile the vendored ZMK Studio protobuf files with the pure-Rust `protox` compiler,
//! so building does not need `protoc` installed.
fn main() {
    let files =
        ["studio", "core", "keymap", "behaviors", "meta"].map(|n| format!("proto/{n}.proto"));
    let fds = protox::compile(&files, ["proto"]).expect("compile protos");
    prost_build::Config::new()
        .compile_fds(fds)
        .expect("generate prost code");
    println!("cargo:rerun-if-changed=proto");
    println!("cargo:rerun-if-changed=build.rs");
}
