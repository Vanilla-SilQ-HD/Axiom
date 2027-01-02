'use strict';

// Учебный пример работает без профиля и сетевых запросов.
function silqoTour(root) {
  const t=(ru,en)=>uiLanguage==='en'?en:ru;
  const title=t('Ночь в обсерватории','Night at the observatory');
  const line=t('Встречаемся у главного входа в 21:00.','Meet at the main entrance at 21:00.');
  const task=t('Взять фотоаппарат','Pack the camera');
  const demo=t('Учебный пример. В вашем профиле ничего не изменится.',
    'Try this sample. It won’t change anything in your profile.');
  const tips=[
    t('Откройте план рядом со статьёй. Обе страницы останутся на виду.',
      'Open the plan beside the article to see both pages at once.'),
    t('Сохраните выделенную фразу. Цитата появится в материалах справа.',
      'Save the highlighted sentence to the materials on the right.'),
    t('Отметьте задачу в плане, чтобы завершить подготовку к поездке.',
      'Check off the task in the plan to finish preparing for the trip.'),
    !features.active.tools||!features.active.projects?
      t('Готово! Для работы с проектами и цитатами включите их в разделе «Настройки → Возможности».',
        'Ready! To use projects and quotes, enable them in Settings → Features.'):
    t('Готово! Открывайте проекты и материалы через кнопку «Поиск и команды».',
      'Ready! Find projects and materials under Search and commands.')
  ];
  root.classList.add('tour');
  root.setAttribute('aria-label',t('Знакомство с Silqo','Try Silqo'));
  root.innerHTML=`
    <h2>${t('Попробуйте Silqo','Try Silqo')}</h2>
    <div class="tour-caption">${demo}</div>
    <div class="tour-window">
      <div class="tour-tabs"><span>${icon('globe')} ${t('Афиша','Events')}</span><span class="tour-other">${icon('work')} ${t('Мой план','My plan')}</span></div>
      <div class="tour-pages">
        <article>
          <div class="tour-sky" aria-hidden="true"><i></i><b>✧</b><span>✦</span></div>
          <h3>${title}</h3>
          <p>${t('Суббота, 12 августа.','Saturday, 12 August.')} <mark>${line}</mark></p>
          <button type="button" class="btn primary tour-open">${icon('split')} ${t('Открыть план рядом','Open plan beside')}</button>
          <button type="button" class="btn primary tour-save">${icon('compose')} ${t('Сохранить цитату','Save quote')}</button>
        </article>
        <aside class="tour-other">
          <h3>${t('План поездки','Trip plan')}</h3>
          <label><input type="checkbox" disabled> ${task}</label>
          <small>${t('Материалы','Materials')}</small>
          <blockquote>${line}</blockquote>
          <div class="tour-empty">${t('Здесь появится цитата','Your quote will appear here')}</div>
        </aside>
      </div>
    </div>
    <div class="tour-foot"><span role="status" aria-live="polite"></span>
      <button class="btn ghost" type="button" data-again>${t('Повторить','Try again')}</button>
    </div>`;
  const $=s=>root.querySelector(s);
  function stage(n) {
    root.dataset.stage=n;
    $('[role=status]').textContent=n+' / 3  ·  '+tips[n];
    const check=$('input');
    check.disabled=n<2;
    check.checked=n===3;
    if(n===1)$('.tour-save').focus();
    else if(n===2)check.focus();
  }
  $('.tour-open').onclick=()=>stage(1);
  $('.tour-save').onclick=()=>stage(2);
  $('input').onchange=e=>stage(e.target.checked?3:2);
  $('[data-again]').onclick=()=>{stage(0);$('.tour-open').focus();};
  stage(0);
}

function repeatTour(setOverlay) {
  const box=document.createElement('dialog');
  box.id='silqoTour';
  const page=document.createElement('section'),done=document.createElement('button');
  done.type='button';
  done.className='btn primary';
  done.textContent=uiLanguage==='en'?'Close':'Закрыть';
  silqoTour(page);
  box.append(page,done);
  box.setAttribute('aria-label',page.getAttribute('aria-label'));
  done.onclick=()=>box.close();
  box.onclose=()=>{setOverlay('tour',false);box.remove();};
  document.body.append(box);
  setOverlay('tour',true);
  box.showModal();
}
