// Режим концентрации не сохраняется в раскладке. Время считаем по
// абсолютной отметке, чтобы таймер пережил сон и сворачивание окна.
function createFocusMode(ax) {
  const app = document.getElementById('app');
  const strip = document.getElementById('focusStrip');
  const timer = document.getElementById('focusTimer');
  const title = document.getElementById('focusTitle');
  const length = document.getElementById('focusLength');
  const start = document.getElementById('focusStart');
  let tick;
  let end = 0;
  function stop() {
    if (strip.hidden) return;
    clearInterval(tick);
    strip.hidden = true;
    app.classList.remove('focused-page');
    ax.layout();
  }
  function clock() {
    const s = end ? Math.max(0, Math.ceil((end - Date.now()) / 1000)) : 0;
    timer.textContent = end ? Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0') : '';
    if (end && !s) { stop(); ax.toast(uiText('Время концентрации истекло')); }
  }
  function refresh() {
    const tab = ax.activeTab();
    start.disabled = !ax.isPage(tab);
    if (strip.hidden) return;
    if (start.disabled) { stop(); return; }
    title.textContent = tab.title || tab.url;
  }
  function toggle() {
    if (!strip.hidden) { stop(); return; }
    if (!ax.isPage(ax.activeTab())) { ax.toast(uiText('Сначала откройте страницу')); return; }
    if (!ax.prepare()) return;
    strip.hidden = false;
    app.classList.add('focused-page');
    end = +length.value ? Date.now() + (+length.value * 60000) : 0;
    refresh();
    schedule();
    ax.layout();
  }
  function schedule(){
    clearInterval(tick);
    if(strip.hidden||!activity.visible())return;
    clock();
    if(end&&!strip.hidden)tick=setInterval(clock,1000);
  }
  activity.watch(schedule);
  document.getElementById('focusExit').addEventListener('click', stop);
  start.addEventListener('click', toggle);
  document.addEventListener('keydown', (event) => {
    if (!strip.hidden && event.key === 'Escape' && !document.querySelector('dialog[open]')) stop();
  });
  return { refresh, stop, toggle };
}

// Панель живёт рядом с настоящим webview. Если места мало, временно
// перекрываем страницу штатным механизмом снимков, как меню настроек.
function createDesk(ax) {
  const $ = (id) => document.getElementById(id);
  const app = $('app');
  const panel = $('desk');
  const button = $('deskBtn');
  const list = $('deskList');
  const edit = $('deskEdit');
  const query = $('deskQuery');
  const filter = $('deskFilter');
  const add = $('deskAdd');
  const rows = $('deskRows');
  const msg = $('deskMessage');
  const more = $('deskMore');
  const title = $('noteTitle');
  const body = $('noteBody');
  const saved = $('deskSaved');
  const discard = $('deskDiscard');
  const labels = { bookmarks: uiText('Закладки'), notes: uiText('Заметки'), reading: uiText('Список чтения') };
  const pageSize = 80;
  let bookmarks = [];
  let entries = [];
  let view = 'bookmarks';
  let limit = pageSize;
  let request = 0;
  let pending = null;
  let draft = null;
  let auto;
  let afterSave = null;
  let floating = false;
  let watching = false;
  let requestedNote = null;
  let unavailable = false;
  let source = '';
  let lastStart;
  const queued = new Set();

  const web = (s) => {
    try {
      const url = new URL(s);
      return /^https?:$/.test(url.protocol) && !url.username && !url.password;
    } catch { return false; }
  };
  const host = (s) => { try {return new URL(s).host || s;} catch {return s;} };
  const message = (s = '') => { msg.textContent = s; msg.hidden = !s; };
  function send(action) {
    request = request % 0xffffffff + 1;
    ax.send({ cmd: 'notebook', request, action });
    return request;
  }
  function watch(open) {
    if (open !== watching) { watching = open; send({ op: 'watch', open }); }
  }
  const short = (item) => item.title || item.body?.trim().split('\n', 1)[0].slice(0, 120) || host(item.url);
  const ref = (entry) => ({ id: entry.id, version: entry.version });
  function node(tag, cls, text) {
    const el = document.createElement(tag);
    el.className = cls;
    if (text) el.textContent = text;
    return el;
  }
  function control(symbol, name, click) {
    const el = node('button', 'ib sm');
    el.innerHTML = icon(symbol);
    el.title = name;
    el.setAttribute('aria-label', name);
    el.addEventListener('click', click);
    return el;
  }
  function row(item) {
    const line = node('div', 'desk-row');
    const main = node('button', 'desk-item');
    const glyph = node('span', 'desk-icon');
    const name = short(item);
    const note = view === 'notes';
    const mark = view === 'bookmarks';
    const caption = item.folder || (note ? item.body?.trim().slice(0, 160) : '') || host(item.url || '') || uiText('Заметка');
    glyph.innerHTML = icon(mark ? 'star' : item.pinned ? 'tack' : note ? 'file' : item.read ? 'check' : 'globe');
    glyph.classList.toggle('accent', !!item.pinned || (!mark && !note && !item.read));
    const text = node('span', 'desk-caption');
    text.append(node('b', '', name), node('small', '', caption));
    main.title = [name, item.url].filter(Boolean).join('\n');
    main.append(glyph, text);
    main.addEventListener('click', (e) => {
      if (note) { editor(item); return; }
      if (mark) ax.send({ cmd: 'bookmark_open', url: item.url, how: e.ctrlKey || e.metaKey ? 'background' : 'tab' });
      else send({ op: 'open', ...ref(item) });
      if (floating) close();
    });
    line.append(main);
    if (!mark) {
      const flip = (flag) => send({ op: 'set', ...ref(item), flag, value: !item[flag] });
      if (note) line.append(control(item.pinned ? 'untack' : 'tack', item.pinned ? uiText('Открепить') : uiText('Закрепить'), () => flip('pinned')));
      else line.append(control(item.read ? 'undo' : 'check', item.read ? uiText('Отметить непрочитанным') : uiText('Отметить прочитанным'), () => flip('read')));
      line.append(control(item.archived ? 'undo' : 'folder', item.archived ? uiText('Вернуть из архива') : uiText('В архив'), () => flip('archived')));
    }
    if (item.archived && !mark) {
      line.append(control('trash', uiText('В корзину Silqo'), () => ax.send({ cmd: 'center', action: { op: 'recycle', ...ref(item) } })));
    }
    return line;
  }
  function render() {
    if (panel.hidden || draft) return;
    const q = query.value.trim().toLocaleLowerCase();
    const isMark = view === 'bookmarks';
    const note = view === 'notes';
    const items = (isMark ? bookmarks : entries).filter((item) => {
      if (!isMark) {
        if ((item.body != null) !== note || (filter.value === 'archived') !== item.archived) return false;
        if (filter.value === 'pinned' && !item.pinned) return false;
        if (filter.value === 'read' && !item.read) return false;
        if (filter.value === 'unread' && item.read) return false;
      }
      return !q || [item.title, item.folder, item.body, item.url].some((s) => s && s.toLocaleLowerCase().includes(q));
    });
    if (!isMark) items.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.modified - a.modified);
    $('deskTitle').textContent = labels[view] + ' · ' + items.length;
    rows.replaceChildren(...items.slice(0, limit).map(row));
    more.hidden = limit >= items.length;
    if (!items.length) {
      const hint = q ? uiText('Ничего не найдено') : isMark ? uiText('Добавляйте закладки через Ctrl+D') :
        filter.value !== 'all' ? uiText('Здесь пока пусто') : note ? uiText('Создайте первую заметку') : uiText('Сохраните страницу, чтобы прочитать позже');
      rows.append(node('p', 'desk-empty', hint));
    }
    refresh();
  }
  function reset() { limit = pageSize; rows.scrollTop = 0; render(); }
  function switchTo(next) {
    requestedNote = null;
    view = Object.hasOwn(labels, next) ? next : 'bookmarks';
    for (const b of $('deskNav').children) b.setAttribute('aria-pressed', String(b.dataset.view === view));
    query.value = '';
    filter.hidden = add.hidden = view === 'bookmarks';
    watch(!filter.hidden);
    if (filter.hidden) { entries = []; unavailable = false; }
    if (!filter.hidden) {
      const notes = view === 'notes';
      const opts = notes ? [['pinned', uiText('Закреплённые')]] : [['unread', uiText('Не прочитано')], ['read', uiText('Прочитано')]];
      filter.replaceChildren(...[['all', uiText('Все')], ...opts, ['archived', uiText('Архив')]].map(([k, t]) => new Option(t, k)));
      add.innerHTML = icon(notes ? 'compose' : 'plus');
      add.append(notes ? uiText('Новая заметка') : uiText('Читать позже'));
    }
    if (!unavailable) message();
    reset();
  }
  function position() {
    const vertical = app.dataset.layout === 'side';
    const side = vertical ? $('side').offsetWidth : 0;
    const float = !panel.hidden && (innerWidth - side < 700 || innerHeight < 380);
    app.classList.toggle('desk-open', !panel.hidden);
    app.classList.toggle('desk-float', float);
    if (floating !== float) { floating = float; ax.setOverlay('desk', float); }
    ax.layout();
  }
  function open() {
    if (ax.private || !panel.hidden || document.querySelector('dialog[open]')) return;
    ax.beforeOpen();
    panel.hidden = false;
    button.setAttribute('aria-expanded', 'true');
    position();
    unavailable = false;
    const start = ax.start();
    switchTo(start === lastStart ? view : start);
    lastStart = start;
    query.focus({ preventScroll: true });
  }
  function close() { beforeLeave(() => {}); }
  function beforeLeave(next) {
    if (panel.hidden) { next(); return; }
    leaveEditor(() => {
      panel.hidden = true;
      requestedNote=null;
      button.setAttribute('aria-expanded', 'false');
      position();
      watch(false);
      entries = [];
      rows.replaceChildren();
      if (button.offsetWidth) button.focus({ preventScroll: true });
      next();
    });
  }
  function toggle() { if (panel.hidden) open(); else close(); }
  function queue(tab) {
    if (ax.private || !web(tab?.url)) { ax.toast(uiText('Сначала откройте страницу')); return; }
    queued.add(send({ op: 'queue', tab: { id: tab.id, url: tab.url } }));
  }
  function refresh() {
    if (panel.hidden) return;
    const current = ax.activeTab()?.url || '';
    add.disabled = unavailable || (view === 'reading' && !web(current));
    if (source !== current) { source = current; if (draft) renderLink(); }
  }

  function renderLink() {
    const link = $('noteLink');
    // Сохраняем фокус и нажатие, если автосохранение закончилось между
    // нажатием и отпусканием мыши.
    const current = link.firstElementChild;
    const disabled = draft.url ? !draft.id || draft.dirty || !!pending || draft.conflict : !web(ax.activeTab()?.url);
    if (current && current.title === (draft.url || '')) {
      current.disabled = disabled;
      return;
    }
    link.replaceChildren();
    if (draft.url) {
      const go = node('button', 'desk-link', host(draft.url));
      go.title = draft.url;
      go.disabled = disabled;
      go.addEventListener('click', () => {
        if (!draft || draft.dirty || pending) return;
        send({ op: 'open', ...ref(draft) });
        if (floating) close();
      });
      link.append(go, control('x', uiText('Отвязать страницу'), () => { draft.url = null; changed(); renderLink(); }));
    } else {
      const attach = node('button', 'desk-link', uiText('Привязать текущую страницу'));
      attach.disabled = disabled;
      attach.addEventListener('click', () => {
        const url = ax.activeTab()?.url;
        if (web(url)) { draft.url = url; changed(); renderLink(); }
      });
      link.append(attach);
    }
  }
  function editor(item) {
    requestedNote = null;
    draft = { id: item?.id || '', version: item?.version || '', url: item?.url || null, dirty: false, conflict: false };
    list.hidden = true;
    edit.hidden = false;
    discard.hidden = true;
    message();
    title.value = item?.title || '';
    body.value = item?.body || '';
    $('deskTitle').textContent = uiText('Заметка');
    saved.textContent = item ? uiText('Сохранено') : uiText('Черновик');
    $('deskSave').textContent = uiText('Сохранить');
    renderLink();
    (item ? body : title).focus();
  }
  function unsaved(value) {
    // Только переходы между состояниями. Текст уходит отдельно при сохранении.
    if (!!draft.unsaved === value) return;
    draft.unsaved = value;
    send({ op: 'unsaved', value });
  }
  function changed() {
    unsaved(true);
    clearTimeout(auto);
    draft.dirty = true;
    if (draft.conflict) return;
    saved.textContent = uiText('Изменено');
    $('noteLink').querySelector('button').disabled = !!draft.url || !web(ax.activeTab()?.url);
    auto = setTimeout(save, 480);
  }
  function conflict() {
    clearTimeout(auto);
    draft.conflict = true;
    discard.hidden = false;
    afterSave = null;
    $('deskSave').textContent = uiText('Сохранить копию');
    saved.textContent = uiText('Конфликт');
    message(uiText('Запись изменена в другом окне или на другом устройстве. Ваш текст можно сохранить отдельной копией.'));
    renderLink();
  }
  function save() {
    clearTimeout(auto);
    if (!draft || !draft.dirty || pending || draft.conflict) return;
    if (!(title.value.trim() || body.value.trim())) {
      saved.textContent = uiText('Черновик');
      message(uiText('Введите заголовок или текст. Пустая заметка не заменит сохранённую.'));
      afterSave = null;
      return;
    }
    message();
    draft.dirty = false;
    discard.hidden = true;
    saved.textContent = uiText('Сохранение…');
    pending = send({ op: 'save', ...ref(draft), title: title.value, body: body.value, url: draft.url });
    renderLink();
  }
  // Перед уходом с экрана ждём подтверждения именно этой записи. Если за
  // время сохранения был ввод, следующая версия уходит уже с новым номером.
  function leaveEditor(next) {
    if (!draft) { next(); return; }
    const finish = () => {
      clearTimeout(auto);
      afterSave = null;
      unsaved(false);
      draft = null;
      title.value = body.value = '';
      $('noteLink').replaceChildren();
      edit.hidden = true;
      list.hidden = false;
      message();
      next();
    };
    if (pending) { afterSave = finish; return; }
    if (draft.dirty && (title.value.trim() || body.value.trim())) {
      if (draft.conflict) { conflict(); return; }
      afterSave = finish;
      save();
    } else finish();
  }
  function onList(items) {
    if (!watching || ax.private) return;
    unavailable = false;
    entries = items;
    if (requestedNote) {
      const match = entries.find(n=>n.id===requestedNote && n.body!==null);
      requestedNote=null;
      if (match) editor(match);
    }
    if (draft?.id && !pending && !entries.some((e) => e.id === draft.id && e.version === draft.version)) {
      if (draft.dirty) conflict();
      else {
        const latest = entries.find((e) => e.id === draft.id);
        if (latest) editor(latest);
        else leaveEditor(() => switchTo(view));
      }
    }
    render();
  }
  function onChange(m) {
    if (ax.private) return;
    const queueResult = queued.delete(m.request);
    const saving = !!pending && m.request === pending;
    if (saving) pending = null;
    if (m.error) {
      const text = ({
        limit: uiText('Слишком много записей или текста'),
        invalid: uiText('Проверьте текст и адрес страницы'),
        changed: uiText('Запись или страница уже изменилась'),
        storage: uiText('Не удалось прочитать или сохранить записи профиля'),
      })[m.error] || uiText('Не удалось сохранить');
      if (saving && draft) {
        draft.dirty = true;
        afterSave = null;
        if (m.error === 'changed') { conflict(); return; }
        discard.hidden = false;
        saved.textContent = uiText('Не сохранено');
        message(text);
      } else if (panel.hidden || queueResult) ax.toast(text);
      else {
        if (m.error === 'storage') { unavailable = true; add.disabled = true; }
        message(text);
      }
      return;
    }
    if (queueResult) ax.toast(uiText('Страница в списке чтения'));
    if (!watching || !m.entry) return;
    const item = m.entry;
    const i = entries.findIndex((e) => e.id === item.id);
    if (i < 0) entries.unshift(item);
    else entries[i] = item;
    if (saving && draft) {
      Object.assign(draft, ref(item));
      if (draft.dirty) { save(); return; }
      unsaved(false);
      saved.textContent = uiText('Сохранено');
      renderLink();
      if (afterSave) afterSave();
    } else if (draft?.id === item.id && !pending && item.version !== draft.version) {
      if (draft.dirty) conflict();
      else editor(item);
    }
    render();
  }
  function manualSave() {
    if (!draft) return;
    if (draft.conflict) {
      Object.assign(draft, { id: '', version: '', conflict: false, dirty: true });
      $('deskSave').textContent = uiText('Сохранить');
    }
    save();
  }
  $('deskNav').addEventListener('click', (e) => {
    const view = e.target.closest('[data-view]')?.dataset.view;
    if (view) leaveEditor(() => switchTo(view));
  });
  $('deskClose').addEventListener('click', close);
  $('deskBack').addEventListener('click', () => leaveEditor(reset));
  $('deskSave').addEventListener('click', manualSave);
  discard.addEventListener('click', () => {
    if (!draft || pending || discard.hidden) return;
    draft.dirty = false;
    leaveEditor(reset);
  });
  $('deskLibrary').addEventListener('click', () => beforeLeave(() => ax.library()));
  button.addEventListener('click', toggle);
  query.addEventListener('input', reset);
  filter.addEventListener('change', reset);
  more.addEventListener('click', () => { limit += pageSize; render(); });
  add.addEventListener('click', () => view === 'notes' ? editor() : queue(ax.activeTab()));
  for (const field of [title, body]) field.addEventListener('input', changed);
  edit.addEventListener('focusout', (e) => { if (!edit.contains(e.relatedTarget)) save(); });
  window.addEventListener('blur', save);
  window.addEventListener('pagehide', save);
  panel.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (draft) leaveEditor(reset);
      else if (query.value) { query.value = ''; reset(); }
      else close();
    } else if ((event.ctrlKey || event.metaKey) && event.code === 'KeyS' && draft) {
      event.preventDefault();
      event.stopPropagation();
      manualSave();
    }
  });
  window.addEventListener('resize', () => { if (!panel.hidden) position(); });
  new ResizeObserver(() => { if (!panel.hidden) position(); }).observe($('side'));
  function reveal(next) {
    if (ax.private) return;
    if (panel.hidden) open();
    if (!panel.hidden) leaveEditor(() => switchTo(next));
  }
  return { toggle, close, beforeLeave, queue, refresh, onChange, onList, reveal, isOpen: () => !panel.hidden,
    openNote(id) {
      if(ax.private) return;
      if(panel.hidden)open();
      if(!panel.hidden)leaveEditor(()=>{
        switchTo('notes');
        const match=entries.find(n=>n.id===id && n.body!==null);
        if(match)editor(match);
        else {requestedNote=id;send({op:'watch',open:true});}
      });
    },
    bookmarks(items) {
      bookmarks = items;
      if (view === 'bookmarks') render();
    },
  };
}
