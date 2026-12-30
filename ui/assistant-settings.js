'use strict';

// Настройки API отделены от общих настроек и от индекса команд помощника.
function agentError(code) {
  const errors = {
    net: uiText('Сервер не отвечает. Проверьте адрес и подключение.'),
    slow: uiText('Сервер ограничил число запросов. Попробуйте позже.'),
    auth: uiText('Сервер отклонил ключ или отказал в доступе.'),
    url: uiText('Укажите адрес HTTPS или локальный адрес HTTP.'),
    model: uiText('Укажите ID модели без пробелов.'),
    key: uiText('Проверьте ключ API. В нём не должно быть пробелов и переносов строк.'),
    missing: uiText('Введите ключ заново и сохраните настройки.'),
    not_found: uiText('Проверьте адрес API и ID модели. Список моделей может быть недоступен.'),
    no_models: uiText('Список пуст. Введите ID модели вручную.'),
    storage: uiText('Системное хранилище недоступно. Введите ключ и снимите флажок запоминания.'),
    write: uiText('Не удалось сохранить настройки в профиле.'),
    changed: uiText('Подключение изменилось. Проверьте настройки и повторите запрос.'),
    off: uiText('ИИ в помощнике выключен.'),
    bad: uiText('Запрос отклонён. Проверьте совместимость модели с Chat Completions.'),
    too_big: uiText('Запрос или ответ слишком большой.'),
    commands: uiText('Управление браузером выключено в настройках помощника.'),
    tabs: uiText('Для этого действия разрешите передачу названий вкладок в настройках помощника.'),
  };
  return errors[code] || uiText('Не удалось прочитать ответ API.');
}

function createAssistantSettings(ax) {
  const $ = (selector) => document.querySelector(selector);
  const preset = { openai: 'https://api.openai.com/v1', ollama: 'http://127.0.0.1:11434/v1' };
  let saved = { revision: 0, url: '', model: '', key_state: 'none', commands: false, share_tabs: false };
  let reuse = false;
  let missing = false;
  let formVersion = 0;
  let seq = Math.floor(Math.random() * 0x7fffffff);
  const waiting = new Map();
  const enabled = () => !ax.incognito && !!ax.B.helper_ai && !!saved.model;
  const hasKey = () => ['saved', 'session'].includes(saved.key_state);
  const state = () => saved;

  function request(cmd, data) {
    if (ax.incognito || !ax.B.helper_ai) return Promise.resolve({ error: 'off' });
    return new Promise((resolve) => {
      const id = ++seq;
      const timer = setTimeout(() => { waiting.delete(id); resolve({ error: 'net' }); }, 70000);
      waiting.set(id, (m) => { clearTimeout(timer); resolve(m); });
      ax.send({ cmd, id, revision: saved.revision, ...data });
    });
  }
  function reply(m) {
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  }

  function html() {
    if (ax.incognito) return '';
    return `<fieldset class="agent-form" id="agentForm" hidden>
      <div class="agent-pair">
        <label>${uiText('Провайдер')}<select id="agentPreset">
          <option value="custom">${uiText('Свой сервер')}</option>
          <option value="openai">OpenAI</option><option value="ollama">Ollama</option>
        </select></label>
        <label>${uiText('Адрес API')}<input id="agentUrl" type="text" spellcheck="false" autocomplete="off" placeholder="https://example.com/v1" maxlength="1024"></label>
      </div>
      <div class="agent-line">
        <label>${uiText('Ключ API')}<input id="agentKey" type="password" maxlength="2048" spellcheck="false" autocomplete="off"></label>
        <button class="btn" type="button" id="agentForget" hidden>${uiText('Без ключа')}</button>
      </div>
      <div class="agent-line">
        <label><span>${uiText('Модель')}</span>
          <input id="agentModel" type="text" spellcheck="false" autocomplete="off" placeholder="${uiText('Введите ID модели')}" maxlength="256">
          <select id="agentModels" hidden></select>
        </label>
        <button class="btn" type="button" id="agentLoad">${uiText('Загрузить модели')}</button>
      </div>
      <label class="agent-check">${uiText('Запомнить ключ на этом устройстве')}<input class="tg" id="agentRemember" type="checkbox"></label>
      <label class="agent-check">${uiText('Разрешить модели управлять вкладками и менять настройки')}<input class="tg" id="agentCommands" type="checkbox"></label>
      <label class="agent-check" hidden>${uiText('По запросу модели передавать названия вкладок и домены сайтов')}<input class="tg" id="agentTabs" type="checkbox"></label>
      <div class="agent-foot">
        <button class="btn primary" type="button" id="agentSave">${uiText('Сохранить')}</button>
        <small role="status" id="agentStatus"></small>
      </div>
    </fieldset>`;
  }
  function status(text, error = false) {
    const node = $('#agentStatus');
    node.textContent = text;
    node.classList.toggle('bad', error);
  }
  function keyHint() {
    const field = $('#agentKey');
    field.placeholder = reuse ? uiText('Ключ задан. Введите новый для замены') : uiText('Если сервер требует авторизацию');
    $('#agentForget').hidden = !reuse && !missing && !field.value;
    $('#agentRemember').disabled = !reuse && !field.value;
  }
  function syncCommands() {
    const allowed = $('#agentCommands').checked;
    const tabs = $('#agentTabs');
    tabs.closest('label').hidden = !allowed;
    if (!allowed) tabs.checked = false;
  }
  function manual() {
    $('#agentModel').hidden = false;
    $('#agentModels').hidden = true;
    $('#agentModels').replaceChildren();
  }
  function restore() {
    if (!$('#agentForm')) return;
    $('#agentPreset').value = Object.keys(preset).find((key) => preset[key] === saved.url) || 'custom';
    $('#agentUrl').value = saved.url;
    $('#agentModel').value = saved.model;
    $('#agentKey').value = '';
    $('#agentRemember').checked = saved.key_state === 'saved';
    $('#agentCommands').checked = saved.commands;
    $('#agentTabs').checked = saved.share_tabs;
    syncCommands();
    formVersion++;
    reuse = hasKey();
    missing = saved.key_state === 'missing';
    manual();
    keyHint();
    if (missing) status(agentError('missing'), true);
    else if (saved.key_state === 'session') status(uiText('Ключ действует до закрытия Silqo.'));
    else if (saved.key_state === 'saved') status(uiText('Ключ сохранён с системной защитой.'));
    else if (saved.model) status(uiText('Подключение без ключа.'));
    else status(uiText('Нужен API Chat Completions. HTTP доступен только на этом компьютере.'));
  }
  function configure(m) {
    if (ax.incognito) return;
    saved = m.config;
    restore();
    sync();
  }
  function sync() {
    const form = $('#agentForm');
    if (!form) return;
    form.hidden = !ax.B.helper_ai;
    if (form.hidden && $('#agentKey').value) restore();
  }
  function clearKey() {
    reuse = false;
    missing = false;
    $('#agentKey').value = '';
    $('#agentRemember').checked = false;
    keyHint();
  }
  function bind() {
    const form = $('#agentForm');
    if (!form) return;
    restore();
    const changed = () => status(uiText('Изменения вступят в силу после сохранения.'));
    const changeUrl = () => {
      clearKey();
      $('#agentCommands').checked = false;
      syncCommands();
      manual();
      changed();
    };
    $('#agentPreset').addEventListener('change', (e) => {
      $('#agentUrl').value = preset[e.target.value] || '';
      $('#agentModel').value = '';
      changeUrl();
      if (!$('#agentUrl').value) $('#agentUrl').focus();
    });
    $('#agentUrl').addEventListener('input', () => { $('#agentPreset').value = 'custom'; changeUrl(); });
    $('#agentKey').addEventListener('input', () => { reuse = false; keyHint(); changed(); });
    $('#agentForget').addEventListener('click', () => { clearKey(); changed(); });
    $('#agentModels').addEventListener('change', (e) => {
      $('#agentModel').value = e.target.value;
      if (!e.target.value) { manual(); $('#agentModel').focus(); }
      changed();
    });
    $('#agentCommands').addEventListener('change', syncCommands);
    form.addEventListener('input', changed);
    $('#agentSave').addEventListener('click', () => submit(false));
    $('#agentLoad').addEventListener('click', () => submit(true));
  }
  async function submit(models) {
    const form = $('#agentForm');
    if (form.disabled || form.hidden) return;
    const url = $('#agentUrl').value.trim();
    const model = $('#agentModel').value.trim();
    const key = $('#agentKey').value.trim();
    if (!url || (!models && !model)) {
      status(!url ? agentError('url') : agentError('model'), true);
      $(!url ? '#agentUrl' : '#agentModel').focus();
      return;
    }
    if (missing && !key) {
      status(agentError('missing'), true);
      $('#agentKey').focus();
      return;
    }
    const size = (s) => new TextEncoder().encode(s).length;
    if (size(url) > 1024 || size(model) > 256 || size(key) > 2048) {
      status(agentError('too_big'), true);
      return;
    }
    const version = formVersion;
    const edit = {
      url, model, key, reuse: reuse && !key, remember: $('#agentRemember').checked,
      commands: $('#agentCommands').checked, share_tabs: $('#agentTabs').checked,
    };
    form.disabled = true;
    status(models ? uiText('Загружаю список моделей…') : uiText('Сохраняю подключение…'));
    const m = await request('agent_configure', { edit, models });
    form.disabled = false;
    if (models && version !== formVersion) return;
    if (m.error) {
      status(agentError(m.error), true);
    } else if (models) {
      const list = $('#agentModels');
      list.replaceChildren(...m.reply.map((id) => new Option(id, id)), new Option(uiText('Ввести ID вручную'), ''));
      if (m.reply.includes(model)) list.value = model;
      $('#agentModel').value = list.value;
      $('#agentModel').hidden = true;
      list.hidden = false;
      status(uiText('Выберите модель и сохраните настройки.'));
      list.focus();
    } else {
      restore();
      ax.toast(uiText('Настройки помощника сохранены'));
    }
  }
  return { state, enabled, html, bind, sync, restore, configure, request, reply };
}
