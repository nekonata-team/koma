use std::fs::{File, TryLockError};
use std::path::Path;

pub(crate) fn try_lock(path: &Path) -> Result<Option<File>, String> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| format!("Could not open lock {}: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(format!("Could not lock {}: {e}", path.display())),
    }
}
