//! 읽는 쪽이 쓰다 만 내용을 보지 않도록 파일을 통째로 바꾼다.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

pub(crate) fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    // 심볼릭 링크면 링크를 덮지 않고 가리키는 파일을 바꾼다. 설정을 dotfiles로 관리하는 경우다.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(contents)?;
    if let Ok(metadata) = fs::metadata(&target) {
        file.as_file().set_permissions(metadata.permissions())?;
    }
    file.persist(&target)?;
    Ok(())
}
