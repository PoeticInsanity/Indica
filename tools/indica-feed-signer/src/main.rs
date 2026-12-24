//! Local-only Indica updater feed signer (schema 2). Never ships in releases.
//! Keep the 32-byte hex signing seed outside the repository.
//!
//! Usage:
//!   indica-feed-signer pubkey <keyfile>
//!   indica-feed-signer sign <keyfile> <unsigned-latest.json> <signed-latest.json>
//!   indica-feed-signer verify <public-key-hex> <signed-latest.json>

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde_json::Value;
use std::env;
use std::fs;
use std::process::ExitCode;

fn key(path: &str) -> Result<SigningKey, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let bytes = hex::decode(text.trim()).map_err(|e| format!("key hex: {e}"))?;
    let bytes: [u8; 32] = bytes.try_into().map_err(|_| "key must be 32 bytes".to_owned())?;
    Ok(SigningKey::from_bytes(&bytes))
}

fn field<'a>(v: &'a Value, name: &str) -> Result<&'a str, String> {
    v.get(name).and_then(Value::as_str).ok_or_else(|| format!("missing string field {name}"))
}

fn canonical(v: &Value) -> Result<Vec<u8>, String> {
    let schema = v.get("schema").and_then(Value::as_u64).ok_or("missing schema")?;
    if schema != 2 {
        return Err(format!("unsupported feed schema {schema}"));
    }
    let size = v.get("payload_size").and_then(Value::as_u64).ok_or("missing payload_size")?;
    let message = format!(
        "indica-update-v2\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        schema,
        field(v, "channel")?,
        field(v, "version")?,
        field(v, "build_id")?,
        field(v, "published")?,
        field(v, "payload_url")?,
        field(v, "payload_sha256")?,
        size,
        field(v, "notes")?,
    );
    Ok(message.into_bytes())
}

fn verifying_key(pubkey_hex: &str) -> Result<VerifyingKey, String> {
    let pub_bytes: [u8; 32] = hex::decode(pubkey_hex.trim())
        .map_err(|e| format!("public key hex: {e}"))?
        .try_into()
        .map_err(|_| "public key must be 32 bytes".to_owned())?;
    VerifyingKey::from_bytes(&pub_bytes).map_err(|e| format!("public key: {e}"))
}

fn signature_bytes(v: &Value) -> Result<Signature, String> {
    let sig_bytes: [u8; 64] = hex::decode(field(v, "signature")?.trim())
        .map_err(|e| format!("signature hex: {e}"))?
        .try_into()
        .map_err(|_| "signature must be 64 bytes".to_owned())?;
    Ok(Signature::from_bytes(&sig_bytes))
}

fn write_signed(output: &str, mut v: Value, sig: Signature) -> Result<(), String> {
    v.as_object_mut()
        .ok_or("unsigned feed must be a JSON object")?
        .insert("signature".into(), Value::String(hex::encode(sig.to_bytes())));
    let mut text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    text.push('\n');
    fs::write(output, text).map_err(|e| format!("{output}: {e}"))?;
    eprintln!("signed {output}");
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, keyfile] if cmd == "pubkey" => {
            let sk = key(keyfile)?;
            println!("{}", hex::encode(sk.verifying_key().to_bytes()));
        }
        [cmd, keyfile, input, output] if cmd == "sign" => {
            let sk = key(keyfile)?;
            let text = fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("feed JSON: {e}"))?;
            let sig = sk.sign(&canonical(&v)?);
            write_signed(output, v, sig)?;
        }
        [cmd, pubkey_hex, input] if cmd == "verify" => {
            let verifying = verifying_key(pubkey_hex)?;
            let text = fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("feed JSON: {e}"))?;
            verifying
                .verify_strict(&canonical(&v)?, &signature_bytes(&v)?)
                .map_err(|_| "signature is not valid for this public key".to_owned())?;
            println!("ok channel={} version={}", field(&v, "channel")?, field(&v, "version")?);
        }
        _ => {
            return Err(
                "usage: pubkey <keyfile> | sign <keyfile> <unsigned-latest.json> <signed-latest.json> | verify <public-key-hex> <signed-latest.json>".into(),
            );
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
