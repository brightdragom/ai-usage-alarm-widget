use std::{env, fs, io, path::Path};

/// 설치 파일에 넣을 `usage-bridge`는 `scripts/build-bridge.cjs`가 만든다.
/// 검사만 할 때도 파일이 있어야 빌드되므로 개발 빌드에서는 빈 파일로 대신한다.
/// 릴리스 빌드에서는 만들지 않는다. 빠뜨리면 빌드가 실패해야 한다.
fn placeholder_bridge() -> io::Result<()> {
    let var = |name| env::var(name).map_err(io::Error::other);
    if var("PROFILE")? == "release" {
        return Ok(());
    }
    let target = var("TARGET")?;
    let exe = if target.contains("windows") {
        ".exe"
    } else {
        ""
    };
    let path = Path::new("binaries").join(format!("usage-bridge-{target}{exe}"));
    if !path.exists() {
        fs::create_dir_all("binaries")?;
        fs::write(path, "")?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    placeholder_bridge()?;
    tauri_build::build();
    Ok(())
}
