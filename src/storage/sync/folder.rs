//! Все имена порождает Silqo. Работаем лишь с прямыми дочерними файлами
//! выделенной папки, без переходов по ссылкам и без произвольных путей из UI.
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use super::{Error, MAX_DEVICES, MAX_FILE, Paths, Result, digest, valid_id};

pub(super) fn destination(paths: &Paths, root: &Path) -> Result<PathBuf> {
    if !root.is_absolute() {
        return Err(Error::Folder);
    }
    let parent = root.canonicalize().map_err(|_| Error::Folder)?;
    let profile = paths.root.canonicalize().map_err(|_| Error::Storage)?;
    // Системный диалог может дополнить выбранный путь до единственной
    // подпапки. Повторный выбор хранилища не должен создавать второе.
    let dir = if parent
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Silqo Sync"))
    {
        parent
    } else {
        parent.join("Silqo Sync")
    };
    if dir.starts_with(&profile) || profile.starts_with(&dir) {
        return Err(Error::Folder);
    }
    Ok(dir)
}

fn check(root: &Path) -> Result<()> {
    let meta = root.symlink_metadata().map_err(|_| Error::Folder)?;
    if !meta.file_type().is_dir() || root.canonicalize().map_err(|_| Error::Folder)? != root {
        return Err(Error::Folder);
    }
    Ok(())
}

pub(super) fn list(root: &Path) -> Result<Vec<String>> {
    match fs::create_dir(root) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(_) => return Err(Error::Folder),
    }
    check(root)?;
    let mut ids = Vec::new();
    for row in fs::read_dir(root).map_err(|_| Error::Folder)? {
        let row = row.map_err(|_| Error::Folder)?;
        let name = row.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".silqo")) else {
            continue;
        };
        if !valid_id(id) || !row.file_type().map_err(|_| Error::Folder)?.is_file() {
            return Err(Error::Format);
        }
        if ids.len() >= MAX_DEVICES {
            return Err(Error::Limit);
        }
        ids.push(id.to_owned());
    }
    Ok(ids)
}

pub(super) fn get(root: &Path, id: &str) -> Result<Vec<u8>> {
    check(root)?;
    let path = root.join(format!("{id}.silqo"));
    let meta = path.symlink_metadata().map_err(|_| Error::Folder)?;
    if !meta.is_file() || path.canonicalize().map_err(|_| Error::Folder)? != path {
        return Err(Error::Folder);
    }
    if meta.len() > MAX_FILE as u64 {
        return Err(Error::Limit);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| Error::Folder)?;
    if bytes.len() > MAX_FILE {
        return Err(Error::Limit);
    }
    Ok(bytes)
}

pub(super) fn put(root: &Path, id: &str, bytes: &[u8], prior: Option<&String>) -> Result<()> {
    check(root)?;
    let path = root.join(format!("{id}.silqo"));
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| Error::Folder)?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| Error::Folder)?;
    if let Some(expected) = prior {
        // Один файл на устройство. При наличии чужой правки не заменяем его
        // даже в случае копирования профиля вместе с номером устройства.
        if digest(&get(root, id)?) != *expected {
            return Err(Error::Changed);
        }
        file.persist(path).map_err(|_| Error::Folder)?;
    } else {
        file.persist_noclobber(path).map_err(|_| Error::Changed)?;
    }
    Ok(())
}
