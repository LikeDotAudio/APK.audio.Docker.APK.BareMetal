// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// Inline comment: Logic for main
//
// NOT GATED ON THE `python` FEATURE, since PLAN-883.01. It was until then: this
// script returned before compiling anything unless `CARGO_FEATURE_PYTHON` was
// set, so a default build wrote no `OUT_DIR/st2138.rs`, `src/codec.rs` had to be
// gated whole, and the one check that reads this codec's recipe was recorded as
// `skipped` in the crate's own default feature set — the only crate of the five
// PLAN-645.01 touched where that was still true.
//
// The reason for the gate was that `prost-build` 0.12 needs a `protoc` binary on
// the host, and un-gating makes that a requirement of every default build of this
// workspace. It already is one: both images that compile this workspace —
// `APK:BareMetal/Docker/Dockerfile` and `APK:audio:WebPortal/Docker/Dockerfile` —
// `apt-get install protobuf-compiler`, each naming smpte2138 as the reason, and
// nothing else in the tree builds these crates. The requirement was already paid
// for; only the assertion was being withheld.
fn main() {
    // Place the ST2138 .proto files under apkaudio-smpte2138/proto/.
    let proto_root = "proto";
    let protos = [
        "proto/menu.proto",
        "proto/device.proto",
        "proto/service.proto",
        "proto/language.proto",
        "proto/externalobject.proto",
        "proto/param.proto",
        "proto/constraint.proto",
    ];
    prost_build::Config::new()
        .compile_protos(&protos, &[proto_root])
        .expect("Failed to compile ST2138 protobufs (place .proto files in apkaudio-smpte2138/proto/)");
}
