fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_REPOSITORY");
    if let Ok(repo)=std::env::var("GITHUB_REPOSITORY") {
        if repo.split('/').count()==2 && repo.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-/".contains(&b)) {
            println!("cargo:rustc-env=UPDAINIUM_BUILD_REPOSITORY={repo}");
        }
    }
    println!("cargo:rerun-if-env-changed=UPDAINIUM_RELEASE_NOTICES");
    for path in ["../LICENSE","../LEGAL.md","../third-party/README.md","../third-party/fxtranslate/LICENSE","../third-party/material-symbols/LICENSE"] { println!("cargo:rerun-if-changed={path}"); }
    let notice=if let Some(path)=std::env::var_os("UPDAINIUM_RELEASE_NOTICES"){
        println!("cargo:rerun-if-changed={}",std::path::Path::new(&path).display());
        let text=std::fs::read_to_string(path).expect("distribution notices");
        assert!(text.starts_with("UPDAINIUM-RELEASE-NOTICES-V1\n")&&text.ends_with("\nEND UPDAINIUM-RELEASE-NOTICES-V1\n"),"Incomplete release notices");
        text
    }else{
        format!("DEVELOPMENT BUILD: complete dependency notices were not collected.\n\n{}\n{}\n{}\n{}\n{}",include_str!("../LICENSE"),include_str!("../LEGAL.md"),include_str!("../third-party/README.md"),include_str!("../third-party/fxtranslate/LICENSE"),include_str!("../third-party/material-symbols/LICENSE"))
    };
    std::fs::write(std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("distribution-notices.txt"),notice).expect("write distribution notices");
    tauri_build::build()
}
