'use strict';

const linux = /linux/i.test(navigator.userAgent) && !/android/i.test(navigator.userAgent);
document.querySelector('[data-os="win"]').hidden = linux;
document.querySelector('[data-os="linux"]').hidden = !linux;

const picture = document.getElementById('picture');
const screenImage = picture.querySelector('img');
const topics = document.querySelectorAll('.topics details');
for (const topic of topics) {
  topic.addEventListener('toggle', () => {
    if (!topic.open) return;
    for (const other of topics) if (other !== topic) other.open = false;
    screenImage.src = picture.href = topic.dataset.image;
    screenImage.alt = topic.querySelector('summary').textContent;
  });
}
const viewer = document.querySelector('dialog');
if (viewer.showModal) {
  for (const link of document.querySelectorAll('[data-view]')) {
    link.addEventListener('click', event => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
      event.preventDefault();
      const image = viewer.querySelector('img');
      image.src = link.href;
      image.alt = link.querySelector('img').alt;
      viewer.showModal();
    });
  }
  viewer.querySelector('button').addEventListener('click', () => viewer.close());
  viewer.addEventListener('click', event => {
    if (event.target === viewer) viewer.close();
  });
}
for (const link of document.querySelectorAll('.languages a')) {
  link.addEventListener('click', () => { link.hash = location.hash; });
}
