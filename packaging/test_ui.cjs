// Execute the same RU/EN dictionary as the WebView, with no user profile or network.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');
const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const list = (dir, ext) => fs.readdirSync(path.join(root, dir))
  .filter(name => name.endsWith(ext)).map(name => dir + '/' + name);

function language(lang) {
  const document = {
    documentElement: {},
    createTreeWalker: () => ({ nextNode: () => false }),
    querySelectorAll: () => [],
  };
  const ctx = { URLSearchParams, location: { search: '?lang=' + lang }, document, NodeFilter: { SHOW_TEXT: 4 } };
  vm.runInNewContext(read('ui/i18n.js'), ctx);
  assert.equal(document.documentElement.lang, lang);
  return ctx;
}

test('English captions and native notifications have a translation', () => {
  const en = language('en');
  const missing = new Set();
  for (const file of list('ui', '.js')) {
    if (file === 'ui/i18n.js') continue;
    for (const [, , source] of read(file).matchAll(/\buiText\((['"])([^'"\r\n]+)\1\)/g)) {
      if (/[а-яё]/iu.test(source) && en.uiText(source) === source) missing.add(source);
    }
  }
  for (const file of ['src/app.rs', ...list('src/app', '.rs')]) {
    for (const [, source] of read(file).matchAll(/\btext:\s*"([^"\\\n]+)"/g)) {
      if (/[а-яё]/iu.test(source) && en.uiNotice(source) === source) missing.add(source);
    }
  }
  assert.deepEqual([...missing], []);
});

test('Notice translation preserves user text and filenames', () => {
  const en = language('en');
  const ru = language('ru');
  const filename = 'Снимок страницы №7.png';
  assert.equal(en.uiNotice('Скачано: ' + filename), 'Downloaded: ' + filename);
  assert.equal(en.uiNotice('Скачивается ' + filename), 'Downloading ' + filename);
  assert.equal(ru.uiNotice('Скачивается ' + filename), 'Скачивается ' + filename);
  assert.equal(en.uiText(filename), filename);
  assert.equal(en.uiNotice('сервер вернул HTTP 502'), 'The server returned HTTP 502');
  assert.match(en.uiNotice('SHA256SUMS.txt и контрольная сумма GitHub не совпали'), /GitHub checksum/);
  assert.equal(en.uiNotice(''), '');
});
