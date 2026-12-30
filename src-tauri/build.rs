use std::{env, fs, io, process::Command};

/// 검사나 개발 빌드에는 설치 파일에 넣을 `usage-bridge`가 없어도 된다.
const WITHOUT_BRIDGE: &str = "--without-bridge";

/// 설치 파일에 넣을 `usage-bridge`는 `scripts/build-bridge.cjs`가 만든다.
/// 릴리스 빌드에서는 확인하지 않는다. 빠뜨리면 빌드가 실패해야 한다.
fn bridge_is_missing() -> io::Result<bool> {
    let var = |name| env::var(name).map_err(io::Error::other);
    if var("PROFILE")? == "release" {
        return Ok(false);
    }
    let target = var("TARGET")?;
    let exe = if target.contains("windows") {
        ".exe"
    } else {
        ""
    };
    // 나중에 만들어지면 다시 실행되도록 폴더를 지켜본다.
    fs::create_dir_all("binaries")?;
    println!("cargo:rerun-if-changed=binaries");
    let bridge = fs::metadata(format!("binaries/usage-bridge-{target}{exe}"));
    Ok(!bridge.is_ok_and(|file| file.len() > 0))
}

/// Tauri는 `externalBin`을 `target/debug/usage-bridge`에 복사한다. 빈 파일로 자리를 채우면 Cargo가 그곳에 만든
/// 진짜 실행 파일을 덮어 테스트가 실패하므로, 파일이 없으면 설정에서 뺀다.
fn build_without_bridge() -> io::Result<()> {
    let mut config = match env::var("TAURI_CONFIG") {
        Ok(text) => serde_json::from_str(&text)?,
        Err(_) => serde_json::Value::Null,
    };
    config["bundle"]["externalBin"] = serde_json::Value::Null;
    let status = Command::new(env::current_exe()?)
        .arg(WITHOUT_BRIDGE)
        .env("TAURI_CONFIG", config.to_string())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("tauri-build 실패"))
    }
}

fn main() -> io::Result<()> {
    if env::args().any(|arg| arg == WITHOUT_BRIDGE) || !bridge_is_missing()? {
        tauri_build::build();
        return Ok(());
    }
    build_without_bridge()
}
