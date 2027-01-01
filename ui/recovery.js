'use strict';

// Экраны восстановления используют общую навигацию и фокус библиотеки.
function createLibraryRecovery(ctx) {
  const { rows, tools, query, search, foot, el, glyph, button, tool, message, submit, edit, close, show,
    heading, empty, caption, row, webMark, titleOf, actionBar, highlight, tabCount, summary, back,
    render, command, state } = ctx;
  const text = uiText;
  const searchLabel = query.placeholder;
  const date = (time) => new Date(time * 1000).toLocaleString(uiLocale, {
    day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit',
  });
  const note = (label) => el('p', 'lib-note', text(label));
  let recent = [], archive = null, preview = null, transfer = null, active = null;
  let refreshSelected;
  let lookingFor = '', timer;
  const found = new Map();
  function resetSearch() {
    clearTimeout(timer);
    lookingFor = '';
    found.clear();
  }

  function checkbox(title, checked, onChange, cls = 'lib-check') {
    const label = el('label', cls);
    const input = el('input');
    input.type = 'checkbox';
    input.checked = checked;
    input.onchange = () => onChange(input.checked);
    label.append(input, title);
    return { label, input };
  }

  function field(form, title, values, selected) {
    const label = el('label', '', text(title));
    const input = el('select');
    for (const [value, name] of values) input.append(new Option(name, value));
    input.value = String(selected);
    label.append(input);
    form.append(label);
    return input;
  }

  function openPreview(source, title) {
    preview = null;
    submit({ op: 'inspect', source }, () => {
      if (!preview) return;
      show(state().section, { kind: 'inspect', title, ...preview });
      preview = null;
    });
  }

  function sessionTools(item, saved) {
    const { revision } = state();
    const source = { kind: 'saved', revision, id: saved.id };
    const inspect = tool('eye', text('Выбрать вкладки'), () => openPreview(source, saved.name));
    const update = tool('reload', text('Обновить сессию'), () => show('sessions', { kind: 'work', saved, revision }));
    inspect.dataset.inspect = saved.id;
    update.dataset.update = saved.id;
    if (active === saved.id) {
      update.classList.add('lib-active');
      update.title = text('Автообновление включено');
      item.querySelector('small').prepend(text('Авто') + ' · ');
    }
    item.append(inspect, update);
  }

  function work({ saved, revision }) {
    heading(saved.name);
    const { tabs, sessions } = state();
    const form = el('div', 'lib-form lib-work');
    const all = tabs.filter(t => t.web).length;
    const here = tabs.filter(t => t.web && t.here).length;
    const scope = field(form, 'Обновить сессию', [
      ['here', text('Текущее окно') + ' · ' + tabCount(here)],
      ['all', text('Все обычные окна') + ' · ' + tabCount(all)],
    ], active === saved.id || !here ? 'all' : 'here');
    scope.options[0].disabled = !here || active === saved.id;
    scope.options[1].disabled = !all;
    const apply = (change) => edit({ ...change, id: saved.id, confirmed: true }, () => {
      show('sessions');
      message(text('Изменения сохранены.'));
    }, revision);
    const replace = button(text('Обновить сейчас'), () => apply({ kind: 'replace', all: scope.value === 'all' }), 'btn primary');
    replace.disabled = !all;
    const summaryLine = caption(summary(saved), text('Текущая версия останется для отката.'));
    const replaceRow = el('div', 'lib-option');
    replaceRow.append(summaryLine, replace);
    form.append(replaceRow);
    const auto = el('div', 'lib-option');
    const on = active === saved.id;
    const current = sessions.find(s => s.id === active);
    const explanation = el('div', 'lib-description');
    explanation.append(el('b', '', text('Автообновление')), note('Все обычные окна профиля каждые 5 минут и при выходе. Пустая сессия не заменяет сохранённую.'));
    if (!on && current) explanation.append(el('small', '', text('Заменит автозапись сессии') + ' «' + current.name + '»'));
    auto.append(explanation, button(on ? text('Выключить') : text('Включить'),
      () => apply({ kind: 'auto_update', enabled: !on }), 'btn'));
    form.append(auto);
    if (saved.previous != null) {
      const undo = el('div', 'lib-option');
      const info = el('div', 'lib-description');
      info.append(el('b', '', text('Предыдущая версия')), el('small', '', date(saved.previous)));
      if (on) info.append(note('Откат выключит автообновление.'));
      undo.append(info, button(text('Откатить'), () => apply({ kind: 'rollback' }), 'btn', 'undo'));
      form.append(undo);
    }
    rows.append(form);
  }

  function recentList() {
    search.hidden = false;
    const term = query.value.trim().slice(0, 256);
    if (term !== lookingFor) {
      resetSearch();
      if (term && recent.some(item => item.window && item.tabs > 1)) {
        lookingFor = term;
        timer = setTimeout(() => command({ op: 'find_windows', query: term }), 95);
      }
    }
    const words = term.toLowerCase().split(/\s+/);
    const matches = recent.map(item => (item.window && found.get(item.id)) || item).filter(item => {
      const title = [item.title, item.url, item.window ? text('Окно') : ''].join(' ').toLowerCase();
      return words.every(w => title.includes(w));
    });
    if (!matches.length) empty('undo', recent.length ? text('Вкладки не найдены') : text('Закрытых страниц пока нет'),
      text('Здесь появятся обычные вкладки и окна, закрытые после запуска Silqo.'));
    for (const item of matches) {
      const title = item.window ? text('Окно') + ' · ' + tabCount(item.tabs) + ' · ' + titleOf(item) : titleOf(item);
      const mark = item.window ? glyph('windows', 'lib-icon') : webMark(item);
      const open = item.window ? () => openPreview({ kind: 'window', id: item.id }, title)
        : () => submit({ op: 'reopen', id: item.id }, close);
      const line = row(mark, title, item.url, open);
      line.append(el('small', 'lib-time', date(item.closed_at)), glyph(item.window ? 'fwd' : 'undo', 'lib-pin'));
    }
    actionBar(text('До 25 вкладок и 10 окон за этот запуск.'), el('small', 'lib-keys', text('↑ ↓  Выбор    Enter  Открыть')));
    highlight(false);
  }

  function historyList() {
    if (!archive) return empty('clock', text('Загрузка библиотеки…'));
    if (!archive.policy) return empty('clock', text('История сессий недоступна'));
    const policy = archive.policy;
    const configure = () => show('archive', { kind: 'historyPolicy', policy });
    heading(text('История сессий'), button(text('Настроить'), configure, 'btn', 'sliders'));
    if (!archive.points.length) {
      empty('clock', text(policy.enabled ? 'Ожидание веб-страниц' : 'Сохраняйте состояние окон'),
        text('Откройте весь снимок или только нужные вкладки. Снимки хранятся на этом устройстве.'));
    }
    for (const p of archive.points) {
      const title = date(p.created);
      const line = row(glyph('clock', 'lib-icon'), title, summary(p), () => openPreview({ kind: 'point', id: p.id }, title));
      line.append(el('span', 'lib-chip', text(p.exit ? 'При выходе' : 'Снимок')), glyph('fwd', 'lib-pin'));
    }
    actionBar(policy.enabled ? text('Интервал') + ' · ' + policy.minutes + ' ' + text('мин') + '   /   ' +
      text('Хранение') + ' · ' + policy.days + ' ' + text('дн.') : text('Автоматические снимки выключены.'),
      !policy.enabled && button(text('Включить'), () => show('archive', { kind: 'historyPolicy', policy: { ...policy, enabled: true } }), 'btn primary'));
  }

  function historyPolicy({ policy }) {
    heading(text('Настройка снимков'));
    const form = el('div', 'lib-form');
    const on = checkbox(text('Сохранять по расписанию и при выходе'), policy.enabled, checked => { period.disabled = !checked; });
    form.append(on.label);
    const period = field(form, 'Интервал', [5, 15, 30, 60].map(n => [n, n + ' ' + text('мин')]), policy.minutes);
    period.disabled = !policy.enabled;
    const days = field(form, 'Хранение', [1, 3, 7, 14, 30].map(n => [n, n + ' ' + uiPlural(n, 'день', 'дня', 'дней')]), policy.days);
    form.append(note('Только обычные веб-страницы. До 240 снимков или 16 МБ. Старые снимки истекают и при выключенной записи.'));
    form.append(note('При сокращении срока более старые снимки станут недоступны.'));
    const save = button(text('Сохранить'), () => submit({
      op: 'configure_history', policy: { enabled: on.input.checked, minutes: +period.value, days: +days.value },
    }, () => show('archive')), 'btn primary');
    rows.append(form);
    actionBar('', save);
  }

  function inspect({ session, source, title }) {
    heading(title);
    const groups = new Map((session.groups || []).map(g => [g.id, g.name || text('Группа')]));
    const all = session.tabs.map((_, i) => i);
    const selected = new Set(all);
    const controls = [];
    let opened = new Set();
    function selectable(index) {
      return !skip.input.checked || !opened.has(session.tabs[index].url);
    }
    const indices = () => [...selected].filter(selectable);
    const skip = checkbox(text('Пропустить открытые'), false, refresh);
    const restore = button('', () => submit({ op: 'restore', source, indices: indices(), skip_open: skip.input.checked }, close), 'btn primary');
    function bulk(title, list, cls) {
      const field = checkbox(title, true, checked => {
        for (const i of list) {
          if (selectable(i)) {
            if (checked) selected.add(i);
            else selected.delete(i);
          }
        }
        refresh();
      }, cls);
      controls.push({ list, ...field });
      return field.label;
    }
    function refresh() {
      opened = new Set(state().tabs.filter(t => t.web).map(t => t.url));
      for (const { list, input } of controls) {
        const available = list.filter(selectable);
        const count = available.filter(i => selected.has(i)).length;
        input.checked = count > 0 && count === available.length;
        input.indeterminate = count > 0 && count !== available.length;
        input.disabled = !available.length;
      }
      const n = indices().length;
      restore.disabled = !n;
      restore.textContent = text('Открыть') + ' (' + n + ')';
    }
    refreshSelected = refresh;
    tools.append(bulk(text('Все'), all, 'lib-check lib-all-tabs'));
    let start = 0;
    for (const [w, win] of session.windows.entries()) {
      const subset = all.slice(start, start + win.tabs);
      start += win.tabs;
      const title = text('Окно') + ' ' + (w + 1) + ' · ' + tabCount(subset.length);
      rows.append(bulk(title, subset, 'lib-branch lib-window'));
      const spaces = win.spaces?.length ? win.spaces : [{ id: 0, name: '' }];
      const spaceFor = i => spaces.find(s => s.id === session.tabs[i].space) || spaces[0];
      for (const space of spaces) {
        const members = subset.filter(i => spaceFor(i) === space);
        if (!members.length) continue;
        if (spaces.length > 1 || space.name) {
          const label = space.name && space.name !== 'Основное' ? space.name : text('Основное');
          rows.append(bulk(label, members, 'lib-branch lib-space'));
        }
        const shown = new Set();
        for (const i of members) {
          const group = session.tabs[i].group;
          const grouped = groups.has(group);
          if (grouped && shown.has(group)) continue;
          const list = grouped ? members.filter(n => session.tabs[n].group === group) : [i];
          if (grouped) {
            shown.add(group);
            rows.append(bulk(groups.get(group), list, 'lib-branch lib-group'));
          }
          for (const id of list) {
            const t = session.tabs[id];
            const line = bulk(caption(titleOf(t), t.url), [id], 'lib-row lib-pick lib-restore');
            if (grouped) line.classList.add('in-group');
            line.title = t.url;
            if (t.pinned) line.append(glyph('pin', 'lib-pin'));
            if (t.split) line.append(glyph('split', 'lib-pin'));
            rows.append(line);
          }
        }
      }
    }
    actionBar('', restore);
    foot.firstChild.replaceWith(skip.label);
    refresh();
  }

  const category = { bookmarks: text('Закладки'), collections: text('Коллекции'), sessions: text('Сессии'), settings: text('Настройки') };
  const names = Object.keys(category);
  function transferMenu() {
    heading(text('Резервная копия'));
    const box = el('div', 'lib-transfer');
    const choices = [
      ['download', 'Сохранить в файл', 'Выберите данные для переноса в другой профиль или на другой компьютер.', () => show('backup', { kind: 'exportBackup' })],
      ['folder', 'Открыть копию', 'Проверьте содержимое файла и выберите разделы для импорта.', () => {
        transfer = null;
        submit({ op: 'read_backup' }, () => {
          if (transfer?.preview) show('backup', { kind: 'importBackup', ...transfer });
        });
      }],
    ];
    for (const [iconName, label, sub, fn] of choices) {
      const b = button('', fn, 'lib-choose');
      b.append(glyph(iconName, 'lib-icon'), caption(text(label), text(sub)), glyph('fwd', 'lib-pin'));
      box.append(b);
    }
    rows.append(box);
    actionBar(text('Пароли, cookies, ключи, история и снимки в копию не входят.'));
  }

  function partsForm(detail) {
    const importing = detail.kind === 'importBackup';
    heading(importing ? text('Предпросмотр импорта') : text('Сохранить в файл'));
    const box = el('div', 'lib-transfer');
    const { total, added, created } = detail.preview || {};
    const parts = {};
    if (importing) {
      const file = caption(detail.file, date(created) + ' · ' + text('Добавится / в копии'));
      file.title = detail.file;
      box.append(file);
    }
    const ok = button(text(importing ? 'Импортировать' : 'Выбрать файл…'), () => {
      transfer = null;
      const action = importing ? { op: 'import_backup', token: detail.token, confirmed: true, parts } : { op: 'export_backup', parts };
      submit(action, () => {
        if (transfer?.written) show('backup', { kind: 'backupResult', importing, ...transfer });
      });
    }, 'btn primary');
    const update = () => { ok.disabled = !Object.values(parts).some(Boolean); };
    for (const key of names) {
      const available = !importing || !!added[key] || (key === 'collections' && !!added.links);
      parts[key] = !!available && !(importing && key === 'settings');
      const check = checkbox(category[key], parts[key], on => { parts[key] = on; update(); }, 'lib-option lib-check');
      check.input.disabled = !available;
      check.input.dataset.part = key;
      if (importing) {
        let value = added[key] + ' / ' + total[key];
        if (key === 'settings') value = text(!total.settings ? 'Нет в копии' : added.settings ? 'Изменятся' : 'Без изменений');
        if (key === 'collections') value += ' · ' + text('Ссылки') + ' ' + added.links + ' / ' + total.links;
        check.label.append(el('small', '', value));
      }
      box.append(check.label);
    }
    box.append(note('Настройки включают оформление, встроенный поиск, запуск и управление памятью.'));
    rows.append(box);
    actionBar(text(importing ? 'Совпадения пропускаются. Ссылки одноимённых коллекций объединяются.' : 'Это незашифрованный JSON. Названия и адреса страниц могут содержать личные данные.'), ok);
    update();
  }

  function resultPage({ importing, written, file }) {
    heading(text(importing ? 'Импорт завершён' : 'Копия сохранена'));
    const values = [...names.slice(0, 3).map(key => category[key] + ' · ' + written[key]), text('Ссылки') + ' · ' + written.links];
    if (written.settings) values.push(text('Настройки'));
    empty('check', file || text('Данные добавлены в этот профиль'), values.join('   /   '));
    actionBar('', button(text('Готово'), () => show('backup'), 'btn primary'));
  }

  function renderSection() {
    const { section, detail } = state();
    if (section !== 'recent' || detail) resetSearch();
    const label = section === 'recent' ? text('Поиск среди закрытых вкладок и окон') : searchLabel;
    query.placeholder = label;
    query.setAttribute('aria-label', label);
    if (detail?.kind === 'inspect') inspect(detail);
    else if (detail?.kind === 'work') work(detail);
    else if (detail?.kind === 'historyPolicy') historyPolicy(detail);
    else if (detail?.kind === 'backupResult') resultPage(detail);
    else if (section === 'backup') detail ? partsForm(detail) : transferMenu();
    else if (section === 'recent') recentList();
    else if (section === 'archive') historyList();
    else return false;
    return true;
  }
  return {
    renderSection, sessionTools,
    active(id) { active = id; },
    recent(next) {
      const { section, detail } = state();
      const changed = section === 'recent' && !detail && JSON.stringify(recent) !== JSON.stringify(next);
      recent = next;
      if (changed) { resetSearch(); render(); }
      if (detail?.kind === 'inspect') refreshSelected?.();
    },
    matches(m) {
      const current = state();
      if (!current.open || current.section !== 'recent' || current.detail || m.query !== lookingFor) return;
      for (const w of m.windows) found.set(w.id, w);
      render();
    },
    history(m) {
      if (!state().open) return;
      archive = m;
      if (state().section === 'archive' && !state().detail) render();
      if (m.failed) message(text('Автосохранение не удалось. Проверьте свободное место и доступ к профилю.'), true);
    },
    preview(m) { if (state().open) preview = m; },
    backup(m) { if (state().open) transfer = m; },
    discard() { command({ op: 'cancel_backup' }); transfer = null; },
    clear() { resetSearch(); recent = []; archive = preview = transfer = active = refreshSelected = null; },
  };
}
