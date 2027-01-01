//! Системные окна выбора папки загрузок, CSV для паролей и резервной копии.
//!
//! Окно модальное для окна браузера и держит главный поток, пока открыто: Windows
//! (IFileDialog) и GTK крутят свои сообщения внутри, так что окно браузера
//! перерисовывается, а щелчки до него не доходят — как в любом «Открыть…».

use std::path::{Path, PathBuf};

/// Что выбирать.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Папку.
    Folder(crate::ui::Language),
    /// Существующий файл CSV.
    OpenCsv(crate::ui::Language),
    /// Куда сохранить файл CSV.
    SaveCsv(crate::ui::Language),
    Image(crate::ui::Language),
    Markdown(crate::ui::Language),
    OpenBackup(crate::ui::Language),
    SaveBackup(crate::ui::Language),
}

impl Pick {
    fn md(self) -> bool {
        matches!(self, Self::Markdown(_))
    }
    fn png(self) -> bool {
        matches!(self, Self::Image(_))
    }
    fn backup(self) -> bool {
        matches!(self, Self::OpenBackup(_) | Self::SaveBackup(_))
    }
    fn english(self) -> bool {
        matches!(
            self,
            Self::Folder(crate::ui::Language::En)
                | Self::Markdown(crate::ui::Language::En)
                | Self::Image(crate::ui::Language::En)
                | Self::OpenCsv(crate::ui::Language::En)
                | Self::SaveCsv(crate::ui::Language::En)
                | Self::OpenBackup(crate::ui::Language::En)
                | Self::SaveBackup(crate::ui::Language::En)
        )
    }
}

/// Окно выбора поверх окна браузера `owner`. `start` — с какой папки начать,
/// `name` — имя файла по умолчанию (для сохранения). `None` — человек закрыл окно.
#[cfg(windows)]
pub fn pick(
    owner: &tao::window::Window,
    what: Pick,
    title: &str,
    start: Option<&Path>,
    name: Option<&str>,
) -> Option<PathBuf> {
    use tao::platform::windows::WindowExtWindows;
    use windows::{
        Win32::{
            Foundation::HWND,
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
                FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
                IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
            },
        },
        core::{HSTRING, w},
    };

    let hwnd = HWND(owner.hwnd() as *mut _);
    // SAFETY: COM на главном потоке уже открыт (STA, WebView2); вызовы живых объектов,
    // строки живут до конца вызовов, PWSTR результата освобождаем CoTaskMemFree.
    unsafe {
        let dialog: IFileDialog = match what {
            Pick::Markdown(_) | Pick::Image(_) | Pick::SaveCsv(_) | Pick::SaveBackup(_) => {
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?
            }
            _ => CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?,
        };
        let mut options = dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        match what {
            Pick::Folder(_) => options |= FOS_PICKFOLDERS,
            Pick::Markdown(_) | Pick::Image(_) | Pick::SaveCsv(_) | Pick::SaveBackup(_) => {
                options |= FOS_OVERWRITEPROMPT
            }
            Pick::OpenCsv(_) | Pick::OpenBackup(_) => {}
        }
        dialog.SetOptions(options).ok()?;
        let _ = dialog.SetTitle(&HSTRING::from(title));
        if !matches!(what, Pick::Folder(_)) {
            let filters = [
                COMDLG_FILTERSPEC {
                    pszName: if what.md() {
                        w!("Markdown (*.md)")
                    } else if what.png() {
                        w!("Silqo (*.png)")
                    } else if what.backup() {
                        w!("Silqo (*.json)")
                    } else {
                        w!("CSV (*.csv)")
                    },
                    pszSpec: if what.md() {
                        w!("*.md")
                    } else if what.png() {
                        w!("*.png")
                    } else if what.backup() {
                        w!("*.json")
                    } else {
                        w!("*.csv")
                    },
                },
                COMDLG_FILTERSPEC {
                    pszName: if what.english() {
                        w!("All files")
                    } else {
                        w!("Все файлы")
                    },
                    pszSpec: w!("*.*"),
                },
            ];
            let _ = dialog.SetFileTypes(&filters);
            let _ = dialog.SetDefaultExtension(if what.md() {
                w!("md")
            } else if what.png() {
                w!("png")
            } else if what.backup() {
                w!("json")
            } else {
                w!("csv")
            });
        }
        if let Some(name) = name {
            let _ = dialog.SetFileName(&HSTRING::from(name));
        }
        if let Some(dir) = start.filter(|d| d.is_dir())
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(dir.as_os_str()),
                None,
            )
        {
            let _ = dialog.SetFolder(&item);
        }
        // Отмена — ERROR_CANCELLED, как и любая ошибка: выбора нет.
        dialog.Show(Some(hwnd)).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path.filter(|p| p.is_absolute())
    }
}

/// Linux: GTK FileChooser поверх окна браузера.
#[cfg(target_os = "linux")]
pub fn pick(
    owner: &tao::window::Window,
    what: Pick,
    title: &str,
    start: Option<&Path>,
    name: Option<&str>,
) -> Option<PathBuf> {
    use gtk::prelude::*;
    use tao::platform::unix::WindowExtUnix;

    let action = match what {
        Pick::Folder(_) => gtk::FileChooserAction::SelectFolder,
        Pick::OpenCsv(_) | Pick::OpenBackup(_) => gtk::FileChooserAction::Open,
        Pick::Markdown(_) | Pick::Image(_) | Pick::SaveCsv(_) | Pick::SaveBackup(_) => {
            gtk::FileChooserAction::Save
        }
    };
    let accept = match what {
        Pick::Folder(_) => {
            if what.english() {
                "Select"
            } else {
                "Выбрать"
            }
        }
        Pick::OpenCsv(_) | Pick::OpenBackup(_) => {
            if what.english() {
                "Open"
            } else {
                "Открыть"
            }
        }
        Pick::Markdown(_) | Pick::Image(_) | Pick::SaveCsv(_) | Pick::SaveBackup(_) => {
            if what.english() {
                "Save"
            } else {
                "Сохранить"
            }
        }
    };
    let dialog = gtk::FileChooserDialog::with_buttons(
        Some(title),
        Some(owner.gtk_window()),
        action,
        &[
            (
                if what.english() {
                    "Cancel"
                } else {
                    "Отмена"
                },
                gtk::ResponseType::Cancel,
            ),
            (accept, gtk::ResponseType::Accept),
        ],
    );
    dialog.set_modal(true);
    dialog.set_default_response(gtk::ResponseType::Accept);
    dialog.set_do_overwrite_confirmation(true);
    if !matches!(what, Pick::Folder(_)) {
        let files = gtk::FileFilter::new();
        files.set_name(Some(if what.md() {
            "Markdown (*.md)"
        } else if what.png() {
            "Silqo (*.png)"
        } else if what.backup() {
            "Silqo (*.json)"
        } else {
            "CSV (*.csv)"
        }));
        files.add_pattern(if what.md() {
            "*.md"
        } else if what.png() {
            "*.png"
        } else if what.backup() {
            "*.json"
        } else {
            "*.csv"
        });
        files.add_pattern(if what.md() {
            "*.MD"
        } else if what.png() {
            "*.PNG"
        } else if what.backup() {
            "*.JSON"
        } else {
            "*.CSV"
        });
        dialog.add_filter(files);
        let all = gtk::FileFilter::new();
        all.set_name(Some(if what.english() {
            "All files"
        } else {
            "Все файлы"
        }));
        all.add_pattern("*");
        dialog.add_filter(all);
    }
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        let _ = dialog.set_current_folder(dir);
    }
    if let Some(name) = name {
        dialog.set_current_name(name);
    }
    let picked = (dialog.run() == gtk::ResponseType::Accept)
        .then(|| dialog.filename())
        .flatten();
    dialog.close();
    picked.filter(|p| p.is_absolute())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn pick(
    _owner: &tao::window::Window,
    _what: Pick,
    _title: &str,
    _start: Option<&Path>,
    _name: Option<&str>,
) -> Option<PathBuf> {
    None
}
