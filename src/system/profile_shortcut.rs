//! Ярлык запускает только Silqo и явно выбирает профиль, включая основной.
//! Ни имя, ни адрес сайта не попадают в аргументы запуска.
use std::{io, path::Path};

use crate::{
    storage::profiles::{Entry, Error, valid_id},
    ui::Language,
};

pub fn create(entry: &Entry, language: Language) -> Result<(), Error> {
    let dirs = directories::UserDirs::new().ok_or(Error::Shortcut)?;
    let dir = dirs.desktop_dir().ok_or(Error::Shortcut)?;
    let exe = std::env::current_exe().map_err(|_| Error::Shortcut)?;
    write(dir, &exe, entry, language)
}

fn label(entry: &Entry, language: Language) -> String {
    let name = match (entry.name.as_str(), language) {
        ("", Language::Ru) => "Основной",
        ("", Language::En) => "Default",
        (name, _) => name,
    };
    let clean = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let clean = clean.trim_end_matches([' ', '.']);
    let suffix = if clean.is_empty() { &entry.id } else { clean };
    format!("Silqo — {suffix}")
}

fn write(dir: &Path, exe: &Path, entry: &Entry, language: Language) -> Result<(), Error> {
    if !dir.is_dir()
        || !exe.is_absolute()
        || !valid_id(&entry.id)
        || entry.name.chars().any(char::is_control)
    {
        return Err(Error::Shortcut);
    }
    let name = label(entry, language);
    let extension = if cfg!(windows) { ".lnk" } else { ".desktop" };
    let link = dir.join(format!("{name}{extension}"));
    if link.symlink_metadata().is_ok() {
        return Err(Error::Exists);
    }
    let temp = tempfile::Builder::new()
        .suffix(extension)
        .tempfile_in(dir)
        .map_err(|_| Error::Shortcut)?;
    let argument = format!("--profile={}", entry.id);
    #[cfg(windows)]
    let path = {
        let path = temp.into_temp_path();
        super::windows::write_link(exe, &path, &argument).map_err(|_| Error::Shortcut)?;
        path
    };
    #[cfg(target_os = "linux")]
    let path = {
        use std::{io::Write, os::unix::fs::PermissionsExt};
        let text = desktop_file(&name, exe, &argument)?;
        let mut temp = temp;
        temp.write_all(text.as_bytes())
            .map_err(|_| Error::Shortcut)?;
        temp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o700))
            .map_err(|_| Error::Shortcut)?;
        temp.into_temp_path()
    };
    // Даже если другой процесс успел первым, существующий файл остаётся целым.
    path.persist_noclobber(link).map_err(|e| {
        if e.error.kind() == io::ErrorKind::AlreadyExists {
            Error::Exists
        } else {
            Error::Shortcut
        }
    })
}

#[cfg(target_os = "linux")]
fn desktop_file(name: &str, exe: &Path, argument: &str) -> Result<String, Error> {
    let path = exe.to_str().ok_or(Error::Shortcut)?;
    if path.chars().any(char::is_control) {
        return Err(Error::Shortcut);
    }
    // Exec проходит два разбора: строковое значение .desktop, затем кавычки Exec.
    let mut quoted = String::new();
    for c in path.chars() {
        match c {
            '%' => quoted.push('%'),
            '\\' => quoted.push_str(r"\\\"),
            '"' | '$' | '`' => quoted.push_str(r"\\"),
            _ => {}
        }
        quoted.push(c);
    }
    let icon = exe.with_file_name("icons").join("silqo-browser.svg");
    let icon = if icon.is_file() {
        icon.to_str().ok_or(Error::Shortcut)?.replace('\\', r"\\")
    } else {
        "silqo-browser".into()
    };
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\" {argument}\nIcon={icon}\nTerminal=false\nCategories=Network;WebBrowser;\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn shortcut_is_local_and_never_replaces_files() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let exe = std::env::current_exe()?;
        let entry = Entry {
            id: "0123456789abcdef".into(),
            name: "../Работа:\\\"?".into(),
        };
        write(tmp.path(), &exe, &entry, Language::Ru)?;
        let items: Vec<_> = fs::read_dir(tmp.path())?.collect::<io::Result<_>>()?;
        assert_eq!(items.len(), 1);
        let link = items[0].path();
        assert_eq!(link.parent(), Some(tmp.path()));
        let bytes = fs::read(&link)?;
        assert_eq!(
            write(tmp.path(), &exe, &entry, Language::Ru),
            Err(Error::Exists)
        );
        assert_eq!(fs::read(&link)?, bytes);
        #[cfg(windows)]
        {
            assert_eq!(link.extension().and_then(|s| s.to_str()), Some("lnk"));
            let arg: Vec<u8> = "--profile=0123456789abcdef"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            assert!(bytes.windows(arg.len()).any(|w| w == arg));
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(link.metadata()?.permissions().mode() & 0o777, 0o700);
            let text = String::from_utf8(bytes)?;
            assert!(text.contains(&format!(
                "Exec=\"{}\" --profile={}\n",
                exe.display(),
                entry.id
            )));
        }
        let mut entry = Entry {
            id: "default".into(),
            name: "".into(),
        };
        assert_eq!(label(&entry, Language::En), "Silqo — Default");
        assert_eq!(label(&entry, Language::Ru), "Silqo — Основной");
        entry.name = "Work\nExec=wrong".into();
        assert_eq!(
            write(tmp.path(), &exe, &entry, Language::Ru),
            Err(Error::Shortcut)
        );
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn portable_shortcut_uses_the_bundled_icon() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let exe = tmp.path().join("silqo-browser");
        let icons = tmp.path().join("icons");
        let icon = icons.join("silqo-browser.svg");
        let shortcut = || desktop_file("Silqo", &exe, "--profile=default");
        assert!(shortcut()?.lines().any(|line| line == "Icon=silqo-browser"));
        fs::create_dir(&icons)?;
        fs::write(&icon, include_bytes!("../../assets/logo.svg"))?;
        let expected = format!("Icon={}", icon.display());
        assert!(shortcut()?.lines().any(|line| line == expected));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exec_escapes_special_characters_without_a_shell() -> anyhow::Result<()> {
        let path = Path::new("/home/test/a $x \" Silqo %U/silqo");
        let text = desktop_file("Silqo", path, "--profile=default")?;
        assert!(text.contains(r#"Exec="/home/test/a \\$x \\" Silqo %%U/silqo" --profile=default"#));
        assert!(desktop_file("Silqo", Path::new("/tmp/a\nb"), "--profile=default").is_err());
        Ok(())
    }
}
