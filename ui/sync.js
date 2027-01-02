// В состояние настроек, тему и резервные копии ключ и токен не попадают.
// Подключение при запуске включается отдельно для сохранённого подключения.
function createSync({ send, setOverlay, copyText, incognito, review, projects }) {
  const $ = (id) => document.getElementById(id);
  const dialog = $('syncDialog');
  const key = $('syncKey');
  const token = $('syncToken');
  const base = $('syncBase');
  const go = $('syncGo');
  const kept = $('syncKept');
  const folder = $('syncFolder');
  const info = $('syncMessage');
  const errors=syncErrors();
  const action = (op, args = {}) => send({ cmd: 'sync', action: { op, ...args } });
  const parts = Array.from(dialog.querySelectorAll('[data-share]'));
  const advanced = Array.from(dialog.querySelectorAll('[data-device]'));
  const required={sessions:'tabs',collections:'tabs',projects:'projects',boards:'projects',task_pages:'projects',
    articles:'tools',quotes:'tools',comments:'tools',tags:'tools'};
  for(const field of [...parts,...advanced]){
    const module=required[field.dataset.share||field.dataset.device];
    if(module && !features.active[module]){
      field.checked=false;
      field.disabled=true;
      field.closest('label').hidden=true;
    }
  }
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
  const projectSync=advanced.find(v=>v.dataset.device==='projects');
  const opt=name=>advanced.find(v=>v.dataset.device===name);
  const allProjects=$('syncAllProjects'),projectList=$('syncProjectList');
  function projectMode(){
    const comments=opt('comments');
    comments.disabled=!opt('quotes').checked;
    if(comments.disabled)comments.checked=false;
    if(!projectSync.checked)opt('boards').checked=false;
    const pages=opt('task_pages');
    pages.disabled=!opt('boards').checked;
    if(pages.disabled)pages.checked=false;
    $('syncProjectOptions').hidden=!projectSync.checked;
    $('syncPickProjects').hidden=allProjects.checked;
  }
  opt('boards').onchange=opt('quotes').onchange=projectSync.onchange=allProjects.onchange=projectMode;
  function clearOptions() {
    $('syncAuto').checked = false;
    $('syncBoot').checked=false;
    $('syncBootChoice').hidden=true;
    $('syncAdvanced').open=false;
    $('syncLabel').value='';
    for(const input of advanced)input.checked=false;
    projectList.replaceChildren();
    allProjects.checked=true;
    for(const p of projects()||[]){
      const label=document.createElement('label'),check=document.createElement('input'),name=document.createElement('span');
      check.type='checkbox';check.value=p.id;
      label.className='sync-check';name.textContent=p.name;
      label.append(check,name);projectList.append(label);
    }
    projectMode();
    $('syncStoreHint').hidden = true;
    $('syncStore').checked = false;
    $('syncPickParts').open = false;
  }
  function open() {
    if (incognito || document.querySelector('dialog[open]')) return;
    wipe();
    clearOptions();
    $('syncSaved').hidden = true;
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
    if (!dialog.open) return;
    busy = m.busy;
    if (connected && !m.mode) { wipe(); clearOptions(); }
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
      $('syncInterval').textContent = m.automatic ? uiText('Раз в 5 минут, при экономии энергии или свёрнутых окнах раз в 10 минут') : uiText('Синхронизация вручную');
      for (const p of parts) p.checked = !p.disabled && m.filter?.[p.dataset.share] !== false;
      $('syncKinds').textContent = [...parts.filter(p=>p.checked),...advanced.filter(p=>m.devices?.[p.dataset.device])].map(p=>p.parentNode.textContent).join(' · ');
      if(Array.isArray(m.devices?.project_ids)){
        const ids=new Set(m.devices.project_ids);
        const names=(projects()||[]).filter(p=>ids.has(p.id)).map(p=>p.name);
        $('syncKinds').textContent+=' · '+(names.length?names.join(', '):uiText('Если ничего не выбрано, вы будете только получать проекты.'));
      }
      stats(m.report);
    }
    message(m.error ? errors[m.error] || errors.network : '', !!m.error);
  }
  function run() {
    if (busy || incognito) return;
    if (connected) { go.disabled = true; action('run'); return; }
    const filter = Object.fromEntries(parts.map(p => [p.dataset.share, p.checked]));
    const devices=Object.fromEntries(advanced.map(p=>[p.dataset.device,p.checked]));
    if (!Object.values(filter).some(Boolean)&&!Object.values(devices).some(Boolean)) { message(uiText('Выберите хотя бы одну категорию.'), true); return; }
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
    devices.name=$('syncLabel').value.trim();
    if(devices.projects&&!allProjects.checked){
      devices.project_ids=Array.from(projectList.querySelectorAll('input:checked'),v=>v.value);
    }
    devices.startup=$('syncStore').checked&&$('syncBoot').checked;
    action('connect', { mode, devices, key: key.value.trim(), base: server ? base.value.trim() : '',
      token: server ? token.value.trim() : '', automatic: $('syncAuto').checked, filter, remember: $('syncStore').checked });
  }
  $('syncReview').onclick=()=>{close();review();};
  $('syncStore').addEventListener('change', () => {
    $('syncBootChoice').hidden=$('syncStoreHint').hidden = !$('syncStore').checked;
    if(!$('syncStore').checked)$('syncBoot').checked=false;
  });
  $('syncRecall').addEventListener('click', () => { if (!busy && !connected) { wipe(); action('recall'); } });
  $('syncForget').addEventListener('click', () => { if (!busy) { $('syncStore').checked = false; $('syncStoreHint').hidden = $('syncBootChoice').hidden = true; $('syncBoot').checked=false; action('forget'); } });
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
  return { open, status, error:code=>errors[code]||errors.network, isOpen: () => dialog.open };
}

function syncErrors(){
  return {
    modules:features.translate('Включите нужные для сохранённого подключения функции в настройках профиля.','Enable the features required by this saved connection in profile settings.'),
    upgrade:uiText("Обновите сервер Silqo Sync или отключите неподдерживаемые категории."),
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
}
