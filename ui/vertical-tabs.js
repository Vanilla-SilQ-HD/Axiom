// Поиск и ширина принадлежат интерфейсу. Фильтр не меняет порядок вкладок
// и не раскрывает группы в модели: при очистке всё возвращается на место.
function createVerticalTabs(ax) {
  const app = document.getElementById('app');
  const box = document.getElementById('sideFind');
  const query = document.getElementById('sideQuery');
  const count = document.getElementById('sideCount');
  const clear = document.getElementById('sideClear');
  const grip = document.getElementById('sideGrip');
  let drag = null;
  let previous = 'one';
  let matches = [];
  let selected = 0;
  let instant = false;

  function configure(a) {
    if (a.layout === 'one' || a.layout === 'two') previous = a.layout;
    app.dataset.side = a.sidePosition === 'right' ? 'right' : 'left';
    app.dataset.density = ['compact', 'roomy'].includes(a.sideDensity) ? a.sideDensity : 'normal';
    box.hidden = a.layout !== 'side' || a.sideFilter === false;
    if (box.hidden && query.value) reset();
    if (!drag) width(a.sideWidth);
  }

  function width(px) {
    const value = Math.max(228, Math.min(420, Math.round(+px || 228)));
    app.style.setProperty('--tab-width', value + 'px');
    grip.setAttribute('aria-valuenow', value);
    return value;
  }
  function finish(cancel) {
    if (!drag) return;
    const value = cancel ? drag.start : +grip.getAttribute('aria-valuenow');
    drag = null;
    app.classList.remove('resizing-tabs');
    if (cancel) width(value);
    else ax.setA('sideWidth', value);
  }
  const direction = () => app.dataset.side === 'right' ? -1 : 1;
  grip.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || drag) return;
    event.preventDefault();
    grip.setPointerCapture(event.pointerId);
    drag = { start: document.getElementById('side').offsetWidth, x: event.clientX, id: event.pointerId };
    app.classList.add('resizing-tabs');
  });
  grip.addEventListener('pointermove', (event) => {
    if (event.pointerId === drag?.id) width(drag.start + direction() * (event.clientX - drag.x));
  });
  grip.addEventListener('pointerup', (event) => { if (event.pointerId === drag?.id) finish(false); });
  grip.addEventListener('lostpointercapture', (event) => { if (event.pointerId === drag?.id) finish(true); });
  grip.addEventListener('dblclick', () => ax.setA('sideWidth', 228));
  grip.addEventListener('keydown', (event) => {
    const step = event.shiftKey ? 32 : 8;
    const change = { ArrowLeft: -step, ArrowRight: step }[event.key];
    if (!change && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    ax.setA('sideWidth', width(change ? +grip.getAttribute('aria-valuenow') + direction() * change : event.key === 'Home' ? 228 : 420));
  });

  function filter(tabs, groups, shown) {
    const q = query.value.trim().toLocaleLowerCase();
    clear.hidden = !query.value;
    if (!q) {
      count.textContent = '';
      matches = [];
      return null;
    }
    const ids = new Set();
    const groupIds = new Set();
    for (const t of tabs) {
      if (!shown(t)) continue;
      const name = groups.get(t.group)?.name;
      if (![t.title, t.url, name].some((s) => s && s.toLocaleLowerCase().includes(q))) continue;
      ids.add(t.id);
      if (t.group != null) groupIds.add(t.group);
    }
    matches = [...ids];
    if (selected >= matches.length) selected = 0;
    count.textContent = matches.length ? (selected + 1) + '/' + matches.length : '0';
    if (instant) requestAnimationFrame(() => document.querySelector('#tablist .side-picked')?.scrollIntoView({ block: 'nearest' }));
    instant = false;
    return { ids, groupIds, current: matches[selected] };
  }
  function find() {
    selected = 0;
    instant = true;
    ax.renderTabs();
  }
  function reset() { query.value = ''; find(); }
  query.addEventListener('input', find);
  clear.addEventListener('click', () => { reset(); query.focus(); });
  query.addEventListener('keydown', (event) => {
    if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return;
    if (!['Escape', 'Enter', 'ArrowDown', 'ArrowUp'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === 'Escape') { reset(); query.blur(); return; }
    if (!matches.length) return;
    if (event.key === 'Enter') {
      const id = matches[selected];
      reset();
      query.blur();
      ax.send({ cmd: 'activate_tab', id });
      return;
    }
    selected = (selected + (event.key === 'ArrowDown' ? 1 : -1) + matches.length) % matches.length;
    instant = true;
    ax.renderTabs();
  });
  function chosen() { if (query.value) reset(); }
  return { configure, filter, filtering:()=>!!query.value, chosen, toggle: () => ax.setA('layout', app.dataset.layout === 'side' ? previous : 'side') };
}
