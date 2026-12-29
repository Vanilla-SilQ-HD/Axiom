// В WebView2 у расширения нет окна Chrome, в котором можно создать вкладку.
// Только главная страница окошка передаёт такие запросы своему окну Axiom.
(() => {
  if (window !== window.top || location.protocol !== 'chrome-extension:') return;
  const api = globalThis.chrome;
  if (!api?.runtime || !window.ipc || api.runtime.id !== location.hostname) return;
  const post = window.ipc.postMessage.bind(window.ipc);
  const root = api.runtime.getURL('/');
  const manifest = api.runtime.getManifest();
  const own = (url) => url.protocol === location.protocol && url.host === location.host
    && !url.username && !url.password;
  const resolve = (path, base = root) => {
    if (typeof path !== 'string' || !path) return null;
    try {
      const url = new URL(path, base);
      return own(url) || /^https?:$/.test(url.protocol) ? url : null;
    } catch { return null; }
  };
  const options = resolve(manifest.options_ui?.page || manifest.options_page);
  const send = (url, active) => {
    post(JSON.stringify({ axiomOpenTab: url.href, active }));
    // Вызов window.close() сразу после создания вкладки не должен обогнать
    // сообщение. WebView2 сохраняет порядок сообщений одного документа.
    window.close = () => post('close');
  };
  // window.open(url) и тут же window.close(): отдельное событие нового окна
  // может прийти уже после закрытия. Другие цели и запросы без жеста решает движок.
  const nativeOpen = window.open;
  window.open = function (path, target) {
    if (navigator.userActivation?.isActive && (!target || target === '_blank')) {
      const url = resolve(path, document.baseURI);
      if (url) {
        send(url, true);
        return null;
      }
    }
    return nativeOpen.apply(this, arguments);
  };
  const wrap = (object, method, handler) => {
    if (!object) return;
    const original = object[method];
    object[method] = function (...args) {
      const result = handler(...args);
      if (!result) return original?.apply(this, args);
      const { url, active, callback } = result;
      send(url, active);
      const tab = method === 'create' ? { url: url.href, active } : undefined;
      if (typeof callback === 'function') {
        queueMicrotask(() => tab ? callback(tab) : callback());
        return;
      }
      return Promise.resolve(tab);
    };
  };
  for (const tabs of new Set([api.tabs, globalThis.browser?.tabs])) {
    wrap(tabs, 'create', (properties, callback) => {
      const url = resolve(properties?.url);
      return url && { url, active: properties.active !== false, callback };
    });
  }
  if (options && own(options)) {
    for (const runtime of new Set([api.runtime, globalThis.browser?.runtime])) {
      wrap(runtime, 'openOptionsPage', (callback) => ({ url: options, active: true, callback }));
    }
    // Обычную ссылку на настройки тоже открываем в широкой вкладке. Остальные
    // переходы внутри расширения (например, меню) остаются в окошке.
    addEventListener('click', (event) => {
      if (event.defaultPrevented || !event.isTrusted || event.button !== 0) return;
      const a = event.target.closest?.('a[href]');
      if (!a || a.hasAttribute('download')) return;
      const url = resolve(a.href);
      if (!url || !own(url) || url.pathname !== options.pathname) return;
      event.preventDefault();
      send(url, true);
    });
  }
})();
