'use strict';

// Оформление одно и то же в окне запуска, в меню и на панели браузера.
const profileLabel = (entry) => entry.name || uiText('Основной');
const profileIcons = ['initial', 'profile', 'work', 'home', 'code', 'globe', 'heart', 'star'];
const profileColors = ['#9c87ff', '#629dff', '#46c6cd', '#62ce93', '#f4c25e', '#f68c57', '#f16d85', '#da80ca'];

function profileAvatar(entry, look) {
  const avatar = document.createElement('span');
  avatar.className = 'pf-avatar';
  avatar.setAttribute('aria-hidden', 'true');
  const color = look?.color;
  if (/^#[0-9a-f]{6}$/i.test(color)) {
    const [r, g, b] = color.slice(1).match(/../g).map((part) => {
      const n = parseInt(part, 16) / 255;
      return n <= .04045 ? n / 12.92 : ((n + .055) / 1.055) ** 2.4;
    });
    avatar.style.setProperty('--pf-color', color);
    avatar.style.color = .2126 * r + .7152 * g + .0722 * b > .18 ? '#101019' : '#fff';
  } else if (entry.id === 'default') avatar.classList.add('pf-default');
  else avatar.style.setProperty('--pf-hue', parseInt(entry.id.slice(-4), 16) % 360);
  const choice = look?.avatar || (entry.id === 'default' ? 'profile' : 'initial');
  if (choice.startsWith('data:image/jpeg;base64,')) {
    const img = document.createElement('img');
    img.alt = '';
    img.src = choice;
    avatar.append(img);
    avatar.classList.add('pf-photo');
  } else if (choice === 'initial') {
    avatar.textContent = profileLabel(entry).split(/\s+/).slice(0, 2)
      .map((word) => Array.from(word)[0]).join('').toLocaleUpperCase();
  } else avatar.innerHTML = icon(profileIcons.includes(choice) ? choice : 'profile');
  return avatar;
}

function profileIdentity(entry, look, hint) {
  const info = document.createElement('span');
  info.className = 'pf-info';
  const name = document.createElement('strong');
  name.textContent = name.title = profileLabel(entry);
  name.dir = 'auto';
  info.append(name);
  if (hint) {
    const caption = document.createElement('small');
    caption.textContent = hint;
    info.append(caption);
  }
  return [profileAvatar(entry, look), info];
}

// В окне запуска нет команд вкладок, настроек или доступа к сессии профиля.
function renderProfiles(entries, looks, mode, unavailable = false) {
  const root = document.documentElement;
  root.dataset.mode = ['dark', 'light'].includes(mode) ? mode :
    (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  const rows = document.querySelector('#profileList');
  rows.replaceChildren();
  for (const entry of entries) {
    const button = document.createElement('button');
    button.className = 'pf-row';
    button.append(...profileIdentity(entry, looks[entry.id]));
    button.insertAdjacentHTML('beforeend', icon('fwd'));
    button.addEventListener('click', () => {
      if (rows.inert) return;
      rows.inert = true;
      window.ipc.postMessage(entry.id);
    });
    rows.append(button);
  }
  document.querySelector('#profileError').hidden = !unavailable;
  rows.firstElementChild?.focus();
}

function profileLaunchFailed() {
  document.querySelector('#profileList').inert = false;
  document.querySelector('#profileError').hidden = false;
}

if (document.documentElement.id === 'pf-start') {
  const cancel = () => window.ipc.postMessage('cancel');
  document.querySelector('#profileCancel').addEventListener('click', cancel);
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') cancel(); });
  window.ipc.postMessage('ready');
}

function createProfiles({ esc, send, setOverlay, incognito }) {
  const $ = (s) => document.querySelector(s);
  const button = $('#profileBtn');
  const dialog = $('#profileDialog');
  const title = $('#profileTitle');
  const picker = $('#profilePicker');
  const rows = $('#profileList');
  const form = $('#profileForm');
  const input = $('#profileName');
  const save = $('#profileSave');
  const routing = $('#profileRouting');
  const site = $('#profileSite');
  const destination = $('#profileDestination');
  const heading = uiText('Профили Silqo');
  const errors = {
    name: uiText('Введите имя от 1 до 40 символов.'),
    duplicate: uiText('Такое имя уже занято. Выберите другое.'),
    missing: uiText('Папка профиля не найдена.'),
    busy: uiText('Список профилей занят. Попробуйте ещё раз.'),
    storage: uiText('Не удалось прочитать или сохранить список профилей.'),
    launch: uiText('Не удалось открыть окно. Попробуйте открыть профиль из списка.'),
    appearance: uiText('Выберите другой цвет или аватар.'),
    site: uiText('Введите адрес сайта, например github.com.'),
    limit: uiText('Можно сохранить до 256 правил.'),
    tab: uiText('Вкладка изменилась или недоступна. Откройте меню вкладки ещё раз.'),
    shortcut: uiText('Не удалось создать ярлык на рабочем столе.'),
    exists: uiText('На рабочем столе уже есть ярлык с таким именем.'),
  };
  let active = { id: 'default', name: '' };
  let entries = [];
  let prefs = {};
  let tab = null;
  let rename = false;
  let containersOnly = false;
  let containers = new Set();
  let draft = {};
  let pending = null;
  let photoRequest = 0;
  let decoding = false;
  button.hidden = incognito;

  function current(entry, look, container = false) {
    if (incognito) return;
    active = entry;
    button.classList.toggle('pf-isolated', !!container);
    button.title = (container ? uiText('Контейнер') : heading) + ' · ' + profileLabel(entry);
    button.setAttribute('aria-label', button.title);
    if (entry.id === 'default' && !look?.avatar && !look?.color) button.innerHTML = icon('profile');
    else button.replaceChildren(profileAvatar(entry, look));
  }

  function message(text = '', ok = false) {
    for (const el of [$('#profileError'), $('#profileNotice')]) {
      el.hidden = !text || (el.id === 'profileNotice') !== ok;
      el.textContent = el.hidden ? '' : text;
    }
  }

  function request(command) {
    if (pending || incognito) return;
    pending = command.cmd;
    message();
    dialog.setAttribute('aria-busy', 'true');
    send(command);
  }

  function received() {
    pending = null;
    dialog.removeAttribute('aria-busy');
    return dialog.open && !incognito;
  }

  function page(view, text) {
    message();
    for (const el of [picker, form, routing]) el.hidden = view !== el;
    $('#profileReturn').hidden = view === picker;
    title.textContent = text;
    dialog.scrollTop = 0;
  }

  function open(source, isolated = false) {
    if (incognito || dialog.open || pending) return;
    tab = source;
    containersOnly = isolated;
    setOverlay('profiles', true);
    dialog.showModal();
    showList();
  }

  function openTab(source, isolated = false) {
    open({ id: source.id, url: source.url }, isolated);
  }

  function showList() {
    if (pending) return;
    photoRequest++;
    decoding = false;
    page(picker, containersOnly ? uiText(tab ? 'Открыть в контейнере' : 'Контейнеры')
      : tab ? uiText('Открыть в другом профиле') : heading);
    for (const [id, on] of [['#profileAll', !containersOnly], ['#profileContainers', containersOnly]]) {
      $(id).classList.toggle('on', on);
      $(id).setAttribute('aria-pressed', String(on));
    }
    $('#profileContainerNote').hidden = !containersOnly;
    $('#profileAdd').innerHTML = icon('plus') + uiText(containersOnly ? 'Новый контейнер' : 'Новый профиль');
    rows.replaceChildren();
    const note = $('#profileTabInfo');
    note.hidden = !tab;
    if (tab) note.textContent = new URL(tab.url).hostname + ' · ' + uiText('Откроется только адрес. Исходная вкладка останется здесь.');
    $('#profileFooter').hidden = true;
    $('#profilePreferences').hidden = !!tab;
    request({ cmd: 'profile_list' });
  }

  function tool(name, hint) {
    const el = document.createElement('button');
    el.className = 'ib';
    el.type = 'button';
    el.title = hint;
    el.setAttribute('aria-label', hint);
    el.innerHTML = icon(name);
    return el;
  }

  function list(data, preferences, ids) {
    if (!received()) return;
    entries = data;
    containers = new Set(Array.isArray(ids) ? ids : []);
    prefs = preferences || { startup: 'default', external: 'default', looks: {}, sites: {} };
    if (!routing.hidden) { renderRouting(); return; }
    rows.replaceChildren();
    for (const entry of entries) {
      const isolated = containers.has(entry.id);
      if (containersOnly && !isolated) continue;
      const here = entry.id === active.id;
      if (here && tab) continue;
      const row = document.createElement('div');
      row.className = 'pf-row';
      const identity = document.createElement(here ? 'div' : 'button');
      identity.className = 'pf-open';
      const flags = isolated ? [uiText('Контейнер')] : [];
      if (entry.id === prefs.startup) flags.push(uiText('При запуске'));
      if (entry.id === prefs.external) flags.push(uiText('Внешние ссылки'));
      identity.append(...profileIdentity(entry, prefs.looks[entry.id], tab && !isolated ? '' : flags.join(' · ')));
      row.append(identity);
      if (here) {
        row.classList.add('pf-current');
        row.setAttribute('aria-current', 'true');
        const badge = document.createElement('span');
        badge.className = 'pf-current-label';
        badge.textContent = uiText('Текущий');
        const editBtn = tool('pen', uiText('Изменить профиль'));
        editBtn.id = 'profileRename';
        editBtn.onclick = () => edit(true);
        row.append(badge, editBtn);
      } else {
        identity.dataset.profile = entry.id;
        identity.onclick = () => request({ cmd: 'profile_open', id: entry.id, ...(isolated && { container: true }), ...(tab && { tab }) });
        if (tab) identity.insertAdjacentHTML('beforeend', icon('fwd'));
      }
      if (!tab) {
        const shortcut = tool('monitor', uiText('Создать ярлык на рабочем столе') + ' · ' + profileLabel(entry));
        shortcut.dataset.shortcut = entry.id;
        shortcut.onclick = () => request({ cmd: 'profile_shortcut', id: entry.id });
        row.append(shortcut);
      }
      rows.append(row);
    }
    if (containersOnly && !rows.childElementCount) {
      const empty = document.createElement('p');
      empty.className = 'pf-note';
      empty.textContent = uiText('Создайте контейнер, чтобы открыть сайт с отдельным входом.');
      rows.append(empty);
    }
    $('#profileFooter').hidden = false;
    if (tab) (rows.querySelector('button') || $('#profileAdd')).focus();
  }

  function preview() {
    const name = input.value.trim() || uiText('Новый профиль');
    $('#profilePreview').replaceChildren(profileAvatar({ id: rename ? active.id : 'new', name }, draft));
    save.disabled = decoding || !input.value.trim();
  }

  function paint() {
    for (const el of dialog.querySelectorAll('[data-avatar]')) {
      el.setAttribute('aria-pressed', String(el.dataset.avatar === draft.avatar));
    }
    const custom = $('#profileCustom');
    const customOn = !profileColors.includes(draft.color);
    custom.value = draft.color;
    custom.parentElement.classList.toggle('pf-chosen', customOn);
    for (const el of dialog.querySelectorAll('[data-swatch]')) {
      el.setAttribute('aria-pressed', String(el.dataset.swatch === draft.color));
    }
    $('#profileUpload').setAttribute('aria-pressed', String(draft.avatar.startsWith('data:')));
    preview();
  }

  function editorOptions() {
    const captions = ['Инициалы', 'Пользователь', 'Работа', 'Дом', 'Код', 'Глобус', 'Сердце', 'Звезда'];
    const avatars = $('#profileAvatars');
    profileIcons.forEach((key, index) => {
      const item = tool(key, uiText(captions[index]));
      item.dataset.avatar = key;
      if (key === 'initial') item.textContent = uiLanguage === 'en' ? 'Aa' : 'Аа';
      item.onclick = () => {
        photoRequest++;
        decoding = false;
        draft.avatar = key;
        message();
        paint();
      };
      avatars.append(item);
    });
    const upload = tool('camera', uiText('Загрузить фотографию'));
    upload.id = 'profileUpload';
    upload.onclick = () => $('#profileFile').click();
    avatars.append(upload);

    const colors = $('#profileColors');
    const names = ['Фиолетовый', 'Синий', 'Бирюзовый', 'Зелёный', 'Жёлтый', 'Оранжевый', 'Красный', 'Розовый'];
    profileColors.forEach((color, index) => {
      const item = tool('check', uiText(names[index]));
      item.style.setProperty('--swatch', color);
      item.dataset.swatch = color;
      item.onclick = () => { draft.color = color; paint(); };
      colors.append(item);
    });
    const colorPicker = document.createElement('label');
    colorPicker.title = uiText('Свой цвет');
    colorPicker.className = 'pf-custom';
    colorPicker.innerHTML = icon('pen');
    const custom = document.createElement('input');
    custom.id = 'profileCustom';
    custom.type = 'color';
    custom.setAttribute('aria-label', colorPicker.title);
    custom.oninput = () => { draft.color = custom.value; paint(); };
    colorPicker.append(custom);
    colors.append(colorPicker);
  }

  $('#profileFile').addEventListener('change', async (e) => {
    const file = e.target.files[0];
    e.target.value = '';
    if (!file) return;
    if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type) || file.size > 5 * 1024 * 1024) {
      message(uiText('Выберите PNG, JPEG или WebP размером до 5 МБ.'));
      return;
    }
    const ticket = ++photoRequest;
    decoding = true;
    preview();
    const url = URL.createObjectURL(file);
    try {
      const image = new Image();
      image.src = url;
      await image.decode();
      if (ticket !== photoRequest) return;
      const canvas = document.createElement('canvas');
      const ctx = canvas.getContext('2d');
      canvas.width = canvas.height = 96;
      const w = image.naturalWidth;
      const h = image.naturalHeight;
      const side = Math.min(w, h);
      ctx.fillStyle = '#fff';
      ctx.fillRect(0, 0, 96, 96);
      ctx.drawImage(image, (w - side) / 2, (h - side) / 2, side, side, 0, 0, 96, 96);
      const photo = canvas.toDataURL('image/jpeg', .85);
      if (!photo.startsWith('data:image/jpeg;base64,/9j/') || photo.length > 24576) throw Error();
      draft.avatar = photo;
      message();
    } catch {
      if (ticket === photoRequest) message(uiText('Не удалось открыть изображение.'));
    } finally {
      URL.revokeObjectURL(url);
      if (ticket === photoRequest) { decoding = false; paint(); }
    }
  });

  function edit(renaming) {
    if (pending) return;
    rename = renaming;
    const isolated = rename ? containers.has(active.id) : containersOnly;
    page(form, rename ? uiText('Изменить профиль') : uiText(isolated ? 'Новый контейнер' : 'Новый профиль'));
    $('label[for="profileName"]').textContent = uiText(isolated ? 'Имя контейнера' : 'Имя профиля');
    const look = rename ? prefs.looks[active.id] : null;
    draft = {
      avatar: look?.avatar || (rename && active.id === 'default' ? 'profile' : 'initial'),
      color: look?.color || profileColors[(rename ? entries.findIndex(e => e.id === active.id) : entries.length) % profileColors.length] || profileColors[0],
    };
    input.value = rename ? profileLabel(active) : '';
    $('#profileHelp').textContent = rename
      ? uiText('Оформление и имя изменятся во всех окнах этого профиля.')
      : isolated ? uiText('Строгая защита от слежки включена. Подсказки поиска и восстановление вкладок выключены. Эти настройки можно изменить.')
      : uiText('Новый профиль откроется в отдельном окне. У него будут свои вкладки, закладки, история и входы на сайты.');
    save.textContent = rename ? uiText('Сохранить') : uiText('Создать и открыть');
    paint();
    input.focus();
    input.select();
  }

  function options(select, value, ask = false) {
    select.replaceChildren();
    if (ask) select.add(new Option(uiText('Спрашивать каждый раз'), 'ask'));
    for (const entry of entries) select.add(new Option(profileLabel(entry), entry.id));
    if (![...select.options].some(o => o.value === value)) {
      const missing = new Option(uiText('Профиль не найден'), value);
      missing.disabled = true;
      select.add(missing);
    }
    select.value = value;
    select.title = select.selectedOptions[0]?.textContent || '';
  }

  function updateSiteForm() {
    const text = site.value.trim();
    const saveSite = $('#profileSiteSave');
    saveSite.disabled = !text;
    let host = '';
    try {
      host = new URL(text.includes('://') ? text : 'https://' + text).hostname.replace(/\.$/, '');
    } catch {}
    saveSite.textContent = Object.hasOwn(prefs.sites, host) ? uiText('Сохранить') : uiText('Добавить');
  }

  function renderRouting() {
    options($('#profileStartup'), prefs.startup, true);
    options($('#profileExternal'), prefs.external);
    options(destination, destination.value || active.id);
    updateSiteForm();
    const rules = $('#profileRules');
    rules.replaceChildren();
    for (const [host, id] of Object.entries(prefs.sites)) {
      const entry = entries.find(e => e.id === id);
      const row = document.createElement('div');
      row.className = 'pf-rule';
      const editSite = document.createElement('button');
      editSite.className = 'pf-open';
      const name = entry ? profileLabel(entry) : uiText('Профиль не найден');
      editSite.title = uiText('Изменить правило') + ' · ' + host + ' → ' + name;
      editSite.innerHTML = '<span class="pf-info"><strong dir="ltr">' + esc(host) +
        '</strong><small dir="auto">' + esc(name) + '</small></span>' + icon('pen');
      if (entry) editSite.prepend(profileAvatar(entry, prefs.looks[id]));
      editSite.onclick = () => {
        site.value = host;
        destination.value = entry ? id : active.id;
        updateSiteForm();
        site.focus();
      };
      const remove = tool('trash', uiText('Убрать правило') + ' · ' + host);
      remove.onclick = () => request({ cmd: 'profile_site', site: host, id: null });
      row.append(editSite, remove);
      rules.append(row);
    }
  }

  function result(code) {
    const action = pending;
    if (!received()) return;
    if (code) {
      if (action === 'profile_target') renderRouting();
      if (code === 'launch') showList();
      message(errors[code] || errors.storage);
      if (!form.hidden) input.focus();
      return;
    }
    if (action === 'profile_shortcut') message(uiText('Ярлык создан на рабочем столе.'), true);
    else if (action === 'profile_site' || action === 'profile_target') {
      if (action === 'profile_site') site.value = '';
      request({ cmd: 'profile_list' });
    } else dialog.close();
  }

  editorOptions();
  button.addEventListener('click', () => open(null));
  $('#profilePreferences').onclick = () => {
    if (pending || tab) return;
    page(routing, uiText('Запуск и ссылки'));
    site.value = '';
    destination.replaceChildren();
    renderRouting();
    $('#profileStartup').focus();
  };
  $('#profileStartup').onchange = (e) => request({ cmd: 'profile_target', target: 'startup', id: e.target.value });
  $('#profileExternal').onchange = (e) => request({ cmd: 'profile_target', target: 'external', id: e.target.value });
  site.oninput = updateSiteForm;
  $('#profileSiteForm').onsubmit = (e) => {
    e.preventDefault();
    if (site.value.trim()) request({ cmd: 'profile_site', site: site.value.trim(), id: destination.value });
  };
  $('#profileAll').onclick = () => { if (!pending) { containersOnly = false; showList(); } };
  $('#profileContainers').onclick = () => { if (!pending) { containersOnly = true; showList(); } };
  $('#profileAdd').onclick = () => edit(false);
  $('#profileBack').onclick = $('#profileReturn').onclick = showList;
  input.oninput = () => { message(); preview(); };
  form.onsubmit = (e) => {
    e.preventDefault();
    if (decoding || pending) return;
    const text = input.value.trim();
    if (!text || Array.from(text).length > 40) { message(errors.name); input.focus(); return; }
    const name = rename && !active.name && text === profileLabel(active) ? '' : text;
    request({ cmd: rename ? 'profile_rename' : 'profile_create', name, look: draft, ...(!rename && containersOnly && { container: true }), ...(tab && { tab }) });
  };
  $('#profileClose').onclick = () => dialog.close();
  dialog.addEventListener('click', (e) => {
    if (e.target !== dialog) return;
    const box = dialog.getBoundingClientRect();
    if (e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom) dialog.close();
  });
  dialog.addEventListener('close', () => {
    photoRequest++;
    setOverlay('profiles', false);
    input.value = site.value = '';
    tab = null;
    entries = [];
    prefs = {};
    draft = {};
    rows.replaceChildren();
    $('#profileRules').replaceChildren();
    $('#profilePreview').replaceChildren();
  });
  return { current, list, result, openTab, isOpen: () => dialog.open };
}
