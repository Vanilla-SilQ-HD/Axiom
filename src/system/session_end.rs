//! Внутри создания WebView2 Windows продолжает доставлять сообщения. Если в это
//! время приходит WM_ENDSESSION, tao 0.37.3 повторно вызывает занятый обработчик
//! событий и падает (tauri-apps/tao#1345). Завершаем работу в конце текущего
//! события. Между событиями оставляем обычный синхронный выход через tao.

use std::cell::Cell;

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{EnumThreadWindows, GetClassNameW, WM_ENDSESSION, WM_NCDESTROY},
    },
};
use windows_core::BOOL;

thread_local! {
    // До первого события обработчик ещё не зарегистрирован.
    static BUSY: Cell<bool> = const { Cell::new(true) };
    static ENDING: Cell<bool> = const { Cell::new(false) };
}

pub struct Dispatch;

pub fn enter() -> Dispatch {
    BUSY.set(true);
    Dispatch
}

impl Drop for Dispatch {
    fn drop(&mut self) {
        BUSY.set(false);
    }
}

pub fn pending() -> bool {
    ENDING.get()
}

fn defer(message: u32, confirmed: bool) -> bool {
    if message == WM_ENDSESSION && confirmed && BUSY.get() {
        ENDING.set(true);
        return true;
    }
    false
}

/// У tao нет публичного доступа к его служебному окну. Ищем только в своём
/// потоке сразу после создания EventLoop, до создания окон браузера.
pub fn install() {
    // SAFETY: синхронный обход окон текущего потока, без передачи указателей.
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(attach), LPARAM(0));
    }
}

unsafe extern "system" fn attach(hwnd: HWND, _: LPARAM) -> BOOL {
    let mut name = [0u16; 64];
    // SAFETY: окно из EnumThreadWindows, буфер передаётся вместе с длиной.
    let len = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    if !name[..len]
        .iter()
        .copied()
        .eq("Tao Thread Event Target".encode_utf16())
    {
        return true.into();
    }
    // SAFETY: окно нашего потока, обработчик не хранит ссылок на приложение.
    if !unsafe { SetWindowSubclass(hwnd, Some(on_message), 1, 0) }.as_bool() {
        eprintln!("Не удалось установить обработчик завершения сеанса Windows");
    }
    false.into()
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if defer(msg, wparam.0 != 0) {
        return LRESULT(0);
    }
    // SAFETY: аргументы и идентификатор переданы самой Windows этому обработчику.
    unsafe {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(on_message), id);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WM_PAINT, WM_QUERYENDSESSION};

    #[test]
    fn only_a_confirmed_end_during_dispatch_is_deferred() {
        let event = enter();
        assert!(!defer(WM_QUERYENDSESSION, true));
        assert!(!defer(WM_PAINT, true));
        assert!(!defer(WM_ENDSESSION, false));
        assert!(!pending());
        drop(event);
        assert!(!defer(WM_ENDSESSION, true));
        assert!(!pending());
    }

    #[test]
    fn shutdown_request_survives_the_end_of_the_callback() {
        {
            let _event = enter();
            assert!(defer(WM_ENDSESSION, true));
            assert!(pending());
            assert!(defer(WM_ENDSESSION, true));
        }
        assert!(pending());
        let _next = enter();
        assert!(pending());
    }

    #[test]
    fn startup_also_has_no_available_handler() {
        assert!(defer(WM_ENDSESSION, true));
        let _first = enter();
        assert!(pending());
    }
}
