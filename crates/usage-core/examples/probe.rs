//! 이 컴퓨터에 설치된 도구의 실제 사용량을 출력한다. 도구 자체의 사용량 화면과 대조할 때 쓴다.
//!
//! cargo run -p usage-core --example probe
//! cargo run -p usage-core --example probe -- claude-code=/path/to/claude

use usage_core::{Config, Provider, collect_all};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = Config::from_env()?;
    for arg in std::env::args().skip(1) {
        let (id, path) = arg.split_once('=').ok_or("형식: 도구=실행 파일 경로")?;
        let provider = Provider::from_id(id).ok_or_else(|| format!("모르는 도구: {id}"))?;
        config.programs.push((provider, path.into()));
    }
    println!("{}", serde_json::to_string_pretty(&collect_all(&config))?);
    Ok(())
}
