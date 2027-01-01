// В состояние настроек, тему и резервные копии ключ и токен не попадают.
// Каждое подключение начинается в обычном окне по нажатию пользователя.
function createSync({ send, setOverlay, copyText, incognito }) {
  const $ = (id) => document.getElementById(id);
  const dialog = $('syncDialog');
  const key = $('syncKey');
  const token = $('syncToken');
  const base = $('syncBase');
  const go = $('syncGo');
  const kept = $('syncKept');
  const folder = $('syncFolder');
  const info = $('syncMessage');
  const errors = {
    storage: uiText('Не удалось прочитать или сохранить данные профиля. Проверьте свободное место и повторите обмен.'),
    folder: uiText('Выберите доступную папку вне профиля Silqo.'),
    address: uiText('Используйте HTTPS. HTTP доступен только на этом компьютере.'),
    auth: uiText('Проверьте токен доступа к серверу.'),
    network: uiText('Сервер не отвечает. Проверьте подключение и адрес.'),
    format: uiText('Проверьте версию сервера и формат файлов Silqo.'),
    key: uiText('Ключ не подходит или снимок повреждён. Проверьте ключ и место обмена.'),
    limit: uiText('Превышен лимит данных или устройств.'),
    changed: uiText('Во время обмена данные изменились. Повторите синхронизацию.'),
    stopped: uiText('Синхронизация отключена'),
    vault: uiText('Нет доступа к сохранённому подключению. Проверьте системную связку ключей или введите ключ вручную.'),
  };
  const action = (op, args = {}) => send({ cmd: 'sync', action: { op, ...args } });
  const parts = Array.from(dialog.querySelectorAll('[data-share]'));
  let mode = 'folder';
  let connected = false;
  let busy = false;
  let selected = false;

  function message(text = '', warn = false) {
    info.hidden = !text;
    info.textContent = text;
    info.classList.toggle('warn', warn);
    if (text) info.scrollIntoView({ block: 'nearest' });
  }
  function mask(hide) {
    key.type = hide ? 'password' : 'text';
    const b = $('syncReveal');
    b.innerHTML = icon(hide ? 'eye' : 'eyeOff');
    b.title = hide ? uiText('Показать ключ') : uiText('Скрыть ключ');
    b.setAttribute('aria-label', b.title);
  }
  function wipe() {
    key.value = '';
    token.value = '';
    $('syncRemember').hidden = true;
    kept.checked = false;
    mask(true);
  }
  function choose(value) {
    mode = value;
    for (const b of $('syncMode').children) b.setAttribute('aria-pressed', String(b.dataset.transport === value));
    $('syncFolderForm').hidden = value !== 'folder';
    $('syncServerForm').hidden = value !== 'server';
    if (value === 'folder') token.value = '';
    message();
  }
  function open() {
    if (incognito || document.querySelector('dialog[open]')) return;
    wipe();
    $('syncAuto').checked = false;
    $('syncSaved').hidden = $('syncStoreHint').hidden = true;
    $('syncStore').checked = false;
    $('syncPickParts').open = false;
    $('syncSetup').hidden = $('syncLive').hidden = $('syncDisconnect').hidden = true;
    go.disabled = true;
    message();
    setOverlay('sync', true);
    dialog.showModal();
    $('syncScroll').scrollTop = 0;
    action('status');
  }
  function close() {
    if (!dialog.open) return;
    wipe();
    dialog.close();
    setOverlay('sync', false);
  }
  function stats(r) {
    const box = $('syncStats');
    box.replaceChildren();
    const list = $('syncDevices');
    list.replaceChildren();
    if (!r) return;
    (r.device_list || []).forEach((id, i) => {
      const row = document.createElement('li');
      row.textContent = (i === 0 ? uiText('Это устройство') : uiText('Устройство')) + ' · ' + id;
      list.append(row);
    });
    const added = r.added || {};
    const values = [[uiText('Устройств'), r.devices], [uiText('Новых закладок'), added.bookmarks],
      [uiText('Новых коллекций'), added.collections], [uiText('Новых ссылок'), added.links],
      [uiText('Новых сессий'), added.sessions], [uiText('Изменений в записях'), r.entries]];
    for (const [label, value] of values) {
      const row = document.createElement('div');
      const n = document.createElement('b');
      n.textContent = String(value || 0);
      row.append(n, label);
      box.append(row);
    }
  }
  function status(m) {
    if (incognito) return;
    $('deskSync').classList.toggle('linked', !!m.mode);
    $('deskSync').classList.toggle('warn', !!m.error);
    if (!dialog.open) return;
    busy = m.busy;
    connected = !!m.mode;
    selected = !!m.folder;
    folder.textContent = m.folder || uiText('Папка не выбрана');
    folder.title = m.folder;
    $('syncSaved').hidden = !m.saved;
    $('syncRecall').hidden = connected;
    $('syncRecall').disabled = $('syncForget').disabled = busy;
    $('syncSetup').inert = !!busy;
    go.disabled = busy;
    go.textContent = busy ? uiText('Синхронизация…') : connected ? uiText('Синхронизировать') : uiText('Подключить и синхронизировать');
    $('syncDisconnect').hidden = !connected;
    $('syncSetup').hidden = connected;
    $('syncLive').hidden = !connected;
    if (connected) {
      wipe();
      choose(m.mode);
      $('syncConnected').textContent = mode === 'folder' ? uiText('Общая папка') : uiText('Свой сервер');
      $('syncTarget').textContent = mode === 'folder' ? m.folder : m.base;
      $('syncLast').textContent = m.last ? uiText('Последний обмен') + ' · ' + new Date(m.last * 1000).toLocaleString(uiLanguage) : uiText('Первое подключение…');
      $('syncInterval').textContent = m.automatic ? uiText('Каждые 5 минут до выхода из Silqo') : uiText('Синхронизация вручную');
      for (const p of parts) p.checked = m.filter?.[p.dataset.share] !== false;
      $('syncKinds').textContent = parts.filter(p => p.checked).map(p => p.parentNode.textContent).join(' · ');
      stats(m.report);
    }
    message(m.error ? errors[m.error] || errors.network : '', !!m.error);
  }
  function run() {
    if (busy || incognito) return;
    if (connected) { go.disabled = true; action('run'); return; }
    const filter = Object.fromEntries(parts.map(p => [p.dataset.share, p.checked]));
    if (!Object.values(filter).some(Boolean)) { message(uiText('Выберите хотя бы одну категорию.'), true); return; }
    const server = mode === 'server';
    if (!server && !selected) { message(errors.folder, true); return; }
    if (server && !base.value.trim()) { message(errors.address, true); return; }
    if (server && !/^[a-zA-Z0-9_-]{32,128}$/.test(token.value.trim())) { message(errors.auth, true); return; }
    if (!/^[a-f0-9]{64}$/i.test(key.value.trim())) { message(uiText('Создайте ключ или вставьте ключ с другого устройства.'), true); return; }
    if (!$('syncRemember').hidden && !kept.checked) { message(uiText('Сначала сохраните ключ отдельно.'), true); return; }
    if (server && key.value.trim().toLowerCase() === token.value.trim().toLowerCase()) {
      message(uiText('Токен сервера и ключ синхронизации должны отличаться.'), true);
      return;
    }
    go.disabled = true;
    action('connect', { mode, key: key.value.trim(), base: server ? base.value.trim() : '',
      token: server ? token.value.trim() : '', automatic: $('syncAuto').checked, filter, remember: $('syncStore').checked });
  }
  $('deskSync').addEventListener('click', open);
  $('syncStore').addEventListener('change', () => { $('syncStoreHint').hidden = !$('syncStore').checked; });
  $('syncRecall').addEventListener('click', () => { if (!busy && !connected) { wipe(); action('recall'); } });
  $('syncForget').addEventListener('click', () => { if (!busy) { $('syncStore').checked = false; $('syncStoreHint').hidden = true; action('forget'); } });
  $('syncMode').addEventListener('click', (e) => {
    const v = e.target.closest('[data-transport]')?.dataset.transport;
    if (v && v !== mode) choose(v);
  });
  $('syncClose').addEventListener('click', close);
  $('syncPick').addEventListener('click', () => action('pick'));
  $('syncGuide').addEventListener('click', () => {
    close();
    send({ cmd: 'new_tab', input: 'https://github.com/Vanilla-SilQ-HD/Silqo/tree/main/server/silqo-sync' });
  });
  $('syncGenerate').addEventListener('click', () => {
    if (key.value) { message(uiText('Чтобы создать новый ключ, сначала очистите поле.')); return; }
    const bytes = crypto.getRandomValues(new Uint8Array(32));
    key.value = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    bytes.fill(0);
    kept.checked = false;
    $('syncRemember').hidden = false;
    message();
    $('syncRemember').scrollIntoView({ block: 'nearest' });
  });
  key.addEventListener('input', () => { if (!key.value) $('syncRemember').hidden = true; kept.checked = false; });
  $('syncReveal').addEventListener('click', () => mask(key.type !== 'password'));
  $('syncCopy').addEventListener('click', async () => {
    if (!key.value) return;
    if (await copyText(key.value)) message(uiText('Ключ в буфере обмена. Сохраните его в надёжном месте.'));
    else { mask(false); key.select(); message(uiText('Нажмите Ctrl+C, чтобы скопировать ключ.')); }
  });
  $('syncDisconnect').addEventListener('click', () => { wipe(); action('disconnect'); });
  go.addEventListener('click', run);
  dialog.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  return { open, status, isOpen: () => dialog.open };
}
