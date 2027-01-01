//! Ссылка средней кнопкой или с Ctrl открывается во вкладке в фоне, как в Chrome.
//!
//! WebView2 сообщает о новом окне одинаково и для `target=_blank`, и для среднего
//! клика: как именно открыли ссылку, он не передаёт. Поэтому страница сама запоминает
//! последний такой клик по ссылке (только настоящий, `isTrusted`), а браузер спрашивает
//! её, когда приходит запрос на новое окно. Ответ определяет лишь положение
//! уже разрешённой новой вкладки. Адрес и права доступа от него не зависят.

/// Скрипт в каждой странице вкладки: запоминает настоящие (`isTrusted`) клики и нажатия.
///
/// - Средний клик и Ctrl+клик по ссылке — для [`probe`]. С Shift ссылка открывается
///   впереди (Ctrl+Shift+клик в Chrome).
/// - Время последнего клика или клавиши — для ссылок на приложения
///   (`external::INPUT_PROBE`).
///
/// Слушатели встают раньше скриптов страницы, снять их она не может, а свойства
/// с ответами нельзя ни переписать, ни удалить. `performance.now` берём заранее:
/// подменённые часы страницы ничего не изменят.
pub const TRACKER: &str = r"(() => {
  const now = performance.now.bind(performance);
  let input = -1e12;
  const open = window.open.bind(window);
  let link = null, until = 0;
  addEventListener('keydown',e=>{ if(e.isTrusted && e.key==='Escape') until=0; },true);
  const mark = (e) => { if (e.isTrusted) input = now(); };
  // И отпускание: ссылка срабатывает по нему, с него и считаем короткое окно «по клику».
  for (const type of ['pointerdown', 'mousedown', 'keydown', 'touchend', 'pointerup', 'click', 'keyup']) addEventListener(type, mark, true);
  const note = (e) => {
    if (!e.isTrusted) return;
    const bg = (e.button === 1 || (e.button === 0 && (e.ctrlKey || e.metaKey))) && !e.shiftKey;
    const beside = e.type === 'click' && e.button === 0 && !e.shiftKey && !e.ctrlKey && !e.metaKey
      && (e.altKey || until > now()) && window === window.top;
    const a = (bg || beside) && e.composedPath().find((n) => n instanceof HTMLAnchorElement || n instanceof HTMLAreaElement);
    link = a && a.href ? { href: a.href, at: now(), beside } : null;
    if (!beside || !link || !e.cancelable || a.hasAttribute('download')
        || !/^https?:$/.test(a.protocol) || a.username || a.password || a.isContentEditable) return;
    until = 0;
    e.preventDefault();
    e.stopImmediatePropagation();
    open(a.href, '_blank', 'noopener,noreferrer');
  };
  addEventListener('auxclick', note, true);
  addEventListener('click', note, true);
  const answer = (name, value) => { try { Object.defineProperty(window, name, { value }); } catch {} };
  answer('__silqoNextPane', () => { until = now() + 30000; });
  answer('__silqoBackground', (url) => {
    if (!link || now() - link.at > 3000) return false;
    try {
      if (new URL(url).href !== link.href) return false;
      const result = link.beside ? 2 : true;
      link = null;
      return result;
    } catch { return false; }
  });
  answer('__silqoInputAgo', () => now() - input);
})();";

/// Вопрос странице: открыть ли `url` в фоне. Ответ разбирает [`answer`].
pub fn probe(url: &str) -> String {
    let url = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".into());
    format!("typeof window.__silqoBackground === 'function' && window.__silqoBackground({url})")
}

/// Ответ страницы: `true` — в фоне. Невнятный ответ — как обычно, впереди.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Front,
    Background,
    Beside,
}

impl Placement {
    pub fn from_page(raw: &str) -> Self {
        if raw.trim() == "2" {
            Self::Beside
        } else if answer(raw) {
            Self::Background
        } else {
            Self::Front
        }
    }
}

pub fn answer(raw: &str) -> bool {
    raw.trim() == "true"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_answers_both_probes() {
        // Оба вопроса спрашивают то, что ставит общий скрипт.
        assert!(TRACKER.contains("'__silqoBackground'"));
        assert!(TRACKER.contains("'__silqoInputAgo'"));
        assert!(probe("https://e.example/").contains("window.__silqoBackground("));
        assert!(crate::tabs::external::INPUT_PROBE.contains("window.__silqoInputAgo()"));
    }

    #[test]
    fn probe_quotes_the_url() {
        let js = probe(r#"https://e.example/?q="x"</script>"#);
        assert!(js.contains(r#"window.__silqoBackground("https://e.example/?q=\"x\"</script>")"#));
        assert_eq!(Placement::from_page("2"), Placement::Beside);
        assert_eq!(Placement::from_page("\"2\""), Placement::Front);
        assert_eq!(Placement::from_page("true"), Placement::Background);
        assert!(answer("true\n"));
        assert!(!answer("false"));
        assert!(!answer("null"));
        assert!(!answer(""));
    }
}
