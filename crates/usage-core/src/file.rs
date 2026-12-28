//! 읽는 쪽이 쓰다 만 내용을 보지 않도록 파일을 통째로 바꾼다.

use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;
use std::{fs, thread};

/// 백신이나 다른 프로그램이 파일을 잠깐 열어 둔 동안 기다리는 시간. 모두 합해 2초다.
const RETRY: Duration = Duration::from_millis(50);
const RETRIES: u32 = 40;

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
    let mut retries = 0;
    while let Err(failed) = file.persist(&target) {
        if !is_in_use(&failed.error) || retries == RETRIES {
            return Err(failed.error);
        }
        retries += 1;
        file = failed.file;
        thread::sleep(RETRY);
    }
    Ok(())
}

/// Windows에서는 누군가 열어 둔 파일을 바꿀 수 없다. 권한이 없는 경우와 오류 번호가 같다.
fn is_in_use(error: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ACCESS_DENIED | SHARING_VIOLATION)
        )
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn waits_until_another_program_closes_the_file() {
        const FILE_SHARE_READ: u32 = 1;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "old").unwrap();
        let open = || {
            let mut options = fs::File::options();
            options.read(true).share_mode(FILE_SHARE_READ);
            options.open(&path).unwrap()
        };

        let reader = open();
        let closing = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            drop(reader);
        });
        replace(&path, b"new").unwrap();
        closing.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");

        // 계속 열려 있으면 포기하고, 원래 파일과 폴더를 그대로 둔다.
        let reader = open();
        assert!(replace(&path, b"newer").is_err());
        drop(reader);
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
