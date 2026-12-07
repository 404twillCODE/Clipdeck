use super::*;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, FILE_DISPOSITION_INFO,
};
#[cfg(unix)]
pub fn identity(file: &File) -> Result<String> {
    Ok(crate::posix::identity(file)?)
}
#[cfg(windows)]
pub fn identity(file: &File) -> Result<String> {
    let mut data: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(format!(
        "{}:{}:{}",
        data.dwVolumeSerialNumber, data.nFileIndexHigh, data.nFileIndexLow
    ))
}
pub fn recover(db: &mut Connection, dir: &Path) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rows = {
        let mut q =
            tx.prepare("SELECT id,source,digest,path,stage,identity FROM intents ORDER BY id")?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    for (id, source, digest, path, stage, expected) in rows {
        if Path::new(&path).parent() != Some(dir) || Path::new(&stage).parent() != Some(dir) {
            continue;
        }
        let matches = |p: &str| -> Result<bool> {
            match File::open(p) {
                Ok(f) => Ok(identity(&f)? == expected),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(e.into()),
            }
        };
        if matches(&path)? {
            tx.execute(
                "INSERT OR IGNORE INTO clips(source,digest,path) VALUES (?,?,?)",
                params![source, digest, path],
            )?;
            tx.execute(
                "INSERT INTO moves(source,digest,path,state) VALUES (?,?,?,'recovered')",
                params![source, digest, path],
            )?;
        }
        if matches(&stage)? {
            fs::remove_file(stage)?;
        }
        tx.execute("DELETE FROM intents WHERE id=?", [id])?;
    }
    tx.commit()?;
    Ok(())
}
/// Whether these are two names of one file, so that removing the first keeps the video.
pub fn second_name(source: &Path, destination: &Path) -> Result<bool> {
    let (a, b) = (File::open(source)?, File::open(destination)?);
    Ok(identity(&a)? == identity(&b)?
        && links(&a)? > 1
        && source.canonicalize()? != destination.canonicalize()?)
}
#[cfg(unix)]
fn links(file: &File) -> Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink())
}
#[cfg(windows)]
fn links(file: &File) -> Result<u64> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut data: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(u64::from(data.nNumberOfLinks))
}
/// Delete only the source whose contents still match the published copy. macOS cannot
/// delete through an open file, so the name must still lead to the file that was checked.
#[cfg(unix)]
pub fn finish_move(source: &Path, destination: &Path, full: bool) -> Result<()> {
    if second_name(source, destination)? {
        return crate::posix::delete_opened(&exclusive(source)?, source);
    }
    let mut input = exclusive(source)?;
    let mut output = exclusive(destination)?;
    ensure!(
        identity(&input)? != identity(&output)?
            && input.metadata()?.len() == output.metadata()?.len()
            && fingerprint(&mut input, full)? == fingerprint(&mut output, full)?,
        "Source changed since verification"
    );
    crate::posix::delete_opened(&input, source)
}
/// Delete only the source handle whose contents still match the published copy.
#[cfg(windows)]
pub fn finish_move(source: &Path, destination: &Path, full: bool) -> Result<()> {
    if second_name(source, destination)? {
        return Ok(fs::remove_file(source)?);
    }
    let mut input = File::options()
        .access_mode(0x80000000 | 0x10000)
        .share_mode(0)
        .open(source)?;
    let mut output = exclusive(destination)?;
    ensure!(
        identity(&input)? != identity(&output)?
            && input.metadata()?.len() == output.metadata()?.len()
            && fingerprint(&mut input, full)? == fingerprint(&mut output, full)?,
        "Source changed since verification"
    );
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe {
        SetFileInformationByHandle(
            input.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_file_recovered_after_interruption() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let mut db = open_db(&dir.join("db"))?;
        let stage = dir.join(".clip-manager-test.partial");
        let dest = dir.join("001.mp4");
        fs::write(&stage, b"saved")?;
        let mut file = File::open(&stage)?;
        let identity = identity(&file)?;
        let digest = fingerprint(&mut file, false)?;
        drop(file);
        db.execute(
            "INSERT INTO intents(source,digest,path,stage,identity) VALUES ('test',?,?,?,?)",
            params![digest, dest.to_str(), stage.to_str(), identity],
        )?;
        fs::rename(stage, &dest)?;
        recover(&mut db, &dir)?;
        recover(&mut db, &dir)?;
        assert_eq!(
            db.query_row("SELECT count(*) FROM clips", [], |r| r.get::<_, i64>(0))?,
            1
        );
        assert_eq!(fs::read(dest)?, b"saved");
        Ok(())
    }
    #[test]
    fn two_workers_publish_consecutive_numbers() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let src = temp.path().join("src");
        let dest = temp.path().join("out");
        fs::create_dir(&src)?;
        fs::create_dir(&dest)?;
        let database = temp.path().join("db");
        open_db(&database)?;
        let threads = (0..2)
            .map(|i| {
                let path = src.join(format!("clip{i}.mp4"));
                fs::write(&path, i.to_string()).unwrap();
                let db = database.clone();
                let dir = dest.clone();
                std::thread::spawn(move || copy_numbered(&mut open_db(&db)?, &path, &dir, false))
            })
            .collect::<Vec<_>>();
        for thread in threads {
            thread.join().unwrap()?;
        }
        assert!(dest.join("001.mp4").exists() && dest.join("002.mp4").exists());
        assert!(separate(&src, &src).is_err());
        Ok(())
    }
}
