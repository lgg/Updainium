fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_REPOSITORY");
    if let Ok(repo)=std::env::var("GITHUB_REPOSITORY") {
        if repo.split('/').count()==2 && repo.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-/".contains(&b)) {
            println!("cargo:rustc-env=UPDAINIUM_BUILD_REPOSITORY={repo}");
        }
    }
    tauri_build::build()
}
