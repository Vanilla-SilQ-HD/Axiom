'use strict';

// Общее окно для поиска по профилю, сессий, коллекций и дубликатов.
// В разметку попадают только собственные значки. Имена и адреса — текст.
function createTabLibrary({ send, setOverlay, toast, incognito, tabNames }) {
  const $ = (s) => document.querySelector(s);
  const dialog = $('#libraryDialog');
  const nav = $('#libraryNav');
  const tools = $('#libraryTools');
  const search = $('#librarySearch');
  const query = $('#libraryQuery');
  const rows = $('#libraryRows');
  const foot = $('#libraryFoot');
  const notice = $('#libraryMessage');
  const cards = $('#favoriteSessions');
  const text = uiText;
  const tabCount = (n) => n + ' ' + uiPlural(n, 'вкладка', 'вкладки', 'вкладок');
  const siteCount = (n) => n + ' ' + uiPlural(n, 'сайт', 'сайта', 'сайтов');
  const summary = (s) => tabCount(s.tabs) + ' · ' + s.windows + ' ' + uiPlural(s.windows, 'окно', 'окна', 'окон');
  const tabRef = (t) => ({ id: t.id, url: t.url });
  const errors = {
    already_open: text('Все выбранные страницы уже открыты.'),
    archive: text('История сессий недоступна. Проверьте файл session-history.json в профиле.'),
    backup: text('Не удалось прочитать копию. Выберите файл Silqo в формате JSON до 32 МБ.'),
    save_copy: text('Копия не записана. Выберите новое имя файла с расширением .json и проверьте доступ к папке.'),
    partial: text('Не все разделы удалось сохранить. Проверьте свободное место и повторите импорт.'),
    storage: text('Не удалось прочитать или сохранить библиотеку. Проверьте файл tab-library.json в профиле.'),
    name: text('Введите название от 1 до 64 символов.'),
    exists: text('Такое название или адрес уже есть.'),
    empty: text('Откройте веб-страницу, чтобы сохранить сессию.'),
    limit: text('Достигнут лимит библиотеки. В одной сессии может быть до 500 вкладок и 32 окон.'),
    changed: text('Список изменился. Проверьте обновлённые данные и повторите действие.'),
  };
  let tabs = [];
  const hiddenTitles = new Map();
  let sessions = [];
  let collections = [];
  let revision = null;
  let unreadable = false;
  let section = 'tabs';
  let detail = null;
  let pending = null;
  let cursor = 0;
  let pageSize = 60;
  let opened = false;


  function el(tag, cls, label) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (label != null) node.textContent = label;
    return node;
  }

  function glyph(name, cls = '') {
    const node = el('span', cls);
    node.innerHTML = icon(name);
    return node;
  }

  function button(label, fn, cls = 'btn', symbol) {
    const b = el('button', cls, label);
    b.type = 'button';
    if (symbol) b.prepend(glyph(symbol));
    b.onclick = fn;
    return b;
  }

  function tool(symbol, label, fn) {
    const b = button('', fn, 'ib', symbol);
    b.title = label;
    b.setAttribute('aria-label', label);
    return b;
  }

  function message(value = '', error = false) {
    notice.hidden = !value;
    notice.textContent = value;
    notice.classList.toggle('error', error);
  }

  function command(action) {
    if (!incognito) send({ cmd: 'library', action });
  }

  function submit(action, done) {
    if (pending) return;
    pending = done;
    dialog.setAttribute('aria-busy', 'true');
    message();
    command(action);
  }

  function edit(change, done, rev = revision) {
    if (rev != null) submit({ op: 'edit', revision: rev, change }, done);
  }

  function result(error) {
    if (incognito) return;
    const done = pending;
    pending = null;
    dialog.removeAttribute('aria-busy');
    if (!dialog.open) {
      if (error) toast(errors[error] || errors.storage);
      return;
    }
    if (error) {
      if (error === 'storage' && revision == null) {
        unreadable = true;
        render();
      }
      if (error === 'changed') show(section);
      message(errors[error] || errors.storage, true);
    } else if (done) done();
  }

  function close() {
    if (!opened) return;
    opened = false;
    command({ op: 'watch', open: false });
    if (dialog.open) dialog.close();
    setOverlay('library', false);
    tabs = [];
    hiddenTitles.clear();
    sessions = [];
    collections = [];
    recovery.clear();
    detail = null;
    revision = null;
    query.value = '';
    rows.replaceChildren();
    tools.replaceChildren();
    foot.replaceChildren();
    unreadable = false;
    message();
  }

  function open(page = 'tabs', source = null) {
    if (incognito || dialog.open || pending || document.querySelector('dialog[open]')) return;
    opened = true;
    setOverlay('library', true);
    dialog.showModal();
    show(page, source ? { kind: 'choose', source } : null);
    command({ op: 'watch', open: true });
  }

  function navigate(action) {
    close();
    command(action);
  }

  function show(next, sub = null) {
    if (detail?.kind === 'importBackup' && sub !== detail) recovery.discard();
    section = next;
    detail = sub;
    $('#libraryBackup').setAttribute('aria-pressed', String(section === 'backup'));
    pageSize = 60;
    cursor = 0;
    query.value = '';
    message();
    for (const b of nav.children) b.setAttribute('aria-pressed', String(b.dataset.section === section));
    nav.hidden = !!detail;
    render();
    rows.scrollTop = 0;
    if (!search.hidden) query.focus();
    else (rows.querySelector('input[type=text]') || tools.querySelector('button') || $('#libraryClose')).focus();
  }

  function back() {
    if (pending) return;
    if (detail) show(section, detail.parent || null);
    else close();
  }

  function heading(title, action) {
    tools.hidden = false;
    if (detail) tools.append(tool('back', text('Назад'), back));
    const label = el('h3', '', title);
    label.title = title;
    tools.append(label);
    if (action) tools.append(action);
  }

  function empty(symbol, title, note = '') {
    const wrap = el('div', 'lib-empty');
    wrap.append(glyph(symbol, 'lib-empty-mark'), el('strong', '', title));
    if (note) wrap.append(el('span', '', note));
    rows.append(wrap);
  }

  function caption(title, sub) {
    const block = el('span', 'lib-copy');
    const main = el('b', '', title);
    main.dir = 'auto';
    block.append(main);
    if (sub) block.append(el('small', '', sub));
    return block;
  }

  function row(mark, title, sub, fn, tip = '') {
    const item = el('div', 'lib-row');
    const main = button('', fn, 'lib-main');
    main.append(mark, caption(title, sub));
    main.title = tip || [title, sub].filter(Boolean).join('\n');
    item.append(main);
    rows.append(item);
    return item;
  }

  function webMark(t) {
    if (!t.url?.startsWith('http')) return glyph('globe', 'lib-icon');
    let host = '';
    try { host = new URL(t.url).hostname.replace(/^www\./, ''); } catch { /* адрес сменился */ }
    if (!host) return glyph('globe', 'lib-icon');
    // Только буква домена. Открытие библиотеки не отправляет запросов сайтам.
    const mark = el('span', 'lib-icon lib-domain', host[0].toUpperCase());
    mark.setAttribute('aria-hidden', 'true');
    mark.dataset.tint = String(host.charCodeAt(0) % 5);
    return mark;
  }

  const titleOf = (t) => tabNames[t.url] || t.title || t.url || text('Новая вкладка');
  const spaceOf = (t) => !t.space || t.space === 'Основное' ? text('Основное') : t.space;
  function locationOf(t) {
    return [text('Окно') + ' ' + t.window, spaceOf(t), t.group == null ? '' : t.group || text('Группа')].filter(Boolean).join(' · ');
  }

  function actionBar(note, action) {
    foot.hidden = false;
    foot.append(el('span', '', note));
    if (action) foot.append(action);
  }

  function tabRow(t, pick) {
    const hint = locationOf(t);
    const item = row(webMark(t), titleOf(t), t.web ? t.url.replace(/^https?:\/\//, '') : hint,
      () => pick ? pick(t) : navigate({ op: 'focus', id: t.id }), [titleOf(t), t.url, hint].join('\n'));
    item.dataset.tab = t.id;
    if (t.web) {
      const where = el('span', 'lib-where', hint);
      where.title = hint;
      item.append(where);
    }
    if (t.pinned) item.append(glyph('pin', 'lib-pin'));
    if (t.active && t.here) item.append(el('span', 'lib-chip', text('Текущая')));
    if (!pick && t.web && revision != null) {
      item.append(tool('folder', text('Добавить в коллекцию'), () => show('collections', { kind: 'choose', source: t })));
    }
  }

  function highlight(scroll) {
    const items = rows.querySelectorAll('.lib-row');
    cursor = Math.max(0, Math.min(cursor, items.length - 1));
    for (let i = 0; i < items.length; i++) items[i].classList.toggle('selected', i === cursor);
    if (scroll) items[cursor]?.scrollIntoView({ block: 'nearest' });
  }

  function titleFilter() {
    const words = query.value.toLowerCase().trim().split(/\s+/);
    const includeInternal = query.value.includes(':');
    if (!words[0]) return () => true;
    return (t) => {
      // «Silqo» в обычном запросе не должно находить все служебные страницы.
      const address = t.web || includeInternal ? t.url : '';
      const key = [titleOf(t), address, locationOf(t)].join(' ').toLowerCase();
      return words.every((word) => key.includes(word));
    };
  }

  function tabList(target) {
    search.hidden = false;
    const matchesQuery = titleFilter();
    const taken = new Set(target?.links.map((l) => l.url));
    const matches = tabs.filter((t) => (!target || (t.web && !taken.has(t.url))) && matchesQuery(t))
      .sort((a, b) => Number(b.here) - Number(a.here));
    const pick = target && ((t) => edit({ kind: 'add_site', id: target.id, tab: tabRef(t) },
      () => show('collections', { kind: 'collection', id: target.id })));
    for (const t of matches.slice(0, pageSize)) tabRow(t, pick);
    if (!matches.length) empty('search', target && !query.value ? text('Нет новых страниц для добавления') : text('Вкладки не найдены'));
    if (matches.length > pageSize) rows.append(button(text('Показать ещё'), () => {
      pageSize += 60;
      render();
    }, 'btn ghost lib-more'));
    const hint = target ? text('↑ ↓  Выбор    Enter  Добавить') : text('↑ ↓  Выбор    Enter  Открыть');
    actionBar(tabCount(matches.length), el('small', 'lib-keys', hint));
    highlight(false);
  }

  query.oninput = () => {
    cursor = 0;
    pageSize = 60;
    render();
    rows.scrollTop = 0;
  };
  query.onkeydown = (e) => {
    if (e.isComposing) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      rows.querySelector('.selected .lib-main')?.click();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      cursor += e.key === 'ArrowDown' ? 1 : -1;
      if (cursor >= pageSize && rows.querySelector('.lib-more')) {
        pageSize += 60;
        render();
      }
      highlight(true);
    }
  };

  function manage(item, entry) {
    item.append(tool('pen', text('Переименовать'), () => show(section, { kind: 'rename', entry })));
    item.append(tool('trash', text('Удалить'), () => remove(entry)));
  }

  function sessionList() {
    heading(text('Сохранённые сессии'), button(text('Сохранить сессию'), () => show(section, { kind: 'save' }), 'btn primary', 'plus'));
    if (!sessions.length) empty('windows', text('Здесь будут ваши сессии'),
      text('Сохраните вкладки одного или всех окон. Группы, пространства и закрепления останутся на своих местах.'));
    for (const s of sessions) {
      const date = new Date(s.created * 1000).toLocaleDateString(uiLocale, { day: 'numeric', month: 'short', year: 'numeric' });
      const item = row(glyph('windows', 'lib-icon'), s.name, summary(s) + ' · ' + date,
        () => navigate({ op: 'open', id: s.id }), text('Открыть в новых окнах') + ' · ' + s.name);
      const star = tool('star', s.favorite ? text('Убрать из избранного') : text('Показать на новой вкладке'), () => {
        edit({ kind: 'favorite', id: s.id, value: !s.favorite }, () => {
          render();
          rows.querySelector('[data-favorite="' + s.id + '"]')?.focus();
        });
      });
      star.dataset.favorite = s.id;
      star.setAttribute('aria-pressed', String(s.favorite));
      recovery.sessionTools(item, s);
      item.append(star);
      manage(item, s);
    }
    if (sessions.length) actionBar(text('Сессии открываются в новых окнах. Избранные появятся на новой вкладке.'));
  }

  function nameForm() {
    const { kind, entry, source } = detail;
    const save = kind === 'save';
    const create = kind === 'create';
    const rev = revision;
    heading(save ? text('Сохранить сессию') : create ? text('Новая коллекция') : text('Переименовать'));
    const form = el('form', 'lib-form');
    const label = el('label', '', text('Название'));
    const input = el('input');
    input.type = 'text';
    input.autocomplete = 'off';
    input.required = true;
    input.maxLength = 64;
    input.placeholder = section === 'sessions' ? text('Например, Работа') : text('Например, Почитать на выходных');
    input.value = entry?.name || '';
    input.oninput = () => message();
    label.append(input);
    form.append(label);
    const scope = el('select');
    const favorite = el('input');
    if (save) {
      const all = tabs.filter((t) => t.web);
      const current = all.filter((t) => t.here);
      const label = el('label', '', text('Какие вкладки сохранить'));
      scope.append(new Option(text('Текущее окно') + ' · ' + tabCount(current.length), 'here'),
        new Option(text('Все обычные окна') + ' · ' + tabCount(all.length), 'all'));
      scope.options[0].disabled = !current.length;
      scope.value = current.length ? 'here' : 'all';
      label.append(scope);
      const check = el('label', 'lib-check', text('Показать на новой вкладке'));
      favorite.type = 'checkbox';
      check.prepend(favorite);
      form.append(label, check, el('p', 'lib-note', text('Сохраняются только веб-страницы. Окна инкогнито, локальные файлы и служебные страницы пропускаются.')));
      if (!all.length) message(errors.empty, true);
    }
    if (source) form.append(caption(titleOf(source), source.url));
    const actions = el('div', 'lib-actions');
    const ok = button(create ? text('Создать') : text('Сохранить'), null, 'btn primary');
    ok.type = 'submit';
    ok.disabled = save && !tabs.some((t) => t.web);
    actions.append(button(text('Отмена'), back, 'btn ghost'), ok);
    form.append(actions);
    form.onsubmit = (e) => {
      e.preventDefault();
      const name = input.value.trim();
      if (!name || name.length > 64) { message(errors.name, true); input.focus(); return; }
      const change = save ? { kind: 'save_session', name, all: scope.value === 'all', favorite: favorite.checked }
        : create ? { kind: 'create_collection', name, tab: source ? tabRef(source) : null }
          : { kind: 'rename', id: entry.id, name };
      edit(change, () => {
        if (create) show('collections', { kind: 'collection', id: collections[0].id });
        else show(section);
        if (source) message(text('Страница добавлена в коллекцию.'));
      }, rev);
    };
    rows.append(form);
    if (entry) input.select();
  }

  function collectionList(source) {
    const add = button(text('Новая коллекция'), () => show(section, { kind: 'create', source, parent: detail }), 'btn primary', 'plus');
    heading(source ? text('Добавить в коллекцию') : text('Мои коллекции'), add);
    if (source) {
      const item = el('div', 'lib-source');
      item.append(webMark(source), caption(titleOf(source), source.url));
      rows.append(item);
    }
    if (!collections.length) empty('folder', text('Соберите сайты по темам'),
      source ? text('Создайте коллекцию, чтобы добавить эту страницу.') : text('Добавляйте веб-страницы из поиска или через меню вкладки.'));
    for (const c of collections) {
      const exists = source && c.links.some((l) => l.url === source.url);
      const dest = { kind: 'collection', id: c.id };
      const item = row(glyph('folder', 'lib-icon'), c.name, siteCount(c.links.length), () => {
        if (!source) return show(section, dest);
        edit({ kind: 'add_site', id: c.id, tab: tabRef(source) }, () => {
          show(section, dest);
          message(text('Страница добавлена в коллекцию.'));
        });
      });
      if (!source) manage(item, c);
      else if (exists) {
        item.querySelector('button').disabled = true;
        item.append(el('span', 'lib-chip', text('Уже добавлено')));
      } else item.append(glyph('plus', 'lib-pin'));
    }
  }

  function collection(c) {
    const add = button(text('Добавить вкладку'), () => show(section, { kind: 'pick', id: c.id, parent: detail }), 'btn primary', 'plus');
    heading(c.name, add);
    if (!c.links.length) empty('folder', text('В коллекции пока нет сайтов'), text('Выберите вкладку из любого окна этого профиля.'));
    for (const l of c.links) {
      const item = row(webMark(l), l.title || l.url, l.url, () => navigate({ op: 'open', id: l.id }));
      item.append(tool('trash', text('Убрать из коллекции'), () => remove(l)));
    }
    if (c.links.length) actionBar(siteCount(c.links.length) + ' · ' + text('Ссылки открываются в новой вкладке.'));
  }

  function confirm(title, note, label, action) {
    heading(title);
    const content = el('div', 'lib-confirm');
    content.append(el('p', 'lib-note', note));
    rows.append(content);
    const actions = el('div', 'lib-actions');
    actions.append(button(text('Отмена'), back, 'btn ghost'), button(label, action, 'btn lib-danger'));
    actionBar('', actions);
    return content;
  }

  function remove(entry) {
    show(section, { kind: 'remove', entry, parent: detail, rev: revision });
  }

  function confirmRemove() {
    const { entry, parent, rev } = detail;
    const title = entry.url ? text('Убрать страницу из коллекции?')
      : entry.links ? text('Удалить коллекцию со всеми ссылками?') : text('Удалить сохранённую сессию?');
    const content = confirm(title, text('Открытые вкладки останутся на месте.'), text('Удалить'), () => {
      edit({ kind: 'remove', id: entry.id, confirmed: true }, () => show(section, parent), rev);
    });
    content.append(caption(entry.name || entry.title || entry.url,
      entry.url || (entry.links ? siteCount(entry.links.length) : summary(entry))));
  }

  function favorites(list) {
    if (incognito) return;
    cards.hidden = !list.length;
    cards.replaceChildren();
    if (!list.length) return;
    const head = el('div', 'lib-fav-head');
    const all = button(text('Все сессии'), () => open('sessions'), 'lib-all');
    all.append(glyph('fwd'));
    head.append(el('b', '', text('Избранные сессии')), all);
    const grid = el('div', 'lib-cards');
    if (list.length > 3) {
      const more = button('', () => toggle(more.getAttribute('aria-expanded') !== 'true'), 'lib-all');
      function toggle(expanded) {
        more.setAttribute('aria-expanded', String(expanded));
        more.textContent = expanded ? text('Показать меньше') : text('Показать ещё') + ' (' + (list.length - 3) + ')';
        grid.classList.toggle('compact', !expanded);
      }
      toggle(false);
      head.insertBefore(more, all);
    }
    for (const s of list) {
      const b = button('', () => navigate({ op: 'open', id: s.id }), 'lib-card');
      b.title = s.name + ' · ' + text('Открыть в новых окнах');
      b.append(glyph('windows', 'lib-icon'), caption(s.name, summary(s)));
      grid.append(b);
    }
    cards.append(head, grid);
  }

  function duplicates() {
    const groups = new Map();
    for (const t of tabs) {
      if (!t.web) continue;
      if (!groups.has(t.url)) groups.set(t.url, []);
      groups.get(t.url).push(t);
    }
    const matches = [...groups.values()].filter((group) => group.length > 1);
    heading(text('Одинаковые адреса'));
    if (!matches.length) empty('copy', text('Дубликатов нет'), text('Сравниваем полные адреса веб-страниц во всех обычных окнах этого профиля.'));
    for (const group of matches) {
      const t = group[0];
      const item = row(webMark(t), titleOf(t), t.url, () => show(section, { kind: 'select', group }));
      item.dataset.tab = t.id;
      item.append(el('span', 'lib-chip', tabCount(group.length)), glyph('fwd', 'lib-pin'));
    }
    if (matches.length) actionBar(text('Выберите адрес, чтобы проверить вкладки перед закрытием.'));
  }

  function selectDuplicates() {
    const { group } = detail;
    heading(text('Какие вкладки закрыть?'));
    rows.append(el('p', 'lib-url', group[0].url));
    const first = group.find((t) => t.protected) || group[0];
    const chosen = detail.chosen ??= new Set(group.filter((t) => t !== first && !t.protected).map((t) => t.id));
    const review = button(text('Проверить выбор'), () => {
      const keep = group.find((t) => !chosen.has(t.id));
      if (!keep || !chosen.size || chosen.size > 500) return;
      show(section, { kind: 'confirm', parent: detail, keep, picked: group.filter((t) => chosen.has(t.id)) });
    }, 'btn primary');
    function update() {
      review.disabled = !chosen.size || chosen.size === group.length || chosen.size > 500;
      if (chosen.size === group.length) message(text('Оставьте хотя бы одну вкладку.'), true);
      else if (chosen.size > 500) message(text('Выберите не более 500 вкладок за раз.'), true);
      else message();
    }
    for (const t of group) {
      const label = el('label', 'lib-row lib-pick');
      const check = el('input');
      check.type = 'checkbox';
      check.checked = chosen.has(t.id);
      check.disabled = t.protected;
      check.onchange = () => {
        if (check.checked) chosen.add(t.id);
        else chosen.delete(t.id);
        update();
      };
      label.append(check, caption(titleOf(t), locationOf(t)));
      if (t.protected) label.append(el('span', 'lib-chip', text('Защищена')));
      rows.append(label);
    }
    actionBar(text('Активные, закреплённые и занятые вкладки защищены. Сохраните изменения на остальных страницах.'), review);
    update();
  }

  function confirmDuplicates() {
    const { keep, picked } = detail;
    const label = text('Закрыть выбранные') + ' (' + picked.length + ')';
    const content = confirm(text('Закрыть выбранные вкладки?'), text('Останется открытой') + ' · ' + locationOf(keep), label, () => {
      submit({ op: 'close_duplicates', keep: tabRef(keep), ids: picked.map((t) => t.id), confirmed: true }, () => {
        show('duplicates');
        message(text('Закрыто вкладок') + ' · ' + picked.length);
      });
    });
    content.append(el('p', 'lib-url', keep.url));
    for (const t of picked) content.append(caption(titleOf(t), locationOf(t)));
  }

  function render() {
    if (!dialog.open || pending) return;
    const top = rows.scrollTop;
    tools.replaceChildren();
    rows.replaceChildren();
    foot.replaceChildren();
    search.hidden = tools.hidden = foot.hidden = true;
    if (recovery.renderSection()) { rows.scrollTop = top; return; }
    if (section === 'tabs') tabList();
    else if (detail?.kind === 'select') selectDuplicates();
    else if (detail?.kind === 'confirm') confirmDuplicates();
    else if (section === 'duplicates') duplicates();
    else if (unreadable) {
      empty('library', text('Библиотека недоступна'), errors.storage);
      actionBar('', button(text('Повторить'), () => {
        unreadable = false;
        message();
        render();
        command({ op: 'watch', open: true });
      }));
    } else if (revision == null) empty('library', text('Загрузка библиотеки…'));
    else if (detail?.kind === 'remove') confirmRemove();
    else if (['save', 'create', 'rename'].includes(detail?.kind)) nameForm();
    else if (section === 'sessions') sessionList();
    else if (detail?.kind === 'collection' || detail?.kind === 'pick') {
      const c = collections.find((entry) => entry.id === detail.id);
      if (!c) return show('collections');
      if (detail.kind === 'pick') {
        heading(c.name);
        tabList(c);
      } else collection(c);
    } else collectionList(detail?.source);
    rows.scrollTop = top;
  }

  // В свёрнутом окне достаточно последнего заголовка каждой вкладки.
  // После возврата сохраняем фокус на строке, если список не изменился.
  activity.watch(visible => {
    if (!visible || !hiddenTitles.size) return;
    for (const [id, title] of hiddenTitles) updateTitle(id, title);
    hiddenTitles.clear();
  });

  function updateTitle(id, title) {
    if (!dialog.open || incognito) return;
    if (!activity.visible()) {
      hiddenTitles.set(id, title);
      return;
    }
    const tab = tabs.find(t => t.id === id);
    if (!tab || tab.title === title) return;
    const list = section === 'tabs' || detail?.kind === 'pick';
    const match = list && query.value.trim() ? titleFilter() : null;
    const before = match?.(tab);
    tab.title = title;
    if (pending || (!list && (section !== 'duplicates' || detail))) return;
    // Обновляем результаты поиска целиком только при смене состава списка.
    if (before !== match?.(tab)) { render(); return; }
    const main = rows.querySelector(`.lib-row[data-tab="${id}"] .lib-main`);
    if (!main) return;
    main.querySelector('.lib-copy b').textContent = titleOf(tab);
    main.title = [titleOf(tab), tab.url, list && locationOf(tab)].filter(Boolean).join('\n');
  }

  function updateTabs(next, recent) {
    if (!dialog.open || incognito) return;
    hiddenTitles.clear();
    const previous = tabs;
    tabs = next;
    recovery.recent(recent || []);
    if (section !== 'tabs' && detail?.kind !== 'pick' && (section !== 'duplicates' || detail)) return;
    if (JSON.stringify(previous) !== JSON.stringify(next)) render();
  }

  function list(data) {
    if (!dialog.open || incognito) return;
    revision = data.revision;
    unreadable = false;
    sessions = data.sessions;
    collections = data.collections;
    recovery.active(data.auto_session);
    if (!['save', 'create', 'rename', 'remove', 'select', 'confirm', 'inspect', 'work', 'historyPolicy', 'exportBackup', 'importBackup', 'backupResult'].includes(detail?.kind)) render();
  }

  const recovery = createLibraryRecovery({
    rows, tools, query, search, foot, el, glyph, button, tool, message, submit, edit, close, show, heading, empty,
    caption, row, webMark, titleOf, actionBar, highlight, tabCount, summary, back, render, command,
    state: () => ({ tabs, revision, sessions, section, detail, open: dialog.open && !incognito }),
  });
  $('#libraryBackup').onclick = () => { if (!pending) show('backup'); };
  $('#libraryClose').onclick = close;
  nav.onclick = (e) => {
    const next = e.target.closest('button')?.dataset.section;
    if (next && !pending) show(next);
  };
  dialog.addEventListener('cancel', (e) => { e.preventDefault(); back(); });
  dialog.addEventListener('close', () => { if (!dialog.open) close(); });
  dialog.addEventListener('click', (e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) close();
  });
  return { open, recovery, collect: (t) => open('collections', t), isOpen: () => dialog.open, tabs: updateTabs, title: updateTitle, list, result, favorites };
}
