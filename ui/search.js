'use strict';
// Меню настроек (полноэкранный лист) и экран первого запуска.
// Вся логика темы живёт в app.js: сюда передаётся объект `ax` с доступом к ней.

// ---------- поисковые системы (те же, что в src/tabs/omnibox.rs) ----------
const SEARCH_ENGINES = [
  { id: 'duckduckgo', name: 'DuckDuckGo', note: uiText('Без слежки и персональной выдачи') },
  { id: 'google', name: 'Google', note: uiText('Самая полная выдача, но с персональной подборкой') },
  { id: 'yandex', name: uiText('Яндекс'), note: uiText('Лучше всех ищет по рунету') },
  { id: 'bing', name: 'Bing', note: uiText('Поиск Microsoft') },
  { id: 'brave', name: 'Brave Search', note: uiText('Собственный индекс, без слежки') },
  { id: 'startpage', name: 'Startpage', note: uiText('Выдача Google без слежки') },
  { id: 'ecosia', name: 'Ecosia', note: uiText('На доход от рекламы сажают деревья') },
  { id: 'custom', name: uiText('Свой адрес'), note: uiText('Адрес страницы результатов, %s — место запроса') },
];

// ---------- подмена для сайтов (те же, что в src/tabs/identity.rs) ----------
const AGENTS = [
  { id: 'default', name: uiText('Как есть'), note: uiText('Silqo использует стандартный User-Agent') },
  { id: 'chrome', name: 'Chrome', note: uiText('Google Chrome на Windows — самый частый браузер') },
  { id: 'firefox', name: 'Firefox', note: uiText('Firefox на Windows') },
  { id: 'safari', name: 'Safari', note: uiText('Safari на Mac') },
  { id: 'android', name: 'Android', note: uiText('Chrome на телефоне: сайты покажут мобильную версию') },
  { id: 'iphone', name: 'iPhone', note: uiText('Safari на iPhone: сайты покажут мобильную версию') },
  { id: 'custom', name: uiText('Свой'), note: uiText('Любая строка латиницей, до 512 знаков') },
];
const REFERERS = [
  { id: 'default', name: uiText('Как есть'), note: uiText('Как в Chrome: другим сайтам — только адрес сайта, без страницы') },
  { id: 'off', name: uiText('Не отправлять'), note: uiText('Сайты не узнают, откуда вы пришли') },
  { id: 'site', name: uiText('С того же сайта'), note: uiText('Каждый сайт думает, что вы пришли с него самого. Выручает, когда картинка или файл не открываются по прямой ссылке') },
  { id: 'custom', name: uiText('Свой адрес'), note: uiText('Все запросы будто идут с этого адреса') },
];
// Свой User-Agent: печатная латиница до 512 знаков (как valid_agent в Rust).
const agentOk = (v) => !!v && v.length <= 512 && /^[\x20-\x7e]+$/.test(v);
// Свой Referer: адрес http(s), без схемы — https:// (как clean_referer в Rust).
function refererOk(v) {
  v = String(v || '').trim();
  if (!v || v.length > 2048) return false;
  try { const u = new URL(v.includes('://') ? v : `https://${v}`); return /^https?:$/.test(u.protocol) && !!u.hostname; } catch { return false; }
}

// ---------- сайты, которые не усыпляем (как в src/tabs/sleep.rs) ----------
const MAX_SLEEP_SITES = 200;
// Что браузер отправляет сам и как это выключить (её же показывает приветствие).
const PRIVACY_URL = 'https://github.com/Vanilla-SilQ-HD/Silqo/blob/main/PRIVACY.md';
// Сайт для списка «не усыплять» (как sleep::site в Rust): https://www.YouTube.com/watch → youtube.com.
// Без схемы — тоже адрес, «*.» в начале — то же, что без него; одно слово (кроме localhost) — не сайт.
function sleepSite(v) {
  let s = String(v || '').trim().toLowerCase();
  if (!s || s.length > 2048 || /\s/.test(s)) return null;
  s = s.replace(/^(\*\.)+/, '').replace(/^\.+/, '');
  let u;
  try { u = new URL(/^[a-z][a-z0-9+.-]*:\/\//.test(s) ? s : `https://${s}`); } catch { return null; }
  if (!/^https?:$/.test(u.protocol) || !u.hostname) return null;
  let h = u.hostname;
  if (h.startsWith('[') || /^\d+(\.\d+){3}$/.test(h)) return h;
  h = h.replace(/\.$/, '');
  const label = /^[a-z0-9_-]{1,63}$/;
  if (h.length > 253 || !(h.includes('.') || h === 'localhost') || !h.split('.').every((l) => label.test(l))) return null;
  // www.com — сайт, а не «все сайты в .com».
  return h.startsWith('www.') && h.slice(4).includes('.') ? h.slice(4) : h;
}
const sleepSites = (b) => (Array.isArray(b?.no_sleep_sites) ? b.no_sleep_sites : []);

// Свой адрес: http(s), с %s, и запрос не может поменять сайт (как valid_template в Rust).
function searchTemplateOk(t) {
  t = String(t || '').trim();
  if (!t.includes('%s') || t.length > 1024) return false;
  const host = (fill) => {
    try { const u = new URL(t.replaceAll('%s', fill)); return /^https?:$/.test(u.protocol) ? u.hostname : null; } catch { return null; }
  };
  const a = host('a');
  return !!a && a === host('b');
}

// Как называть выбранную систему в подписях: «Запрос уходит в …».
function searchEngineName(b) {
  if (b?.search_engine === 'custom' && searchTemplateOk(b.search_custom)) {
    return new URL(b.search_custom.trim().replaceAll('%s', 'q')).hostname.replace(/^www\./, '');
  }
  return (SEARCH_ENGINES.find((e) => e.id === b?.search_engine) || SEARCH_ENGINES[0]).name;
}

// Запрос со страницы результатов любой системы или своего адреса (как search_query в Rust).
function searchQueryOf(href, custom) {
  let u;
  try { u = new URL(href); } catch { return null; }
  if (!/^https?:$/.test(u.protocol)) return null;
  const host = u.hostname.replace(/^www\./, '');
  const search = u.pathname.replace(/\/+$/, '') === '/search';
  const p = (k) => u.searchParams.get(k);
  const clean = (q) => (q && q.trim()) || null;
  const domain = (d) => host === d || host.endsWith('.' + d);
  const brand = (b) => new RegExp(`^${b}\\.[a-z]+(\\.[a-z]+)?$`).test(host) && host.length - b.length <= 7;
  if (domain('duckduckgo.com')) return clean(p('q'));
  if (search && brand('google')) return p('udm') === '50' ? null : clean(p('q'));
  if (search && (brand('yandex') || host === 'ya.ru')) return clean(p('text'));
  if (search && (domain('bing.com') || domain('ecosia.org') || host === 'search.brave.com')) return clean(p('q'));
  if (domain('startpage.com') && (search || /^\/(sp\/search|do\/d?search)$/.test(u.pathname))) return clean(p('query') || p('q'));
  if (!searchTemplateOk(custom)) return null;
  const MARK = 'silqoquerymark';
  const t = new URL(String(custom).trim().replaceAll('%s', MARK));
  if (t.hostname !== u.hostname) return null;
  const cut = (s, tpl) => {
    const i = tpl.indexOf(MARK);
    const pre = tpl.slice(0, i), post = tpl.slice(i + MARK.length);
    return s.length >= pre.length + post.length && s.startsWith(pre) && s.endsWith(post) ? s.slice(pre.length, s.length - post.length) : null;
  };
  for (const [k, v] of t.searchParams) {
    if (v.includes(MARK)) return t.pathname === u.pathname && p(k) != null ? clean(cut(p(k), v)) : null;
  }
  if (!t.pathname.includes(MARK)) return null;
  const mid = cut(u.pathname, t.pathname);
  try { return mid == null ? null : clean(decodeURIComponent(mid)); } catch { return null; }
}
