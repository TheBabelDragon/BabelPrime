fn main() {
    let m = babelprime_challenge::default_registry().expect("registry");
    let j = babelprime_challenge::manifest_to_json(&m).expect("json");
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "data/rsa-challenges/fixtures/registry-v0.1.0.json".into());
    std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).ok();
    std::fs::write(&path, &j).expect("write");
    println!(
        "wrote {path} ({} bytes) manifest_sha256={}",
        j.len(),
        m.manifest_sha256
    );
}
