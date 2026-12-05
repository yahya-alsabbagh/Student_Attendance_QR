import { $, refreshInfo, toast } from './core.js';
import * as lecture from './lecture.js';
import * as course from './course.js';
import * as settings from './settings.js';

let current = 'lecture';

async function show(view) {
  if (current === 'lecture') lecture.onLeaveView();
  if (current === 'settings') settings.leave();
  current = view;
  document.querySelectorAll('#tabs button').forEach((b) => b.classList.toggle('active', b.dataset.view === view));
  document.querySelectorAll('.view').forEach((v) => { v.hidden = v.id !== 'view-' + view; });
  await refreshInfo();
  if (view === 'lecture') { lecture.onEnterView(); if (!lecture.isScanning()) lecture.render(); }
  if (view === 'course') await course.render();
  if (view === 'settings') settings.render();
}

document.querySelectorAll('#tabs button').forEach((b) => b.addEventListener('click', () => show(b.dataset.view)));
course.setOnChanged(() => { if (!lecture.isScanning()) lecture.render(); });

window.addEventListener('error', (e) => toast('خطأ غير متوقع: ' + e.message, 'bad', 6000));
window.addEventListener('unhandledrejection', (e) => toast('خطأ: ' + (e.reason?.message || e.reason), 'bad', 6000));

(async () => {
  await refreshInfo();
  lecture.render();
})();
