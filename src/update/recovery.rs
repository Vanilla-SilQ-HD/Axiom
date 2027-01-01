//! Windows. Старый процесс освобождает профиль и ждёт готовности интерфейса
//! новой сборки. Откат возможен только при её раннем аварийном завершении.
//! Ни путь, ни контрольная сумма резервной копии не поступают с диска или из IPC.
use super::{UPDATED_FLAG, check, old_path, open_locked, rename_retry};
use anyhow::{Context, Result, ensure};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::Threading::{
        CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
        WaitForSingleObject,
    },
};
use windows_core::HSTRING;

const ENV: &str = "SILQO_UPDATE_GATE";
static INTERFACE: OnceLock<Signal> = OnceLock::new();
struct Signal(OwnedHandle);
impl Signal {
    fn connect(id: &str, event: &str, create: bool) -> Result<Self> {
        ensure!(
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "Неверный номер запуска"
        );
        let name = HSTRING::from(format!("Local\\SilqoUpdate-{id}-{event}"));
        // SAFETY: NUL-терминированное имя живо до возврата. Обе функции при
        // успехе возвращают новый дескриптор, его закрывает только OwnedHandle.
        unsafe {
            let handle = if create {
                CreateEventW(None, true, false, &name)?
            } else {
                OpenEventW(
                    EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                    false,
                    &name,
                )?
            };
            Ok(Self(OwnedHandle::from_raw_handle(handle.0)))
        }
    }
    fn signal(&self) -> Result<()> {
        // SAFETY: дескриптор события принадлежит self на всё время вызова.
        unsafe {
            SetEvent(HANDLE(self.0.as_raw_handle()))?;
        }
        Ok(())
    }
    fn wait(&self, ms: u32) -> bool {
        // SAFETY: ссылка на владельца не даёт закрыть дескриптор во время ожидания.
        unsafe { WaitForSingleObject(HANDLE(self.0.as_raw_handle()), ms) == WAIT_OBJECT_0 }
    }
}

pub(super) struct Gates {
    id: String,
    free: Signal,
    ready: Signal,
}
impl Gates {
    pub fn create() -> Result<Self> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes)
            .map_err(|_| anyhow::anyhow!("Не удалось получить номер обновления"))?;
        let id = format!("{:032x}", u128::from_be_bytes(bytes));
        Ok(Self {
            free: Signal::connect(&id, "free", true)?,
            ready: Signal::connect(&id, "ready", true)?,
            id,
        })
    }
    pub fn launch(
        self,
        exe: PathBuf,
        profile: Option<String>,
        previous: &str,
        current: &str,
    ) -> Result<Watch> {
        let child = Command::new(&exe)
            .arg(UPDATED_FLAG)
            .args(&profile)
            .env(ENV, &self.id)
            .spawn()
            .context("не удалось запустить новую версию")?;
        Ok(Watch {
            child,
            gates: self,
            exe,
            profile,
            previous: previous.into(),
            current: current.into(),
        })
    }
}

/// Обновление с версии, где нет шлюза готовности, использует ожидание файла.
pub(super) fn await_profile() -> bool {
    let Ok(id) = std::env::var(ENV) else {
        return false;
    };
    let (Ok(free), Ok(ready)) = (
        Signal::connect(&id, "free", false),
        Signal::connect(&id, "ready", false),
    ) else {
        return false;
    };
    if !free.wait(30000) {
        return false;
    }
    let _ = INTERFACE.set(ready);
    true
}

pub fn interface_ready() {
    if let Some(signal) = INTERFACE.get() {
        let _ = signal.signal();
    }
}

pub struct Watch {
    gates: Gates,
    child: Child,
    exe: PathBuf,
    profile: Option<String>,
    previous: String,
    current: String,
}
impl Watch {
    fn failed_early(&mut self) -> Result<bool> {
        self.gates.free.signal()?;
        let deadline = Instant::now() + Duration::from_secs(90);
        while Instant::now() < deadline && !crate::system::session_ending() {
            if self.gates.ready.wait(150) {
                return Ok(false);
            }
            if let Some(code) = self.child.try_wait()? {
                // Проверяем сигнал ещё раз после выхода процесса на случай гонки.
                return Ok(!code.success()
                    && !self.gates.ready.wait(0)
                    && !crate::system::session_ending());
            }
        }
        Ok(false)
    }

    pub fn wait(mut self) -> Result<()> {
        if self.failed_early()? {
            let failed = self.exe.with_extension(format!("failed-{}", self.gates.id));
            let locked = restore(&self.exe, &failed, &self.previous, &self.current)?;
            let mut child = Command::new(&self.exe)
                .arg(crate::RELAUNCH_FLAG)
                .args(&self.profile)
                .env("SILQO_UPDATE_RESTORED", "1")
                .spawn()?;
            drop(locked);
            let _ = child.try_wait();
        }
        Ok(())
    }
}

/// Оба файла должны совпадать с проверенными до запуска. Не заменяем
/// установленный тем временем другой выпуск. Неудачную версию оставляем отдельно.
fn restore(exe: &Path, failed: &Path, previous: &str, current: &str) -> Result<std::fs::File> {
    let old = old_path(exe);
    ensure!(
        !failed.try_exists()?,
        "Файл неудачного обновления уже существует"
    );
    check(&mut open_locked(&old)?, previous)?;
    check(&mut open_locked(exe)?, current)?;
    rename_retry(exe, failed)?;
    if let Err(e) = rename_retry(&old, exe) {
        let _ = rename_retry(failed, exe);
        return Err(e.into());
    }
    let mut locked = open_locked(exe)?;
    check(&mut locked, previous)?;
    Ok(locked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;
    #[test]
    fn child_process_only_rolls_back_before_first_window() -> Result<()> {
        const CHILD: &str = "SILQO_TEST_WINDOW";
        if let Ok(mode) = std::env::var(CHILD) {
            assert!(await_profile());
            if mode == "ready" {
                interface_ready();
            }
            if mode == "closed" {
                return Ok(());
            }
            std::process::exit(19);
        }
        for mode in ["failed", "ready", "closed"] {
            let gates = Gates::create()?;
            let exe = std::env::current_exe()?;
            let child = Command::new(&exe)
                .args([
                    "--exact",
                    "update::recovery::tests::child_process_only_rolls_back_before_first_window",
                ])
                .env(ENV, &gates.id)
                .env(CHILD, mode)
                .stdout(std::process::Stdio::null())
                .spawn()?;
            let mut watcher = Watch {
                child,
                gates,
                exe,
                profile: None,
                previous: String::new(),
                current: String::new(),
            };
            let failed = watcher.failed_early()?;
            let status = watcher.child.wait()?;
            assert_eq!(failed, mode == "failed");
            assert_eq!(status.code(), Some(if mode == "closed" { 0 } else { 19 }));
        }
        Ok(())
    }
    #[test]
    fn handshake_signals_are_independent() -> Result<()> {
        let sent = Gates::create()?;
        let free = Signal::connect(&sent.id, "free", false)?;
        let ready = Signal::connect(&sent.id, "ready", false)?;
        assert!(!free.wait(0));
        sent.free.signal()?;
        assert!(free.wait(50));
        assert!(!sent.ready.wait(0));
        ready.signal()?;
        assert!(sent.ready.wait(50));
        assert!(Signal::connect("invalid", "free", false).is_err());
        Ok(())
    }

    #[test]
    fn rollback_keeps_both_files_and_checks_both_builds() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let exe = temp.path().join("silqo.exe");
        let old = old_path(&exe);
        let failed = temp.path().join("failed");
        let previous = b"MZ previous build";
        let current = b"MZ current build";
        let a = format!("{:x}", Sha256::digest(previous));
        let b = format!("{:x}", Sha256::digest(current));
        fs::write(&old, previous)?;
        fs::write(&exe, current)?;
        assert!(restore(&exe, &failed, &b, &b).is_err());
        assert!(restore(&exe, &failed, &a, &a).is_err());
        assert_eq!(fs::read(&exe)?, current);
        assert_eq!(fs::read(&old)?, previous);
        assert!(!failed.exists());
        let locked = restore(&exe, &failed, &a, &b)?;
        assert_eq!(fs::read(&exe)?, previous);
        assert_eq!(fs::read(&failed)?, current);
        assert!(fs::OpenOptions::new().write(true).open(&exe).is_err());
        drop(locked);
        Ok(())
    }
}
