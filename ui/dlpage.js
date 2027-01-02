'use strict';
// Все загрузки — вкладка silqo://downloads. Своего webview у неё нет: пока она
// активна, app.js показывает эту страницу в области контента (как историю).
// Список тот же, что у кнопки загрузок (сообщение `downloads` из Rust), здесь — весь:
// по дням, с поиском по имени файла и сайту и выбором нескольких строк.
// Отсюда уходят только номера загрузок: путь к файлу и адрес знает Rust, он же решает,
// что с ними можно сделать. Скачать заново и удалить файлы он даёт, только пока эта
// вкладка на экране.
function createDlPage(ax) {
  const $ = (s, r = document) => r.querySelector(s);
  // «Очистить список»: что убрать (файлы остаются на диске).
  const PRUNE = [
    { id: 'failed', name: uiText('Отменённые и неудачные') },
    { id: 'missing', name: uiText('Файлов нет на диске') },
    { id: 'done', name: uiText('Скачанные') },
    { id: 'all', name: uiText('Все') },
  ];

  const page = document.createElement('div');
  page.className = 'dpg';
  page.id = 'dpg';
  page.innerHTML = `<div class="dpg-in">
      <header class="dpg-head">
        <span class="dpg-t"><h2>${uiText('Загрузки')}</h2><p>${uiText('Файлы, скачанные в Silqo. Убранное из списка остаётся на диске, удалённые файлы уходят в корзину.')}</p></span>
        <span class="dpg-hb">
          <button class="btn" data-p="folder" title="${uiText('Открыть папку «Загрузки»')}">${icon('folder')}<span>${uiText('Папка')}</span></button>
          <button class="btn" id="dpgPruneBtn" title="${uiText('Очистить список — файлы останутся на диске')}" aria-expanded="false" aria-controls="dpgPrune">${icon('trash')}<span>${uiText('Очистить список')}</span></button>
        </span>
      </header>
      <div class="dpg-panel" id="dpgPrune" hidden>
        <div class="dpg-pt"><b>${uiText('Очистить список')}</b><small>${uiText('Строки пропадут из списка, а сами файлы останутся на диске.')}</small></div>
        <span class="seg" role="radiogroup" aria-label="${uiText('Что убрать')}">${PRUNE.map((p) => `<button role="radio" data-what="${p.id}">${p.name}</button>`).join('')}</span>
        <div class="btns"><button class="btn danger" data-p="prune-go">${uiText('Убрать')}</button><button class="btn ghost" data-p="prune-cancel">${uiText('Отмена')}</button></div>
      </div>
      <div class="dpg-bar" id="dpgBar">
        <div class="dpg-tools">
          <label class="dpg-all" title="${uiText('Выбрать все (Ctrl+A)')}"><input type="checkbox" class="dpg-ck" id="dpgAll" aria-label="${uiText('Выбрать все')}"></label>
          <label class="dpg-find">${icon('search')}<input id="dpgFind" type="text" spellcheck="false" autocomplete="off" placeholder="${uiText('Искать в загрузках')}" aria-label="${uiText('Искать по имени файла и сайту')}"><span class="dpg-n" id="dpgN"></span><button class="ib sm" data-p="find-clear" title="${uiText('Очистить поиск (Esc)')}" hidden>${icon('x')}</button></label>
        </div>
        <div class="dpg-sel" id="dpgSel" hidden>
          <span class="dpg-sel-n" id="dpgSelN" role="status"></span>
          <span class="grow"></span>
          <button class="btn" data-p="sel-remove" title="${uiText('Убрать выбранные из списка (Delete) — файлы останутся')}" aria-label="${uiText('Убрать из списка')}">${icon('x')}<span>${uiText('Убрать из списка')}</span></button>
          <button class="btn" data-p="sel-trash" aria-label="${uiText('Удалить файлы')}">${icon('trash')}<span>${uiText('Удалить файлы')}</span></button>
          <button class="ib sm" data-p="sel-none" title="${uiText('Снять выбор (Esc)')}" aria-label="${uiText('Снять выбор')}">${icon('x')}</button>
        </div>
        <div class="dpg-panel dpg-confirm" id="dpgConfirm" role="alertdialog" aria-labelledby="dpgConfirmT" aria-describedby="dpgConfirmS" hidden>
          <div class="dpg-pt"><b id="dpgConfirmT"></b><small id="dpgConfirmS"></small></div>
          <div class="btns"><button class="btn danger" data-p="trash-go">${icon('trash')}<span>${uiText('В корзину')}</span></button><button class="btn ghost" data-p="trash-cancel">${uiText('Отмена')}</button></div>
        </div>
      </div>
      <div class="dpg-list" id="dpgList" role="list" aria-label="${uiText('Загрузки')}"></div>
      <div class="dpg-empty" id="dpgEmpty" hidden></div>
    </div>`;
  $('#content').append(page);

  const input = $('#dpgFind', page);
  const list = $('#dpgList', page);
  const empty = $('#dpgEmpty', page);
  const bar = $('#dpgBar', page);
  const allCk = $('#dpgAll', page);
  const selBar = $('#dpgSel', page);
  const pruneBox = $('#dpgPrune', page);
  const pruneBtn = $('#dpgPruneBtn', page);
  const confirmBox = $('#dpgConfirm', page);

  // Загрузки из Rust, новые первыми, и показанные после поиска (в том же порядке).
  let items = [];
  let byId = new Map();
  let visible = [];
  // Можно ли перетащить готовый файл из строки на сайт или в папку (src/downloads/drag.rs).
  let canDrag = false;
  let shown = false;
  let tabId = null;
  let q = '';
  let words = [];
  // Выбранные строки и откуда Shift выбирает диапазон.
  const selected = new Set();
  let anchor = null;
  // Файлы этих загрузок уходят в корзину: строки бледные, пока Rust не ответит.
  const busy = new Set();
  const filters=createDownloadFilters({page,bar,send:ax.send,projects:ax.projects,refresh:search});

  // ---------- форматирование ----------
  const DAY = 86400000;
  const startOfDay = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const dayKey = (d) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
  const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);
  function dayLabel(d) {
    const now = new Date();
    // round: в день перевода часов сутки короче или длиннее.
    const ago = Math.round((startOfDay(now) - startOfDay(d)) / DAY);
    if (ago === 0) return uiText('Сегодня');
    if (ago === 1) return uiText('Вчера');
    const weekday = d.toLocaleDateString(uiLocale, { weekday: 'long' });
    const date = d.toLocaleDateString(uiLocale, { day: 'numeric', month: 'long' });
    return `${cap(weekday)}, ${date}${d.getFullYear() !== now.getFullYear() ? ` ${d.getFullYear()}` : ''}`;
  }
  const timeOf = (sec) => new Date(sec * 1000).toLocaleTimeString(uiLocale, { hour: '2-digit', minute: '2-digit' });
  const whenOf = (sec) => new Date(sec * 1000).toLocaleString(uiLocale, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' });
  function took(sec) {
    if (!(sec >= 1)) return uiText('меньше чем за секунду');
    if (sec < 60) return `${uiText('за')} ${Math.round(sec)} ${uiText('с')}`;
    if (sec < 3600) return `${uiText('за')} ${Math.round(sec / 60)} ${uiText('мин')}`;
    return `${uiText('за')} ${Math.floor(sec / 3600)} ${uiText('ч')} ${Math.round((sec % 3600) / 60)} ${uiText('мин')}`;
  }
  const num = (n) => n.toLocaleString(uiLocale);
  const files = (n) => `${num(n)} ${uiPlural(n, 'файл', 'файла', 'файлов')}`;
  const rows = (n) => `${num(n)} ${uiPlural(n, 'строку', 'строки', 'строк')}`;
  const hostOf = (url) => {
    try { const u = new URL(url); return /^https?:$/.test(u.protocol) ? u.hostname.replace(/^www\./, '') : ''; } catch { return ''; }
  };
  // Сайт — страница, с которой скачали, а без неё — сам адрес файла.
  const siteOf = (d) => hostOf(d.page) || hostOf(d.url);

  // ---------- состояния ----------
  const openable = (d) => d.status === 'done' && d.exists;
  const web = (d) => /^https?:\/\//i.test(d.url);
  const pct = (d) => (d.total ? Math.min(100, (d.received / d.total) * 100) : 0);

  // ---------- поиск ----------
  const reEsc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  function marked(text) {
    if (!words.length) return ax.esc(text);
    const re = new RegExp(words.map(reEsc).join('|'), 'giu');
    let out = '';
    let at = 0;
    for (const m of text.matchAll(re)) {
      if (!m[0]) continue;
      out += `${ax.esc(text.slice(at, m.index))}<mark>${ax.esc(m[0])}</mark>`;
      at = m.index + m[0].length;
    }
    return out + ax.esc(text.slice(at));
  }
  // Каждое слово — в имени файла или в сайте (страницы или самого файла).
  function matches(d) {
    if(!filters.match(d))return false;
    if (!words.length) return true;
    const hay = `${d.name}\n${siteOf(d)}\n${hostOf(d.url)}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  }

  // ---------- строки ----------
  function subHtml(d) {
    const site = siteOf(d);
    const parts = (...p) => p.filter(Boolean).join(' · ');
    switch (d.status) {
      case 'active':
        if (d.ask) return ax.esc(d.disguised ? uiText('Внутри программа, хотя имя у файла обычное') : uiText('Этот тип файла может навредить компьютеру'));
        return ax.esc(ax.dl.progress(d));
      case 'done': return parts(ax.esc(ax.dl.size(d.total ?? d.received)), site && marked(site));
      case 'cancelled': return parts(d.error && ax.esc(uiNotice(d.error)), site && marked(site)) || uiText('Загрузку отменили');
      default: return parts(ax.esc(uiNotice(d.error) || uiText('Не удалось скачать')), site && marked(site));
    }
  }
  function pill(d) {
    if (d.ask) return `<span class="dr-pill warn">${uiText('Ждёт решения')}</span>`;
    if (d.status === 'done' && !d.exists) return `<span class="dr-pill">${uiText('Файла нет на диске')}</span>`;
    if (d.status === 'cancelled') return `<span class="dr-pill">${uiText('Отменено')}</span>`;
    if (d.status === 'failed') return `<span class="dr-pill bad">${uiText('Ошибка')}</span>`;
    return '';
  }
  function actsHtml(d) {
    const b = (a, ic, t) => `<button class="ib sm" data-a="${a}" title="${t}" aria-label="${t}: ${ax.esc(d.name)}">${icon(ic)}</button>`;
    const out = [];
    if (d.status === 'active') {
      if (d.ask) return '';
      if(d.queued)return ax.dl.controls(d);
      out.push(b('show', 'folder', uiText('Показать в папке')));
      out.push(ax.dl.controls(d));
      return out.join('');
    }
    if (openable(d)) out.push(b('show', 'folder', uiText('Показать в папке')));
    if (web(d)) {
      out.push(b('copy', 'copy', uiText('Копировать ссылку')));
      out.push(b('retry', 'reload', openable(d) ? uiText('Скачать ещё раз') : uiText('Скачать заново')));
    }
    out.push(b('remove', 'x', uiText('Убрать из списка')));
    return out.join('');
  }
  function tip(d) {
    const lines = [d.name];
    if (web(d)) lines.push(d.url.length > 300 ? `${d.url.slice(0, 300)}…` : d.url);
    if (d.page && d.page !== d.url) lines.push(`${uiText('Со страницы')} ${d.page.length > 300 ? `${d.page.slice(0, 300)}…` : d.page}`);
    if (d.status === 'done' && d.ended) lines.push(`${uiText('Скачан')} ${whenOf(d.ended)}, ${took(d.ended - d.at)}`);
    else lines.push(`${uiText('Начат')} ${whenOf(d.at)}`);
    if (openable(d)) lines.push(uiText('Открыть — щелчок по имени или Enter'));
    if (openable(d) && canDrag) lines.push(uiText('Перетащите файл в папку или в другую программу'));
    return lines.join('\n');
  }
  function rowClass(d) {
    return `dr st-${d.status}${d.duplicate?' duplicate ask':''}${d.ask ? ' ask' : ''}${openable(d) ? ' open' : ''}${d.status === 'done' && !d.exists ? ' gone' : ''}`
      + `${selected.has(d.id) ? ' sel' : ''}${busy.has(d.id) ? ' busy' : ''}`;
  }
  // Строка — один элемент с data-id: на него же потом вешаются и другие жесты.
  function rowHtml(d) {
    const { ext, color } = ax.dl.badge(d.name);
    const fill = d.ask ? 'var(--dl-warn)' : d.status === 'cancelled' || d.status === 'failed' || !d.exists ? 'var(--t3)' : color;
    const barHtml = ax.dl.progressBar(d);
    // «Удалить» — та же отмена: файл не сохраняется (как в списке у кнопки).
    const ask = d.duplicate ? ax.dl.repeat() : d.ask
      ? `<span class="dl-ask"><button class="btn" data-a="cancel">${uiText('Удалить')}</button><button class="btn ghost" data-a="keep">${uiText('Сохранить всё равно')}</button></span>`
      : '';
    const tag=d.status==='done'&&filters.open()
      ?`<button class="dr-file-link" type="button" data-a="tag" title="${uiText('Привязать к проекту')}">${ax.esc(filters.hint(d)||(uiText('Привязать к проекту')))}${d.project?'':'  ＋'}</button>`:'';
    const drag = openable(d) && canDrag ? ` data-drag-file="${d.id}"` : '';
    return `<div class="${rowClass(d)}" data-id="${d.id}"${drag} tabindex="0" role="listitem" title="${ax.esc(tip(d))}">`
      + `<input type="checkbox" class="dpg-ck" tabindex="-1" aria-label="${uiText('Выбрать «')}${ax.esc(d.name)}»"${selected.has(d.id) ? ' checked' : ''}>`
      + `<span class="dl-ext" style="--f:${fill}">${ext ? ax.esc(ext) : icon('file')}</span>`
      + `<span class="dr-main"><span class="dr-top"><span class="dr-name">${marked(d.name)}</span>${pill(d)}</span>`
      + `<span class="dr-sub">${subHtml(d)}</span>${barHtml}${ask}${tag}</span>`
      + `<span class="dr-end"><span class="dr-acts">${actsHtml(d)}</span><span class="dr-time">${timeOf(d.at)}</span></span></div>`;
  }
  const rowEl = (id) => list.querySelector(`.dr[data-id="${id}"]`);

  // Строки рисуются частями по мере прокрутки: тысяча строк разом — треть секунды.
  const STEP = 150;
  let drawn = 0;
  // Строки `visible[from..to)` — в конец списка: тот же день продолжает свою карточку.
  function draw(to) {
    to = Math.min(to, visible.length);
    if (to <= drawn) return;
    const last = list.lastElementChild;
    let day = last?.dataset.day;
    let cont = '';
    let out = '';
    for (let i = drawn; i < to; i++) {
      const d = visible[i];
      const date = new Date(d.at * 1000);
      const key = dayKey(date);
      if (key !== day) {
        if (out) out += '</div></section>';
        out += `<section class="dpg-g" data-day="${key}"><h4 class="dpg-gt">${ax.esc(dayLabel(date))}</h4><div class="dpg-card">`;
        day = key;
      }
      if (out) out += rowHtml(d); else cont += rowHtml(d);
    }
    if (out) out += '</div></section>';
    if (cont) last.lastElementChild.insertAdjacentHTML('beforeend', cont);
    if (out) list.insertAdjacentHTML('beforeend', out);
    drawn = to;
  }
  // Низ нарисованного подошёл к экрану — ещё часть.
  function more() {
    if (!shown || drawn >= visible.length) return;
    if (list.getBoundingClientRect().bottom - page.getBoundingClientRect().bottom < 800) draw(drawn + STEP);
  }
  page.addEventListener('scroll', more, { passive: true });
  new ResizeObserver(more).observe(page);
  // Строка `i` (по порядку на экране) нарисована.
  const reach = (i) => { if (i >= drawn) draw(i + 1 + STEP); };

  // Список заново: при новом списке из Rust и при поиске. Нарисовано столько же,
  // сколько было (прокрутка не прыгает); фокус остаётся на той же строке, а если
  // её убрали — на соседней.
  function render() {
    if (!shown) return;
    const was = visible;
    visible = items.filter(matches);
    const ids = new Set(visible.map((d) => d.id));
    // Выбор — только среди показанных: скрытое поиском не удалится заодно.
    for (const id of selected) if (!ids.has(id)) selected.delete(id);
    if (anchor != null && !ids.has(anchor)) anchor = null;
    const focused = document.activeElement?.closest?.('.dr');
    const focusId = focused && list.contains(focused) ? +focused.dataset.id : null;
    const focusAt = focusId == null ? -1 : was.findIndex((d) => d.id === focusId);
    const want = Math.max(STEP, drawn);
    const top = page.scrollTop;
    list.textContent = '';
    drawn = 0;
    draw(want);
    page.scrollTop = top;
    if (focusId != null) {
      const at = visible.findIndex((d) => d.id === focusId);
      const i = at >= 0 ? at : Math.min(focusAt, visible.length - 1);
      if (i >= 0) reach(i);
      (i >= 0 ? rowEl(visible[i].id) : input)?.focus({ preventScroll: true });
    }
    renderMeta();
    requestAnimationFrame(more);
  }

  function renderMeta() {
    const none = items.length === 0;
    const nothing = !none && visible.length === 0;
    bar.hidden = none;
    pruneBtn.hidden = !items.some((d) => d.status !== 'active');
    if (pruneBtn.hidden && !pruneBox.hidden) togglePrune(false);
    $('#dpgN', page).textContent = q && visible.length ? `${uiText('Найдено:')} ${num(visible.length)}` : '';
    input.placeholder = none ? uiText('Искать в загрузках')
      : `${uiText('Искать в')} ${num(items.length)} ${uiPlural(items.length, 'загрузке', 'загрузках', 'загрузках')} ${uiText('— по имени файла и сайту')}`;
    empty.hidden = !(none || nothing);
    if (none) {
      empty.innerHTML = `<span class="hero-ic">${icon('download')}</span><b>${uiText('Загрузок пока нет')}</b><span>${uiText('Здесь появятся файлы, которые вы скачаете.')}</span>`;
    } else if (nothing&&!q) {
      empty.textContent=uiText('Ничего не нашлось');
    } else if (nothing) {
      empty.innerHTML = `<span class="hero-ic">${icon('search')}</span><b>${uiText('Ничего не нашлось')}</b><span>${uiText('Нет загрузок, где в имени файла или сайте есть «')}${ax.esc(q)}»</span>`;
    }
    syncSel();
    if (!pruneBox.hidden) syncPrune();
  }

  // ---------- выбор ----------
  const selItems = () => visible.filter((d) => selected.has(d.id));
  // Идущую загрузку не убрать и не удалить, пока она не закончится.
  const actionable = () => selItems().filter((d) => d.status !== 'active');
  function setSel(id, on) {
    if (on) selected.add(id); else selected.delete(id);
    const row = rowEl(id);
    if (!row) return;
    row.classList.toggle('sel', on);
    const ck = row.querySelector('.dpg-ck');
    if (ck) ck.checked = on;
  }
  function clearSel() {
    for (const id of [...selected]) setSel(id, false);
    anchor = null;
    syncSel();
  }
  function selectAll() {
    for (const d of visible) setSel(d.id, true);
    syncSel();
  }
  // От `anchor` до `id` включительно (по порядку на экране).
  function selectRange(id) {
    const order = visible.map((d) => d.id);
    const a = order.indexOf(anchor ?? id);
    const b = order.indexOf(id);
    if (a < 0 || b < 0) return;
    for (let i = Math.min(a, b); i <= Math.max(a, b); i++) setSel(order[i], true);
    syncSel();
  }
  function toggle(id) {
    setSel(id, !selected.has(id));
    anchor = id;
    syncSel();
  }
  function syncSel() {
    const n = selected.size;
    page.classList.toggle('selecting', n > 0);
    selBar.hidden = n === 0;
    allCk.checked = visible.length > 0 && n === visible.length;
    allCk.indeterminate = n > 0 && n < visible.length;
    allCk.disabled = visible.length === 0;
    $('#dpgSelN', page).textContent = n ? `${uiText('Выбрано:')} ${num(n)}${n < visible.length ? ` ${uiText('из')} ${num(visible.length)}` : ''}` : '';
    const acts = actionable();
    const onDisk = acts.filter(openable).length;
    $('[data-p=sel-remove]', page).disabled = acts.length === 0;
    const trash = $('[data-p=sel-trash]', page);
    trash.disabled = onDisk === 0;
    trash.title = onDisk ? `${uiText('Отправить в корзину')} ${files(onDisk)} (Shift+Delete)` : uiText('У выбранных загрузок нет файлов на диске');
    if (!confirmBox.hidden) {
      if (onDisk === 0) toggleConfirm(false); else syncConfirm();
    }
  }
  allCk.addEventListener('change', () => { if (allCk.checked) selectAll(); else clearSel(); });

  // ---------- действия ----------
  // Двойной щелчок по имени — не два запуска файла.
  let opened = { id: null, at: 0 };
  function open(d) {
    const now = performance.now();
    if (opened.id === d.id && now - opened.at < 800) return;
    opened = { id: d.id, at: now };
    ax.send({ cmd: 'download_open', id: d.id });
  }
  function remove(ids) {
    const live = ids.filter((id) => byId.get(id)?.status !== 'active');
    if (!live.length) return;
    // Строки уходят, когда Rust пришлёт новый список, — через миллисекунды.
    ax.send({ cmd: 'downloads_remove', ids: live });
    if (live.length > 1) ax.toast(`${uiText('Убрано из списка:')} ${num(live.length)} ${uiPlural(live.length, 'загрузка', 'загрузки', 'загрузок')}`);
  }
  function act(a, d) {
    switch (a) {
      case 'show': ax.send({ cmd: 'download_show', id: d.id }); break;
      case 'pause': case 'resume': ax.send({ cmd: 'download_pause', id: d.id, paused: a === 'pause' }); break;
      case 'cancel': ax.send({ cmd: 'download_cancel', id: d.id }); break;
      case 'proceed':ax.send({cmd:'download_proceed',id:d.id});break;
      case 'tag':filters.tag(d);break;
      case 'keep': ax.send({ cmd: 'download_keep', id: d.id }); break;
      case 'copy': ax.copyText(d.url); ax.toast(uiText('Ссылка на файл скопирована')); break;
      case 'retry': ax.send({ cmd: 'download_retry', id: d.id }); break;
      case 'remove': remove([d.id]); break;
    }
  }

  // ---------- «Удалить файлы»: подтверждение и корзина ----------
  function syncConfirm() {
    const acts = actionable();
    const onDisk = acts.filter(openable).length;
    const rest = acts.length - onDisk;
    $('#dpgConfirmT', page).textContent = `${uiText('Удалить')} ${files(onDisk)} ${uiText('с диска?')}`;
    $('#dpgConfirmS', page).textContent = uiText('Файлы уйдут в корзину — вернуть их можно оттуда. Их строки пропадут из списка.')
      + (rest ? ` ${uiText('Ещё')} ${rows(rest)} ${uiText('без файла просто уйдут из списка.')}` : '');
  }
  function toggleConfirm(on) {
    const want = on ?? confirmBox.hidden;
    confirmBox.hidden = !want;
    if (!want) return;
    togglePrune(false);
    syncConfirm();
    requestAnimationFrame(() => $('[data-p=trash-go]', confirmBox).focus({ preventScroll: true }));
  }
  function askTrash() {
    if (!actionable().some(openable)) return;
    toggleConfirm(true);
  }
  function trashNow() {
    const ids = actionable().map((d) => d.id);
    toggleConfirm(false);
    if (!ids.length) return;
    for (const id of ids) {
      busy.add(id);
      rowEl(id)?.classList.add('busy');
    }
    ax.send({ cmd: 'downloads_trash', ids });
    clearSel();
    list.querySelector('.dr:not(.busy)')?.focus({ preventScroll: true });
  }
  // Ответ Rust: список уже пришёл новым, осталось сказать, чем кончилось.
  function onTrashed(m) {
    const moved = Math.max(0, +m.moved || 0);
    const failed = Math.max(0, +m.failed || 0);
    for (const id of busy) rowEl(id)?.classList.remove('busy');
    busy.clear();
    if (failed) {
      ax.toast(`${moved ? `${uiText('В корзину:')} ${files(moved)}. ` : ''}${uiText('Не удалось удалить')} ${files(failed)} — ${failed === 1 ? uiText('он открыт') : uiText('они открыты')} ${uiText('в другой программе или удаление отменили')}`);
    } else if (moved) {
      ax.toast(`${uiText('В корзину:')} ${files(moved)}`);
    } else {
      ax.toast(uiText('Файлов на диске не было — убрано из списка'));
    }
  }

  // ---------- «Очистить список» ----------
  let what = 'failed';
  function pruneCount(w) {
    return items.filter((d) => d.status !== 'active' && (w === 'all'
      || (w === 'done' && d.status === 'done')
      || (w === 'failed' && (d.status === 'cancelled' || d.status === 'failed'))
      || (w === 'missing' && d.status === 'done' && !d.exists))).length;
  }
  function togglePrune(on) {
    const want = on ?? pruneBox.hidden;
    pruneBox.hidden = !want;
    pruneBtn.classList.toggle('on', want);
    pruneBtn.setAttribute('aria-expanded', String(want));
    if (!want) return;
    toggleConfirm(false);
    // Сначала то, что есть: первое условие, под которое что-то попадает.
    what = PRUNE.find((p) => pruneCount(p.id) > 0)?.id || 'all';
    syncPrune();
    // Файлы могли удалить мимо Silqo: «Файлов нет на диске» считаем по свежему списку.
    ax.send({ cmd: 'downloads_list' });
  }
  function syncPrune() {
    pruneBox.querySelectorAll('[data-what]').forEach((b) => {
      const on = b.dataset.what === what;
      b.classList.toggle('on', on);
      b.setAttribute('aria-checked', String(on));
      b.tabIndex = on ? 0 : -1;
    });
    const n = pruneCount(what);
    const go = $('[data-p=prune-go]', pruneBox);
    go.disabled = !n;
    go.textContent = n ? `${uiText('Убрать')} ${rows(n)}` : uiText('Таких загрузок нет');
  }
  function pruneNow() {
    const n = pruneCount(what);
    if (!n) return;
    ax.send({ cmd: 'downloads_prune', what });
    togglePrune(false);
    ax.toast(`${uiText('Убрано из списка:')} ${num(n)} ${uiPlural(n, 'загрузка', 'загрузки', 'загрузок')}`);
    pruneBtn.focus({ preventScroll: true });
  }
  pruneBtn.addEventListener('click', () => togglePrune());
  pruneBox.addEventListener('keydown', (e) => {
    // Стрелки по выбору условия, как в любой группе переключателей.
    const b = e.target.closest('[data-what]');
    if (!b || (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft')) return;
    e.preventDefault();
    const i = PRUNE.findIndex((p) => p.id === b.dataset.what) + (e.key === 'ArrowRight' ? 1 : -1);
    what = PRUNE[(i + PRUNE.length) % PRUNE.length].id;
    syncPrune();
    $(`[data-what="${what}"]`, pruneBox).focus();
  });

  // ---------- щелчки ----------
  page.addEventListener('click', (e) => {
    const b = e.target.closest('[data-p],[data-what]');
    if (!b) return;
    if (b.dataset.what) { what = b.dataset.what; syncPrune(); return; }
    switch (b.dataset.p) {
      case 'folder': ax.send({ cmd: 'downloads_folder' }); break;
      case 'prune-go': pruneNow(); break;
      case 'prune-cancel': togglePrune(false); pruneBtn.focus(); break;
      case 'find-clear': input.value = ''; syncFind(); search(); input.focus(); break;
      case 'sel-remove': remove(actionable().map((d) => d.id)); break;
      case 'sel-trash': askTrash(); break;
      case 'sel-none': clearSel(); break;
      case 'trash-go': trashNow(); break;
      case 'trash-cancel': toggleConfirm(false); $('[data-p=sel-trash]', page).focus(); break;
    }
  });
  // Щелчок по имени открывает файл, по кнопкам — их действие, по флажку и остальной
  // строке — выбирает её (Shift — диапазон). Двойной щелчок по строке тоже открывает.
  list.addEventListener('click', (e) => {
    const row = e.target.closest('.dr');
    if (!row || e.button !== 0 || row.classList.contains('busy')) return;
    const id = +row.dataset.id;
    const d = byId.get(id);
    if (!d) return;
    const a = e.target.closest('[data-a]');
    if (a) { act(a.dataset.a, d); return; }
    const ck = e.target.closest('.dpg-ck');
    if (e.shiftKey && anchor != null) {
      if (ck) ck.checked = selected.has(id);
      selectRange(id);
      return;
    }
    if (ck) { setSel(id, ck.checked); anchor = id; syncSel(); return; }
    if (e.target.closest('.dr-name') && openable(d) && !e.ctrlKey && !e.metaKey) { open(d); return; }
    toggle(id);
  });
  list.addEventListener('dblclick', (e) => {
    const row = e.target.closest('.dr');
    if (!row || e.target.closest('[data-a],.dpg-ck,.dr-name,.dl-ask')) return;
    const d = byId.get(+row.dataset.id);
    // Два щелчка уже выбрали строку и сняли выбор — остаётся открыть.
    if (d && openable(d)) open(d);
  });
  // Готовый файл можно вытащить из строки в папку или в другую программу — тем же
  // системным перетаскиванием, что и в списке у кнопки загрузок.
  ax.dl.dragSource(list);

  // Shift+щелчок не выделяет текст страницы, а флажок не забирает фокус у строки:
  // стрелки и пробел после щелчка по нему работают дальше.
  list.addEventListener('mousedown', (e) => {
    const row = e.target.closest('.dr');
    if (!row) return;
    if (e.target.closest('.dpg-ck')) { e.preventDefault(); row.focus({ preventScroll: true, focusVisible: false }); }
    else if (e.shiftKey) e.preventDefault();
  });

  // ---------- клавиатура ----------
  list.addEventListener('keydown', (e) => {
    const row = e.target.closest('.dr');
    if (!row || e.target !== row) return;
    const id = +row.dataset.id;
    const d = byId.get(id);
    const all = () => [...list.querySelectorAll('.dr')];
    // Строки дальше нарисованных дорисовываются, когда до них доходят стрелками.
    const mod = e.ctrlKey || e.metaKey;
    const go = (to) => {
      if (!to) return;
      to.focus();
      if (e.shiftKey) {
        if (anchor == null) anchor = id;
        selectRange(+to.dataset.id);
      }
    };
    if (e.key === 'Enter') { e.preventDefault(); if (d && openable(d)) open(d); }
    else if (e.key === ' ') {
      e.preventDefault();
      if (e.shiftKey && anchor != null) selectRange(id); else toggle(id);
    } else if (e.key === 'Delete') {
      e.preventDefault();
      // Действие — над выбранными, если эта строка среди них, иначе над ней одной.
      const inSel = selected.has(id);
      if (!e.shiftKey) { remove(inSel ? actionable().map((x) => x.id) : [id]); return; }
      if (!inSel) { clearSel(); toggle(id); }
      askTrash();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const i = all().indexOf(row) + (e.key === 'ArrowDown' ? 1 : -1);
      if (i < 0) { input.focus(); return; }
      reach(i);
      const rs = all();
      go(rs[Math.min(i, rs.length - 1)]);
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      if (e.key === 'End') draw(visible.length);
      const rs = all();
      go(e.key === 'Home' ? rs[0] : rs[rs.length - 1]);
    } else if (mod && e.code === 'KeyA') {
      e.preventDefault();
      selectAll();
    }
  });
  page.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    if (!confirmBox.hidden) { toggleConfirm(false); $('[data-p=sel-trash]', page).focus(); }
    else if (!pruneBox.hidden) { togglePrune(false); pruneBtn.focus(); }
    else if (selected.size && e.target !== input) clearSel();
    else return;
    e.preventDefault();
    e.stopPropagation();
  });

  // ---------- поиск ----------
  const syncFind = () => { $('[data-p=find-clear]', page).hidden = !input.value; };
  function search() {
    q = input.value.trim();
    words = q.toLowerCase().split(/\s+/).filter(Boolean);
    page.scrollTop = 0;
    render();
  }
  let searchTimer = 0;
  input.addEventListener('input', () => {
    clearTimeout(searchTimer);
    syncFind();
    searchTimer = setTimeout(search, 60);
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && input.value) { e.preventDefault(); e.stopPropagation(); input.value = ''; syncFind(); search(); }
    else if (e.key === 'ArrowDown' || e.key === 'Enter') { e.preventDefault(); list.querySelector('.dr')?.focus(); }
  });

  // ---------- сообщения из Rust ----------
  function onList(m) {
    if (tabId == null) return;
    items = Array.isArray(m.items) ? m.items : [];
    byId = new Map(items.map((d) => [d.id, d]));
    canDrag = !!m.can_drag;
    filters.update(m,items);
    for (const id of busy) if (!byId.has(id)) busy.delete(id);
    render();
  }
  // Прогресс — только в своей строке: подпись и полоса, без перерисовки списка.
  function onProgress(m) {
    const d = byId.get(m.id);
    if (!d || d.status !== 'active') return;
    d.received = +m.received || 0;
    if (m.total) d.total = +m.total;
    const row = shown && rowEl(d.id);
    if (!row) return;
    row.querySelector('.dr-sub').innerHTML = subHtml(d);
    const b = row.querySelector('.dl-bar');
    if (b) {
      b.classList.toggle('ind', !d.total);
      b.firstElementChild.style.setProperty('--p', pct(d).toFixed(1));
    }
  }

  // Вернулись в окно — файлы могли удалить или перенести в Проводнике.
  let refreshed = 0;
  addEventListener('focus', () => {
    if (!shown || performance.now() - refreshed < 2000) return;
    refreshed = performance.now();
    ax.send({ cmd: 'downloads_list' });
  });

  // ---------- снаружи ----------
  // `on` — активна вкладка загрузок `id`. Открыли её — свежий список и курсор в поиске.
  function show(on, id) {
    if (!on) {
      if (shown) { togglePrune(false); toggleConfirm(false); }
      shown = false;
      return;
    }
    if (shown && id === tabId) return;
    shown = true;
    if (id !== tabId) {
      // Другая вкладка загрузок (прежнюю закрыли): с начала, без поиска и выбора.
      tabId = id;
      input.value = '';
      syncFind();
      q = '';
      words = [];
      selected.clear();
      anchor = null;
      page.scrollTop = 0;
    }
    render();
    refreshed = performance.now();
    ax.send({ cmd: 'downloads_list' });
    requestAnimationFrame(() => { if(shown&&tabId===id)focus(); });
  }
  function focus() {
    input.focus({ preventScroll: true });
    input.select();
  }

  function release() {
    clearTimeout(searchTimer);
    tabId = anchor = null;
    selected.clear();
    items = [];
    visible = [];
    byId.clear();
    drawn = 0;
    list.replaceChildren();
  }

  return { release, project:id=>{input.value='';syncFind();filters.project(id);},
    projects:()=>{filters.options();if(shown)render();}, render: show, focus, onList, onProgress, onTrashed, isShown: () => shown };
}
