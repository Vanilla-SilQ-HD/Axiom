'use strict';
// Ключи и содержимое архива не входят в параметры панели или её отчёт.
function createDataCenter({ send, setOverlay, copyText, toast, incognito }) {
  const t = (ru, en) => uiLanguage === 'en' ? en : ru;
  const labels = {
    trash: t('Корзина', 'Trash'), archive: t('Защищённая копия', 'Encrypted backup'),
    diagnostics: t('Диагностика', 'Diagnostics'),
  };
  const names = {
    bookmarks: uiText('Закладки'), collections: uiText('Коллекции'), sessions: uiText('Сессии'),
    notes: uiText('Заметки'), reading: uiText('Список чтения'), pins: t('Закреплённые сайты', 'Pinned sites'),
    settings: t('Оформление и основные настройки', 'Appearance and basic settings'),
    history: uiText('История'),
    projects:t('Проекты, версии и правила','Projects, versions and rules'),
    offline:t('Офлайн-статьи','Offline articles'),
    study:t('Цитаты, теги и места чтения','Quotes, tags and reading positions'),
  };
  const types = {
    bookmark: uiText('Закладка'), collection: uiText('Коллекция'), link: t('Ссылка', 'Link'),
    session: uiText('Сессия'), note: uiText('Заметка'), reading: names.reading,
  };
  const call = (op, data = {}) => send({ cmd: 'center', action: { op, ...data } });
  const el = (tag, cls, value) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (value !== undefined) n.textContent = value;
    return n;
  };
  const button = (text, fn, cls = 'btn') => {
    const b = el('button', cls, text);
    b.addEventListener('click', fn);
    return b;
  };
  let tab = '', items = [], token = 0, busy = false;
  const dialog = el('dialog', 'data-center');
  dialog.id = 'dataCenter';
  dialog.setAttribute('aria-labelledby', 'centerTitle');
  const head = el('header');
  const title = el('h2', '', t('Данные профиля', 'Profile data'));
  title.id = 'centerTitle';
  const exit = button('', close, 'ib');
  exit.innerHTML = icon('x');
  exit.setAttribute('aria-label', uiText('Закрыть'));
  head.append(title, exit);
  const nav = el('nav');
  for (const [k, label] of Object.entries(labels)) {
    const b = button(label, () => show(k), 'dc-tab');
    b.dataset.page = k;
    nav.append(b);
  }
  const body = el('section', 'dc-body');
  const status = el('p', 'dc-status');
  status.setAttribute('role', 'status');
  const foot = el('footer');
  dialog.append(head, nav, body, status, foot);
  document.body.append(dialog);
  dialog.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  function close() {
    if (!dialog.open) return;
    if (busy) { message(t('Дождитесь окончания операции.', 'Wait for the operation to finish.')); return; }
    call('dismiss');
    dialog.close();
    setOverlay('center', false);
    reset();
    tab = '';
  }
  function message(value = '', error = false) {
    status.hidden = !value;
    status.textContent = value;
    status.classList.toggle('warn', error);
  }
  function reset() {
    items = [];
    token = 0;
    for (const field of body.querySelectorAll('input[type=password]')) field.value = '';
    body.replaceChildren();
    foot.replaceChildren();
    message();
    body.scrollTop = 0;
  }
  function show(next) {
    if (busy || !labels[next]) return;
    if (token) call('dismiss');
    reset();
    tab = next;
    for (const b of nav.children) b.setAttribute('aria-pressed', String(b.dataset.page === tab));
    if (tab === 'archive') archiveForm(true);
    else call(tab);
  }
  function open(next) {
    if (incognito || document.querySelector('dialog[open]')) return;
    setOverlay('center', true);
    dialog.showModal();
    show(next);
  }
  function handleError(m) {
    const errors = {
      backup: t('Проверьте парольную фразу и файл защищённой копии.', 'Check the passphrase and the encrypted archive.'),
      changed: t('Данные изменились или заняты другим окном. Повторите операцию.', 'Data changed or is in use by another window. Try again.'),
      limit: t('Достигнут лимит профиля. Выберите меньше категорий или освободите место.', 'Profile limit reached. Choose fewer categories or free some space.'),
      partial: t('Не всё удалось записать. Повторите импорт, дубли не добавятся.', 'Some data could not be saved. You can retry without duplicating entries.'),
      save_copy: t('Выберите новое имя файла с расширением .json.', 'Choose a new file name ending in .json.'),
      exists: t('В профиле уже есть другая версия. Вторая осталась в корзине.', 'A different version already exists. The other copy remains in Trash.'),
      empty: t('В выбранных разделах нет данных.', 'The selected categories are empty.'),
    };
    const label = errors[m.error] || t('Не удалось изменить данные профиля.', 'Could not change the profile data.');
    if (!dialog.open) { toast(label); return; }
    setBusy(false);
    if (tab === 'archive' && token) archiveForm(false);
    message(label, true);
  }
  function trash(m) {
    if (tab !== 'trash' || !dialog.open) return;
    items = m.items || [];
    const query = body.querySelector('input') || el('input', 'dc-query');
    query.type = 'search';
    query.placeholder = t('Найти в корзине', 'Search trash');
    query.setAttribute('aria-label', query.placeholder);
    const list = el('div', 'dc-items');
    const repaint = () => {
      const q = query.value.trim().toLocaleLowerCase();
      list.replaceChildren();
      for (const item of items) {
        const kind = types[item.kind] || '';
        if (!(kind + ' ' + item.name).toLocaleLowerCase().includes(q)) continue;
        const row = el('div', 'dc-item');
        const text = el('div');
        text.append(el('b', '', item.name), el('small', '', kind + ' · ' + new Date(item.time * 1000).toLocaleString(uiLocale)));
        const undo = button(t('Вернуть', 'Restore'), () => call('restore', { id: item.id }));
        const remove = button('', () => {
          const yes = button(t('Удалить навсегда', 'Delete permanently'), () => call('discard', { id: item.id, confirm: true }), 'btn dc-danger');
          row.replaceChildren(text, yes, button(uiText('Отмена'), repaint));
          yes.focus();
        }, 'ib');
        remove.innerHTML = icon('trash');
        remove.setAttribute('aria-label', t('Удалить навсегда', 'Delete permanently') + ' · ' + item.name);
        row.append(text, undo, remove);
        list.append(row);
      }
      if (!list.childElementCount) list.append(el('p', '', q ? t('Ничего не найдено', 'No results') : t('Корзина пуста', 'Trash is empty')));
    };
    query.oninput = repaint;
    body.replaceChildren(el('p', '', t('До 500 записей или 24 МиБ на этом устройстве. Удаления не передаются при синхронизации.', 'Up to 500 items or 24 MiB on this device. Deletions do not sync.')), query, list);
    message();
    repaint();
  }
  function choices(counts) {
    const grid = el('div', 'dc-choices');
    for (const [k, name] of Object.entries(names)) {
      const label = el('label');
      const check = el('input');
      check.type = 'checkbox';
      check.dataset.include = k;
      check.disabled = !!counts && !counts[k];
      check.checked = !check.disabled && k !== 'history' && (!counts || !['settings','projects'].includes(k));
      label.append(check, el('span', '', name));
      if (counts) label.append(el('b', '', String(counts[k] || 0)));
      grid.append(label);
    }
    body.append(grid);
  }
  function parts() {
    return Object.fromEntries([...body.querySelectorAll('[data-include]')].map(e => [e.dataset.include, e.checked]));
  }
  function setBusy(v) {
    busy = v;
    dialog.setAttribute('aria-busy', String(v));
    for (const n of [nav, body, foot]) n.inert = v;
    exit.disabled = v;
  }
  function archiveForm(create) {
    if (token) call('dismiss');
    reset();
    const mode = el('div', 'dc-switch');
    for (const [value, name] of [[true, t('Создать', 'Create')], [false, t('Восстановить', 'Restore')]]) {
      const b = button(name, () => archiveForm(value), 'dc-tab');
      b.setAttribute('aria-pressed', String(value === create));
      mode.append(b);
    }
    const label = t('Парольная фраза', 'Passphrase');
    const field = (name) => {
      const row = el('label', 'dc-field', name);
      const input = el('input');
      input.type = 'password';
      input.autocomplete = 'new-password';
      input.maxLength = 256;
      row.append(input);
      body.append(row);
      return input;
    };
    body.append(mode, el('p', '', t('Пароли, cookies, ключи и данные инкогнито исключены. Забыли фразу — восстановить архив не получится.', 'Passwords, cookies, keys and private data are excluded. You need your passphrase to recover the archive.')));
    if (create) choices();
    const pass = field(label);
    const repeat = create ? field(t('Повторите фразу', 'Repeat passphrase')) : null;
    const submit = button(create ? t('Сохранить копию', 'Save archive') : t('Выбрать файл', 'Choose file'), () => {
      if ([...pass.value.trim()].length < 12) { message(t('Нужно не менее 12 символов.', 'Use at least 12 characters.'), true); pass.focus(); return; }
      if (repeat && repeat.value !== pass.value) { message(t('Фразы не совпадают.', 'Passphrases do not match.'), true); repeat.focus(); return; }
      const selected = parts();
      if (create && !Object.values(selected).some(Boolean)) { message(uiText('Выберите хотя бы одну категорию.'), true); return; }
      setBusy(true);
      message();
      call(create ? 'export' : 'unlock', create ? { secret: pass.value, parts: selected } : { secret: pass.value });
      pass.value = '';
      if (repeat) repeat.value = '';
    }, 'btn primary');
    foot.append(submit);
  }
  function archiveResult(m) {
    if (tab !== 'archive' || !dialog.open) return;
    setBusy(m.stage === 'working');
    if (busy) { message(t('Обрабатываем архив…', 'Processing archive…')); return; }
    if (m.stage === 'cancel') { message(); return; }
    if (m.stage === 'preview') {
      reset();
      token = m.token;
      body.append(el('h3', '', t('Содержимое архива', 'Archive contents')), el('p', '', t('Выберите категории для добавления. Проверьте настройки и правила проектов. Другие версии проектов попадут в историю.', 'Choose what to add. Review preferences and project rules. Different versions of a project go to its history.')));
      choices(m.counts);
      foot.append(button(uiText('Отмена'), () => archiveForm(false)), button(t('Восстановить выбранное', 'Restore selected'), () => {
        const selected = parts();
        if (!Object.values(selected).some(Boolean)) { message(uiText('Выберите хотя бы одну категорию.'), true); return; }
        setBusy(true);
        call('import', { token, parts: selected, confirm: true });
      }, 'btn primary'));
      return;
    }
    token = 0;
    reset();
    body.append(el('h3', '', m.stage === 'saved' ? t('Копия сохранена', 'Archive saved') : t('Изменения после восстановления', 'Changes after restore')));
    for (const [k, name] of Object.entries(names)) if (m.counts[k]) metric(name, m.counts[k]);
    if (m.counts.links) metric(t('Ссылки в коллекциях', 'Links in collections'), m.counts.links);
    if (!Object.values(m.counts).some(Boolean)) message(t('Все выбранные данные уже на месте.', 'All selected items are already present.'));
    foot.append(button(t('Готово', 'Done'), close, 'btn primary'));
  }
  function metric(name, value) {
    const row = el('div', 'dc-pair');
    row.append(el('span', '', name), el('b', '', String(value)));
    body.append(row);
  }
  function diagnostics(m) {
    if (tab !== 'diagnostics' || !dialog.open) return;
    reset();
    const memory = (b) => (b / 1073741824).toLocaleString(uiLocale, { maximumFractionDigits: 1 }) + ' ' + uiText('ГБ');
    const lines = [
      ['Silqo', m.version + ' · ' + (m.preview ? 'Preview' : 'Stable')],
      [t('Система', 'System'), m.os + ' · ' + m.arch],
      [t('Обычные вкладки / спящие', 'Regular tabs / asleep'), m.tabs + ' / ' + m.sleeping],
      [t('Доступно / всего ОЗУ', 'Available / total RAM'), m.ram ? m.ram.map(memory).join(' / ') : '—'],
      [t('Автопроверка обновлений', 'Automatic update checks'), m.automatic ? t('Включена', 'On') : t('Выключена', 'Off')],
      [t('Последняя проверка', 'Last update check'), m.failed || m.check === 'failed' ? t('Ошибка', 'Failed') : m.check === 'ok' ? 'OK' : m.check === 'empty' ? t('Канал пока пуст', 'No release yet') : t('Не выполнялась', 'Not checked')],
      [t('Предыдущий выход', 'Previous exit'), m.crashed ? t('Обнаружен сбой', 'Crash detected') : t('Без признаков сбоя', 'No crash detected')],
    ];
    lines.forEach(([k, v]) => metric(k, v));
    body.append(el('p', '', t('В отчёте только эти показатели. Адреса и имена профилей не включены.', 'Only the values above are included. No addresses or profile names.')));
    foot.append(button(t('Обновить', 'Refresh'), () => call('diagnostics')),
      button(uiText('Диспетчер задач'), () => { close(); call('tasks'); }),
      button(t('Копировать', 'Copy'), async () => {
        const ok = await copyText(lines.map(pair => pair.join(' · ')).join('\n'));
        if (tab === 'diagnostics') message(ok ? t('Скопировано', 'Copied') : t('Буфер обмена недоступен', 'Clipboard unavailable'), !ok);
      }, 'btn primary'));
  }
  return { open, isOpen: () => dialog.open, error: handleError, trash, archiveResult, diagnostics };
}
