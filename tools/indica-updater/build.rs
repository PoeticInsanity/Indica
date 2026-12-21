use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=INDICA_UPDATE_PAYLOAD");
    let payload = env::var_os("INDICA_UPDATE_PAYLOAD").expect(
        "set INDICA_UPDATE_PAYLOAD to the update payload zip before building indica-updater",
    );
    let payload = PathBuf::from(payload);
    println!("cargo:rerun-if-changed={}", payload.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo"));
    fs::copy(&payload, out.join("payload.zip"))
        .unwrap_or_else(|e| panic!("copy update payload {}: {e}", payload.display()));
}
