//! Signs a Krayumi plugin (#404).
//!
//! ```text
//! krayumi-sign-plugin new-key <key file>          make a key (keep it secret, keep a copy)
//! krayumi-sign-plugin sign <key file> <plugin>    sign a .krayumi-plugin in place
//! krayumi-sign-plugin check <plugin>              say who signed it, if anyone
//! ```
//!
//! Sign every version of a plugin with the same key: Krayumi installs an update only when
//! it's signed with the key of the one installed.

use krayumi_plugins::sign;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = match args.as_slice() {
        ["new-key", file] => new_key(file),
        ["sign", key, plugin] => sign_file(key, plugin),
        ["check", plugin] => check(plugin),
        _ => Err("usage:\n  krayumi-sign-plugin new-key <key file>\n  krayumi-sign-plugin sign <key file> <plugin>\n  krayumi-sign-plugin check <plugin>".into()),
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn new_key(file: &str) -> Result<(), String> {
    if std::path::Path::new(file).exists() {
        return Err(format!("{file} is there already: not replaced"));
    }
    let key = ed25519_dalek::SigningKey::from_bytes(&rand::random::<[u8; 32]>());
    std::fs::write(file, sign::key_to_text(&key) + "\n").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
    }
    let public = base64_of(&key.verifying_key().to_bytes());
    println!("Key made: {file} (keep it secret and keep a copy)");
    println!(
        "Its public half, as Krayumi shows it: {}",
        sign::short(&public)
    );
    Ok(())
}

fn sign_file(key: &str, plugin: &str) -> Result<(), String> {
    let key = sign::key_from_text(&std::fs::read_to_string(key).map_err(|e| e.to_string())?)?;
    let bytes = std::fs::read(plugin).map_err(|e| e.to_string())?;
    // (only a plugin Krayumi would read is signed)
    krayumi_plugins::Plugin::read(&bytes)?;
    let signed = sign::sign(&bytes, &key)?;
    krayumi_plugins::Plugin::read(&signed)?;
    std::fs::write(plugin, signed).map_err(|e| e.to_string())?;
    println!("Signed: {plugin}");
    Ok(())
}

fn check(plugin: &str) -> Result<(), String> {
    let bytes = std::fs::read(plugin).map_err(|e| e.to_string())?;
    let p = krayumi_plugins::Plugin::read(&bytes)?;
    match p.signer {
        Some(k) => println!("{}: signed by key {}", p.manifest.name, sign::short(&k)),
        None => println!("{}: not signed", p.manifest.name),
    }
    Ok(())
}

fn base64_of(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}
