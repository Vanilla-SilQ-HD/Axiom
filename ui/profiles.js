'use strict';
// Перечитываем список при открытии — другой процесс мог добавить профиль.
function createProfiles({ esc, send, setOverlay, incognito }) {
  const $ = (s) => document.querySelector(s);
  const button = $('#profileBtn');
  const dialog = $('#profileDialog');
  const title = $('#profileTitle');
  const picker = $('#profilePicker');
  const rows = $('#profileList');
  const add = $('#profileAdd');
  const form = $('#profileForm');
  const input = $('#profileName');
  const save = $('#profileSave');
  const error = $('#profileError');
  const heading = uiText('Профили Silqo');
  const label = (entry) => entry.name || uiText('Основной');
  const errors = {
    name: uiText('Введите имя от 1 до 40 символов.'),
    duplicate: uiText('Такое имя уже занято. Выберите другое.'),
    missing: uiText('Папка профиля не найдена.'),
    busy: uiText('Список профилей занят. Попробуйте ещё раз.'),
    storage: uiText('Не удалось прочитать или сохранить список профилей.'),
    launch: uiText('Не удалось открыть окно. Попробуйте открыть профиль из списка.'),
  };
  let active = { id: 'default', name: '' };
  let rename = false;
  let pending = false;
  button.hidden = incognito;

  function avatar(entry) {
    if (entry.id === 'default') return `<span class="pf-avatar pf-default">${icon('profile')}</span>`;
    const hue = parseInt(entry.id.slice(-4), 16) % 360;
    const letter = Array.from(label(entry))[0].toLocaleUpperCase();
    return `<span class="pf-avatar" style="--pf-hue:${hue}" aria-hidden="true">${esc(letter)}</span>`;
  }

  function current(entry) {
    if (incognito) return;
    active = entry;
    button.title = `${heading} · ${label(entry)}`;
    button.setAttribute('aria-label', button.title);
    button.innerHTML = entry.id === 'default' ? icon('profile') : avatar(entry);
  }

  function message(text) {
    error.textContent = text || '';
    error.hidden = !text;
  }

  function request(command) {
    if (pending) return;
    pending = true;
    message('');
    dialog.setAttribute('aria-busy', 'true');
    send(command);
  }

  function showList() {
    title.textContent = heading;
    picker.hidden = false;
    form.hidden = true;
    rows.replaceChildren();
    add.hidden = true;
    request({ cmd: 'profile_list' });
  }

  function list(entries) {
    pending = false;
    dialog.removeAttribute('aria-busy');
    if (!dialog.open || incognito) return;
    rows.innerHTML = entries.map((entry) => {
      const here = entry.id === active.id;
      const hint = entry.id === 'default' ? `<small>${uiText('Открывает внешние ссылки')}</small>` : '';
      const name = esc(label(entry));
      const info = `${avatar(entry)}<span class="pf-info"><strong dir="auto" title="${name}">${name}</strong>${hint}</span>`;
      if (here) {
        const edit = uiText('Переименовать профиль');
        return `<div class="pf-row pf-current" aria-current="true">${info}<span class="pf-current-label">${uiText('Текущий')}</span><button class="ib" id="profileRename" title="${edit}" aria-label="${edit}">${icon('pen')}</button></div>`;
      }
      return `<button class="pf-row" data-profile="${esc(entry.id)}">${info}${icon('arrowR')}</button>`;
    }).join('');
    add.hidden = false;
  }

  function edit(renaming) {
    if (pending) return;
    rename = renaming;
    title.textContent = rename ? uiText('Переименовать профиль') : uiText('Новый профиль');
    picker.hidden = true;
    form.hidden = false;
    message('');
    input.value = rename ? label(active) : '';
    $('#profileHelp').textContent = rename ? uiText('Изменится только имя. Все данные останутся на месте.') : uiText('Новый профиль откроется в отдельном окне. У него будут свои вкладки, закладки, история и входы на сайты.');
    save.textContent = rename ? uiText('Сохранить') : uiText('Создать и открыть');
    save.disabled = !input.value.trim();
    input.focus();
    input.select();
  }

  function result(code) {
    pending = false;
    dialog.removeAttribute('aria-busy');
    if (!dialog.open) return;
    if (!code) { dialog.close(); return; }
    if (code === 'launch') showList();
    message(errors[code] || errors.storage);
    if (!form.hidden) input.focus();
  }

  button.addEventListener('click', () => {
    if (incognito || dialog.open || pending) return;
    setOverlay('profiles', true);
    dialog.showModal();
    showList();
  });
  rows.addEventListener('click', (e) => {
    const row = e.target.closest('button');
    if (row?.id === 'profileRename') edit(true);
    else if (row?.dataset.profile) request({ cmd: 'profile_open', id: row.dataset.profile });
  });
  add.addEventListener('click', () => edit(false));
  $('#profileBack').addEventListener('click', () => { if (!pending) showList(); });
  input.addEventListener('input', () => {
    save.disabled = !input.value.trim();
    message('');
  });
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const name = input.value.trim();
    if (!name || Array.from(name).length > 40) { message(errors.name); input.focus(); return; }
    request({ cmd: rename ? 'profile_rename' : 'profile_create', name });
  });
  $('#profileClose').addEventListener('click', () => dialog.close());
  dialog.addEventListener('click', (e) => {
    if (e.target !== dialog) return;
    const box = dialog.getBoundingClientRect();
    if (e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom) dialog.close();
  });
  dialog.addEventListener('close', () => {
    setOverlay('profiles', false);
    input.value = '';
    rows.replaceChildren();
  });
  return { current, list, result, isOpen: () => dialog.open };
}
