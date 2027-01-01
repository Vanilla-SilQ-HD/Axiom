'use strict';
// Блокировка рекламы: щит в адресной строке со счётчиком заблокированного на
// странице, окошко по клику на него («Блокировать на этом сайте») и блок «Реклама»
// в Настройки → Безопасность. Блокирует и считает Rust (src/adblock), сюда приходят
// его состояние (adblock) и счёт страницы (blocked); обратно — команды adblock_*.

function createAdblock(ax) {
  const $ = (s, r = document) => r.querySelector(s);
  const { esc } = ax;
  const btn = $('#abBtn');
  const card = $('#abc');
  const sheet = $('#sheet');

  // Состояние из Rust: настройки, списки, счётчик за всё время.
  let V = { enabled: true, updates: true, sites: [], lists: [], checked: 0, checking: false, error: null, total: 0, ready: false };
  let cardTab = null;

  const num = (n) => Number(n || 0).toLocaleString(uiLocale);
  const hostOf = (url) => { try { const u = new URL(url); return /^https?:$/.test(u.protocol) ? u.hostname.replace(/^www\./, '') : ''; } catch { return ''; } };
  const plural = (n, one, few, many) => {
    const a = n % 10, b = n % 100;
    return a === 1 && b !== 11 ? one : a >= 2 && a <= 4 && (b < 12 || b > 14) ? few : many;
  };
  const when = (secs) => {
    if (!secs) return uiText('ещё не проверялись');
    const d = new Date(secs * 1000);
    const days = Math.floor((Date.now() - d.getTime()) / 86400000);
    const day = days <= 0 ? uiText('сегодня') : days === 1 ? uiText('вчера') : d.toLocaleDateString(uiLocale, { day: 'numeric', month: 'long' });
    return uiLanguage === 'en' ? `Checked ${day}` : `проверены ${day}`;
  };
  // «27 Nov 2026 19:02 UTC» из заголовка списка → «27 ноября».
  const listDate = (l) => {
    const t = Date.parse(String(l.modified || '').replace(' UTC', 'Z'));
    return Number.isFinite(t) ? new Date(t).toLocaleDateString(uiLocale, { day: 'numeric', month: 'long' }) : '';
  };

  // ---------- щит в адресной строке ----------
  // Счёт на странице меняется часто (YouTube блокирует что-то каждые несколько
  // секунд): щит и окошко меняют только текст, а не пересоздаются — иначе
  // мигали бы подсказка и анимация появления.
  let shownBtn = '';
  function renderOmni(t) {
    const host = ax.isPage(t) ? hostOf(t.url) : '';
    const show = !!host && V.enabled && !t.sleeping;
    btn.hidden = !show;
    if (cardOpen() && (!show || t.id !== cardTab)) closeCard();
    if (!show) return;
    const on = t.ads_blocked !== false;
    const n = on ? Number(t.blocked || 0) : 0;
    const key = `${on}|${n}`;
    if (key !== shownBtn) {
      shownBtn = key;
      btn.classList.toggle('off', !on);
      btn.innerHTML = `${icon('shield')}${n ? `<b class="ab-n">${n > 99 ? '99+' : n}</b>` : ''}`;
    }
    const title = uiLanguage === 'en'
      ? !on ? `Ads allowed on ${host}` : n ? `Blocked on this page · ${num(n)}` : uiText('Блокировка рекламы')
      : !on ? `Реклама на ${host} не блокируется`
      : n ? `Заблокировано рекламы на странице: ${num(n)}` : uiText('Блокировка рекламы');
    if (btn.title !== title) btn.title = title;
    if (cardOpen()) fillCard();
  }

  // ---------- окошко ----------
  // Страница — нативный webview поверх интерфейса. Окошко не прячет её под снимок
  // (на тяжёлых страницах вроде YouTube снимок не успевает, и страница темнела):
  // Rust прорезает в странице дыру ровно по окошку, как у окошка масштаба
  // (zoom_bubble). Страница остаётся живой и видна вокруг.
  const cardOpen = () => card.classList.contains('on') && cardTab !== null;
  // Сколько ждать, пока страница снова закроет место окошка, прежде чем его прятать.
  const UNCOVER = 60;
  let hideTimer;
  let lastHole = '';
  let openedAt = 0;

  function sendHole(rect) {
    const radius = rect ? parseFloat(getComputedStyle(card).borderTopLeftRadius) || 0 : 0;
    const msg = { cmd: 'zoom_bubble', rect, radius: Math.min(64, Math.max(0, radius)) };
    const key = JSON.stringify(msg);
    if (key !== lastHole) { lastHole = key; ax.send(msg); }
  }
  const holeRect = () => {
    const r = card.getBoundingClientRect();
    return { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) };
  };

  // Каркас окошка — один раз при открытии; дальше fillCard меняет только текст.
  function buildCard() {
    card.innerHTML = `<div class="trp-head"><span class="trp-ic" id="abcIc">${icon('shield')}</span>
        <span class="trp-t"><b id="abcHead"></b><small id="abcSub"></small></span></div>
      <label class="trp-row ab-row"><span class="pm-name"><span id="abcSite"></span></span><input type="checkbox" class="tg" id="abSite"></label>
      <div class="pm-foot"><button class="lnk" data-ab-act="settings">${icon('shield')}${uiText('Настройки блокировки')}</button></div>`;
  }

  function fillCard() {
    const t = ax.activeTab();
    if (!t) return;
    const host = hostOf(t.url);
    const on = t.ads_blocked !== false;
    const n = Number(t.blocked || 0);
    const set = (id, text) => { const el = $('#' + id, card); if (el && el.textContent !== text) el.textContent = text; };
    if (uiLanguage === 'en') {
      set('abcHead', on ? n ? `${num(n)} ${n === 1 ? 'request' : 'requests'} blocked` : 'No ads detected on this page' : 'Ads are allowed');
      set('abcSub', on ? `${num(V.total)} all time${V.ready ? '' : ' · Loading filters'}` : `Off for ${host}. Turning it on reloads the page.`);
      set('abcSite', `Block ads on ${host}`);
    } else {
    set('abcHead', on
      ? (n ? `${num(n)} ${plural(n, 'запрос заблокирован', 'запроса заблокировано', 'запросов заблокировано')}` : uiText('Рекламы на странице не найдено'))
      : uiText('Реклама не блокируется'));
    set('abcSub', on
      ? `${num(V.total)} за всё время${V.ready ? '' : ' · списки ещё загружаются'}`
      : `На ${host} выключено — включите, и страница обновится`);
    set('abcSite', `Блокировать на ${host}`);
    }
    $('#abcIc', card)?.classList.toggle('off', !on);
    const box = $('#abSite', card);
    if (box && box.checked !== on) box.checked = on;
  }

  function place() {
    const r = btn.getBoundingClientRect();
    const w = Math.min(320, innerWidth - 16);
    card.style.width = w + 'px';
    const left = Math.round(Math.min(Math.max(8, r.right - w), innerWidth - 8 - w));
    // Панель у нижнего края окна — окошко над щитом.
    const up = r.top > innerHeight / 2;
    card.classList.toggle('up', up);
    const top = up ? r.top - 8 - card.offsetHeight : r.bottom + 8;
    Object.assign(card.style, { left: left + 'px', top: Math.max(8, Math.round(top)) + 'px' });
  }

  function openCard() {
    const t = ax.activeTab();
    if (!t || btn.hidden) return;
    if (cardOpen()) { closeCard(); return; }
    // Дыра в странице одна: окошко масштаба уступает место.
    ax.closeZoom();
    clearTimeout(hideTimer);
    openedAt = performance.now();
    cardTab = t.id;
    buildCard();
    fillCard();
    card.classList.add('on');
    place();
    // Дыра — когда окошко уже нарисовано: иначе на кадр в ней был бы виден пустой фон.
    requestAnimationFrame(() => requestAnimationFrame(() => { if (cardOpen()) sendHole(holeRect()); }));
  }

  function closeCard() {
    if (!cardOpen()) return;
    cardTab = null;
    // Сначала страница снова закрывает это место, потом прячем окошко —
    // иначе на миг мелькнул бы фон интерфейса под ним.
    sendHole(null);
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => card.classList.remove('on'), UNCOVER);
  }

  btn.addEventListener('click', openCard);
  card.addEventListener('change', (e) => {
    if (e.target.id !== 'abSite') return;
    // Rust запомнит сайт и обновит страницу: изменение видно сразу.
    ax.send({ cmd: 'adblock_site', on: !!e.target.checked });
    closeCard();
  });
  card.addEventListener('click', (e) => {
    const b = e.target.closest('button[data-ab-act]');
    if (b && b.dataset.abAct === 'settings') { closeCard(); ax.openSettings('security'); }
  });
  document.addEventListener('mousedown', (e) => {
    if (cardOpen() && !e.target.closest('#abc') && !e.target.closest('#abBtn')) closeCard();
  }, true);
  // Щёлкнули по самой странице — фокус ушёл из интерфейса: окошко больше не нужно.
  // Первые мгновения после открытия не считаем (как у меню вкладки): фокус мог
  // уйти не от человека.
  addEventListener('blur', () => { if (performance.now() - openedAt > 400) closeCard(); });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && cardOpen()) { e.preventDefault(); e.stopImmediatePropagation(); closeCard(); }
  }, true);
  addEventListener('resize', () => {
    if (cardOpen()) requestAnimationFrame(() => { place(); sendHole(holeRect()); });
  });

  // ---------- Настройки → Безопасность ----------
  function sectionHtml() {
    const row = (title, note, control, extra = '') =>
      `<div class="srow" ${extra}><span class="sl"><b>${title}</b>${note ? `<small>${note}</small>` : ''}</span><span class="sc">${control}</span></div>`;
    return `
      <h4>${uiText('Реклама')}</h4>
      <div class="card">
        ${row(uiText('Блокировать рекламу'), '<span id="abNote"></span>', '<input type="checkbox" class="tg" data-bkey="adblock">', 'data-kw="реклама блокировка блокировщик adblock баннеры ublock фильтры"')}
        ${row(uiText('Строгая защита от слежки'), uiText('Дополнительно блокирует запросы к известным сторонним трекерам. Если сайт работает с ошибками, добавьте его в исключения.'), '<input type="checkbox" class="tg" data-bkey="adblock_strict">', 'data-kw="tracking privacy trackers слежка трекеры защита"')}
        <div class="srow ab-stats" id="abStats" data-kw="статистика за неделю блокировки statistics protection"></div>
        ${row(uiText('Обновлять списки фильтров'), uiText('Раз в 4 дня Silqo скачивает свежие EasyList и RuAdList с easylist-downloads.adblockplus.org — только сами списки, ничего о вас. Выключите — останутся списки, встроенные в Silqo'), '<input type="checkbox" class="tg" data-bkey="adblock_updates">', 'data-kw="списки фильтров easylist ruadlist обновление реклама"')}
        <div class="srow" data-kw="списки фильтров easylist ruadlist версия проверить"><span class="sl"><b>${uiText('Списки')}</b><small id="abLists"></small></span><span class="sc"><button class="btn" data-ab-act="update" id="abUpd">${uiText('Проверить')}</button></span></div>
      </div>
      <h4>${uiText('Сайты без блокировки')}</h4>
      <div class="card">
        ${row(uiText('Не блокировать на сайтах'), uiText('Здесь реклама показывается, как без блокировщика — если сайт без неё не работает. example.com — это и www.example.com, и другие его поддомены. Добавить сайт можно и щитом в адресной строке'), '', 'data-kw="не блокировать исключения разрешить рекламу сайты белый список"')}
        <div class="srow" data-kw="не блокировать сайт добавить"><span class="inline"><input type="text" id="abIn" placeholder="example.com" spellcheck="false" maxlength="2048"><button class="btn primary" data-ab-act="add">${uiText('Добавить')}</button></span></div>
        <div class="ns-list" id="abSites"></div>
      </div>`;
  }

  function renderStats() {
    const box = $('#abStats', sheet);
    if (!box) return;
    const days = Array.from({ length: 7 }, (_, i) => Math.max(0, +V.days?.[i] || 0));
    const max = Math.max(1, ...days);
    const total = days.reduce((sum, n) => sum + n, 0);
    const label = uiLanguage === 'en'
      ? `${num(total)} blocked in 7 days` : `За 7 дней заблокировано ${num(total)}`;
    const detail = uiLanguage === 'en'
      ? `Today ${num(days[6])} · UTC · Excludes private tabs`
      : `Сегодня ${num(days[6])} · UTC · Без вкладок инкогнито`;
    const day = new Intl.DateTimeFormat(uiLocale, { weekday: 'short', timeZone: 'UTC' });
    const chart = days.map((n, i) => {
      const title = day.format(Date.now() - (6 - i) * 86400000);
      return `<span title="${esc(title)} · ${num(n)}"><i style="height:${n ? Math.max(3, Math.round(32*n/max)) : 1}px"></i>${esc(title)}</span>`;
    }).join('');
    box.innerHTML = `<span class="sl"><b>${label}</b><small>${detail}</small></span><div class="ab-week" role="img" aria-label="${days.map(num).join(', ')}">${chart}</div>`;
  }

  function syncSheet() {
    const note = $('#abNote', sheet);
    if (!note) return;
    renderStats();
    const strict = $('[data-bkey="adblock_strict"]', sheet);
    if (strict) strict.disabled = !V.enabled;
    note.textContent = V.enabled
      ? uiLanguage === 'en' ? `Block ads on pages and in embedded frames. Total blocked · ${num(V.total)}`
      : `Реклама не загружается и не видна — во вкладках и встроенных в страницы фреймах. Заблокировано: ${num(V.total)}`
      : uiText('Выключено: сайты показывают рекламу');
    const lists = (V.lists || []).map((l) => `${l.title}${listDate(l) ? ` · ${listDate(l)}` : ''}`).join(', ');
    $('#abLists', sheet).textContent = V.checking ? uiText('Проверяем…')
      : V.error ? `${lists ? `${lists} · ` : ''}${uiLanguage === 'en' ? 'Cannot update filters' : V.error}`
      : `${lists || uiText('Загружаются…')} · ${when(V.checked)}`;
    $('#abUpd', sheet).disabled = !!V.checking;
    const sites = Array.isArray(V.sites) ? V.sites : [];
    $('#abSites', sheet).innerHTML = sites.map((s) => `<div class="srow"><span class="sl"><b>${esc(s)}</b></span>
      <span class="sc"><button class="ib sm" data-ab-forget="${esc(s)}" title="${uiText('Снова блокировать рекламу')}">${icon('x')}</button></span></div>`).join('');
  }

  const addSite = () => {
    const input = $('#abIn', sheet);
    const v = (input?.value || '').trim();
    if (!v) return;
    ax.send({ cmd: 'adblock_allow', site: v });
    input.value = '';
  };
  sheet.addEventListener('click', (e) => {
    const forget = e.target.closest('[data-ab-forget]');
    if (forget) { ax.send({ cmd: 'adblock_forget', site: forget.dataset.abForget }); return; }
    const b = e.target.closest('[data-ab-act]');
    if (!b || !sheet.contains(b)) return;
    if (b.dataset.abAct === 'update') ax.send({ cmd: 'adblock_update' });
    else if (b.dataset.abAct === 'add') addSite();
  });
  sheet.addEventListener('keydown', (e) => {
    if (e.target.id === 'abIn' && e.key === 'Enter') { e.preventDefault(); addSite(); }
  });

  function onState(m) {
    V = { ...V, ...m };
    syncSheet();
    renderOmni(ax.activeTab());
  }

  // Счёт страницы: приходит чаще состояния вкладок, меняет только щит.
  function onBlocked(m) {
    const t = ax.tabs().find((x) => x.id === m.id);
    if (t) t.blocked = m.count;
    V.total = m.total;
    if (m.days) V.days = m.days;
    if ($('#abStats', sheet)) renderStats();
    if (m.id === ax.activeTab()?.id) renderOmni(t);
  }

  return { renderOmni, sectionHtml, syncSheet, onState, onBlocked, close: closeCard, isOpen: cardOpen };
}
