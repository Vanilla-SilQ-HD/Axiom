'use strict';

const TK_MB = 1024 * 1024;
const TK_GB = TK_MB * 1024;
const tkNum = (n, digits) => n.toLocaleString(uiLocale, { minimumFractionDigits: digits, maximumFractionDigits: digits });
// Число и единица отдельно: крупная цифра и мелкая единица в сводке.
function tkMemParts(bytes) {
  const b = Math.max(0, +bytes || 0);
  if (b >= TK_GB) return [tkNum(b / TK_GB, b >= 10 * TK_GB ? 1 : 2), uiText('ГБ')];
  const mb = b / TK_MB;
  return [mb < 10 ? tkNum(mb, 1) : tkNum(Math.round(mb), 0), uiText('МБ')];
}
const tkMem = (bytes) => tkMemParts(bytes).join(' ');
const tkInternal = (t) => String(t?.url || '').startsWith('silqo://');

// Плашка памяти во вкладке под курсором: навели на вкладку — через секунду в ней
// появляется, сколько она занимает. Карточку поверх страницы не рисуем: страница —
// отдельное окно над интерфейсом, под карточкой её пришлось бы подменять снимком.
function createTabMem(ax) {
  const DELAY = 900;
  // Пробежали мышью по вкладкам — не спрашиваем: замер просим, только задержавшись.
  const PREFETCH = 250;
  const strip = document.getElementById('tablist');
  let el = null;
  let id = null;
  let showTimer = 0;
  let askTimer = 0;
  let poll = 0;
  let on = false;

  // Сохраняем только число для вкладки под курсором, без снимка всех процессов.
  let memory;
  function current() {
    const t = ax.tabById(id);
    if (!el?.isConnected || !t || tkInternal(t) || !activity.visible()) {
      hide();
      return null;
    }
    return t;
  }
  function paint() {
    if (!el) return;
    const t = current();
    if (!t || !on) return;
    const pill = el.querySelector('.tmem');
    if (!pill) { hide(); return; }
    if (t.sleeping) {
      clearInterval(poll);
      poll = 0;
      memory = undefined;
    } else if (!poll) {
      poll = setInterval(ask, activity.saving() ? 3000 : 1000);
    }
    const label = t.sleeping ? uiText('спит') : memory == null ? '…' : tkMem(memory);
    if (pill.textContent !== label) pill.textContent = label;
    pill.classList.toggle('wait', label === '…');
    el.classList.add('mem');
  }
  function onData(v) {
    if (!el) return;
    const t = current();
    if (!t || t.sleeping) return;
    if (!v.per_tab) { hide(); return; }
    memory = v.tabs?.find(x => x.id === id)?.memory;
    paint();
  }
  function ask() {
    const t = current();
    if (t && !t.sleeping) ax.send({ cmd: 'tasks' });
    else if (t) paint();
  }
  function show() {
    on = true;
    paint();
  }
  function hide() {
    clearTimeout(showTimer);
    clearTimeout(askTimer);
    clearInterval(poll);
    poll = 0;
    memory = undefined;
    on = false;
    if (el) el.classList.remove('mem');
    el = null;
    id = null;
  }
  function enter(tabEl) {
    if (!activity.visible() || tabEl === el) return;
    const was = on;
    hide();
    el = tabEl;
    id = +tabEl.dataset.id;
    const t = current();
    if (!t) return;
    // Плашка уже на соседней вкладке — переезжает сразу, без новой задержки.
    if (was) { ask(); show(); return; }
    if (!t.sleeping) askTimer = setTimeout(ask, PREFETCH);
    showTimer = setTimeout(show, DELAY);
  }
  strip.addEventListener('pointerover', (e) => {
    const t = e.target.closest('.tab');
    if (t && !t.classList.contains('out') && e.pointerType !== 'touch') enter(t);
  });
  strip.addEventListener('pointerout', (e) => {
    const to = e.relatedTarget?.closest?.('.tab');
    if (!to || !strip.contains(to)) hide();
  });
  // Клик, перетаскивание и колесо — не до плашки.
  strip.addEventListener('pointerdown', hide);
  addEventListener('blur', hide);
  activity.watch(hide);

  return { onData, sync: paint };
}
