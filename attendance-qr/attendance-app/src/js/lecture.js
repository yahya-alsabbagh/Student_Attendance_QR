// شاشة المحاضرة: الإعداد ثم المسح
import { $, h, invoke, app, refreshInfo, toast, modal, confirmBox, todayStr, sound, Scanner } from './core.js';

const root = () => $('#view-lecture');
let session = null;          // SessionView الحالية
let scanner = null;
let syncTimer = null, stateTimer = null;
let lastText = '', lastTextAt = 0;
let busy = false;            // معالجة مسح جارية
let flashTimer = null;

export function render() {
  const el = root();
  el.replaceChildren();
  if (!app.info.course) {
    el.append(h('div', { class: 'banner warn' },
      h('div', null, h('b', null, 'لا يوجد ملف كورس مفتوح. '), 'افتح كورسًا أو أنشئ واحدًا من تبويب «الكورس والطلاب».')));
    return;
  }
  setScanning(!!session);
  if (session) renderScan(el); else renderSetup(el);
}

// ═════════════════════ الإعداد ═════════════════════

function renderSetup(el) {
  const course = app.info.course;
  const settings = course.settings;

  // جلسات لم تُنهَ (انقطاع سابق)
  for (const s of app.info.active_sessions) {
    el.append(h('div', { class: 'banner warn' },
      h('div', null, h('b', null, 'توجد جلسة لم تُنهَ: '), `${s.subject} – ${s.kind} / الأسبوع ${s.week} / ${s.date} (${s.present} حاضر)`),
      h('div', { class: 'toolbar' },
        h('button', { class: 'btn sm', onclick: () => resume(s) }, 'متابعة الجلسة'),
        h('button', { class: 'btn sm ghost', onclick: () => finish(s, true) }, 'إنهاؤها وكتابتها'))));
  }
  if (app.info.pending > 0) {
    el.append(h('div', { class: 'banner info' }, h('div', null, `يوجد ${app.info.pending} عنصر محفوظ محليًا ينتظر الكتابة في Excel. سيُكتب تلقائيًا عند أول مزامنة.`),
      h('button', { class: 'btn sm ghost', onclick: async () => { const r = await invoke('sync_now'); toast(r.locked ? 'أغلق ملف Excel لنكمل الحفظ' : 'تمت المزامنة', r.locked ? 'warn' : 'ok'); await refreshInfo(); render(); } }, 'مزامنة الآن')));
  }

  const picked = new Set();
  const subjectSel = h('select', { id: 'subjectSel' });
  const kindBox = h('div', { class: 'seg' });
  const weekIn = h('input', { type: 'number', min: 1, value: 1 });
  const weekHint = h('span', { class: 'hint' });
  const dateIn = h('input', { type: 'date', value: todayStr() });
  const startBtn = h('button', { class: 'btn gold lg', disabled: true }, 'بدء التسجيل');
  const paperBtn = h('button', { class: 'btn ghost lg', disabled: true }, 'إدخال حضور سابق من ورقة');
  const note = h('div', { class: 'hint mt' });

  // الشعب مجمّعة: قسم ← مرحلة ← دوام
  const sectionsBox = h('div');
  const depts = [...new Set(settings.sections.map((s) => s.dept))];
  for (const d of depts) {
    const box = h('div', { class: 'dept' }, h('h3', null, d));
    const stages = [...new Set(settings.sections.filter((s) => s.dept === d).map((s) => s.stage))];
    for (const st of stages) {
      const row = h('div', { class: 'stage-row' }, h('div', { class: 'st' }, 'المرحلة ' + st));
      for (const sec of settings.sections.filter((s) => s.dept === d && s.stage === st)) {
        const cnt = course.sections.find((x) => x.sheet === sec.sheet)?.count ?? 0;
        const cb = h('input', { type: 'checkbox', value: sec.sheet, onchange: () => { cb.checked ? picked.add(sec.sheet) : picked.delete(sec.sheet); onPick(); } });
        row.append(h('label', { class: 'pick' }, cb, sec.shift, h('span', { class: 'n' }, `(${cnt} طالب)`)));
      }
      box.append(row);
    }
    sectionsBox.append(box);
  }

  function blocksOf() {
    // مادة × نوع تُدرَّس في كل الشعب المؤشَّرة (الاشتراك، لأن المحاضرة المدموجة واحدة)
    const sel = [...picked];
    if (!sel.length) return [];
    return settings.blocks.filter((b) => sel.every((s) => !b.sections.length || b.sections.includes(s)));
  }

  function onPick() {
    const blocks = blocksOf();
    const subjects = [...new Set(blocks.map((b) => b.subject))];
    const prev = subjectSel.value;
    subjectSel.replaceChildren(...subjects.map((s) => h('option', { value: s }, s)));
    if (subjects.includes(prev)) subjectSel.value = prev;
    note.textContent = picked.size && !subjects.length ? 'لا توجد مادة مشتركة بين الشعب المؤشَّرة.' : '';
    onSubject();
  }

  function onSubject() {
    const kinds = [...new Set(blocksOf().filter((b) => b.subject === subjectSel.value).map((b) => b.kind))];
    const prev = kindBox.querySelector('input:checked')?.value;
    kindBox.replaceChildren(...kinds.map((k) => h('label', null, h('input', { type: 'radio', name: 'kind', value: k, checked: k === (kinds.includes(prev) ? prev : kinds[0]), onchange: onKind }), k)));
    onKind();
  }

  async function onKind() {
    const kind = kindBox.querySelector('input:checked')?.value;
    startBtn.disabled = paperBtn.disabled = !(picked.size && subjectSel.value && kind);
    if (!kind || !subjectSel.value) { weekHint.textContent = ''; return; }
    try {
      const n = await invoke('suggest_week', { subject: subjectSel.value, kind });
      weekIn.value = n;
      weekHint.textContent = `المقترح تلقائيًا: ${n}`;
    } catch (e) { weekHint.textContent = ''; }
  }
  subjectSel.addEventListener('change', onSubject);

  startBtn.addEventListener('click', async () => {
    const kind = kindBox.querySelector('input:checked').value;
    const p = { date: dateIn.value, week: parseInt(weekIn.value, 10), subject: subjectSel.value, kind, sheets: [...picked] };
    try {
      const clash = await invoke('session_clash', { p });
      if (clash) { askClash(clash, p); return; }
      await resume(await invoke('start_session', { p }));
    } catch (e) { toast(e.message, 'bad', 6000); }
  });

  paperBtn.addEventListener('click', () => {
    const kind = kindBox.querySelector('input:checked')?.value;
    if (!picked.size || !subjectSel.value || !kind) return;
    openPaper({ date: dateIn.value, week: parseInt(weekIn.value, 10), subject: subjectSel.value, kind, sheets: [...picked] });
  });

  el.append(
    h('div', { class: 'card' },
      h('header', null, h('h2', null, '1. الشعبة أو الشعب'), h('span', { class: 'hint' }, 'أشّر أكثر من شعبة عند دمج المحاضرة')),
      h('div', { class: 'body' }, sectionsBox)),
    h('div', { class: 'card' },
      h('header', null, h('h2', null, '2. المحاضرة')),
      h('div', { class: 'body' },
        h('div', { class: 'row' },
          h('div', { class: 'col grow' }, h('label', { class: 'f' }, 'المادة'), subjectSel),
          h('div', { class: 'col' }, h('label', { class: 'f' }, 'النوع'), kindBox),
          h('div', { class: 'col' }, h('label', { class: 'f' }, 'رقم الأسبوع'), h('div', { class: 'row', style: 'gap:8px;align-items:center' }, weekIn, weekHint)),
          h('div', { class: 'col' }, h('label', { class: 'f' }, 'التاريخ'), dateIn)),
        note)),
    h('div', { class: 'row', style: 'gap:12px' }, startBtn, paperBtn),
    historyCard());
}

// ═════════════════════ حضور من ورقة ═════════════════════

async function openPaper(p) {
  let students;
  try { students = await invoke('list_students', { sheets: p.sheets }); }
  catch (e) { toast(e.message, 'bad', 6000); return; }
  if (!students.length) { toast('لا يوجد طلاب في الشعب المؤشَّرة بعد. حدّث الطلاب من الفورم أولًا', 'warn', 6000); return; }
  const labels = Object.fromEntries(app.info.course.sections.map((x) => [x.sheet, x.label]));
  const checked = new Set();                         // مفتاح: الشعبة|الإيميل
  const key = (s) => s.sheet + '|' + s.email;
  const counter = h('span', { class: 'hint' });
  const q = h('input', { type: 'search', placeholder: 'ابحث بالاسم…', style: 'width:100%' });
  const list = h('div', { class: 'paper-list' });
  const norm = (t) => t.replace(/[\u064B-\u0652\u0640]/g, '').replace(/[أإآٱ]/g, 'ا').replace(/ى/g, 'ي').replace(/ة/g, 'ه').replace(/\s+/g, '');

  function update() { counter.textContent = `المؤشَّر حاضرًا: ${checked.size} من ${students.length}`; }
  function draw() {
    const term = norm(q.value);
    const rows = [];
    for (const sheet of p.sheets) {
      const mine = students.filter((s) => s.sheet === sheet && (!term || norm(s.name).includes(term)));
      if (!mine.length) continue;
      if (p.sheets.length > 1) rows.push(h('div', { class: 'paper-sec' }, labels[sheet] || sheet));
      mine.forEach((s, i) => {
        const cb = h('input', { type: 'checkbox', checked: checked.has(key(s)), onchange: () => { cb.checked ? checked.add(key(s)) : checked.delete(key(s)); update(); } });
        rows.push(h('label', { class: 'paper-row' }, cb, h('span', { class: 'n' }, String(i + 1)), h('span', null, s.name)));
      });
    }
    list.replaceChildren(...(rows.length ? rows : [h('div', { class: 'hint' }, 'لا نتائج')]));
  }
  const visible = () => { const t = norm(q.value); return students.filter((s) => !t || norm(s.name).includes(t)); };
  q.addEventListener('input', draw);

  const body = h('div', null,
    h('p', { class: 'hint' }, `${p.subject} – ${p.kind} | الأسبوع ${p.week} | ⁦${p.date}⁩. أشّر من حضر في ورقتك ثم احفظ.`),
    q,
    h('div', { class: 'row', style: 'gap:8px;align-items:center;margin:8px 0' },
      h('button', { class: 'btn sm ghost', onclick: () => { visible().forEach((s) => checked.add(key(s))); draw(); update(); } }, 'تحديد الظاهرين'),
      h('button', { class: 'btn sm ghost', onclick: () => { checked.clear(); draw(); update(); } }, 'إلغاء التحديد'),
      counter),
    list);

  async function save(close) {
    if (!checked.size) { toast('أشّر طالبًا واحدًا على الأقل', 'warn'); return; }
    try {
      const clash = await invoke('session_clash', { p });
      if (clash) {
        if (!(await confirmBox('محاضرة مسجّلة مسبقًا', `«${clash.subject} – ${clash.kind}» الأسبوع ${clash.week} مسجّلة فيها ${clash.present} حاضر. هل تحذفها وتستبدلها بما أشّرتَه الآن؟`, 'نعم، استبدلها', true))) return;
        await invoke('delete_session', { sessionId: clash.id });
        await invoke('sync_now');
      }
      const present = students.filter((s) => checked.has(key(s))).map((s) => ({ sheet: s.sheet, email: s.email }));
      await invoke('paper_session', { p, present });
      close();
      const r = await invoke('sync_now');
      if (r.locked) toast('حُفظ الحضور محليًا. أغلق ملف Excel ليُكتب فيه', 'warn', 6000);
      else if (r.errors.length) toast(r.errors[0], 'bad', 7000);
      else { toast(`حُفظ حضور ${present.length} طالب في Excel`, 'ok', 4000); invoke('backup_now').catch(() => {}); }
      await refreshInfo(); render();
    } catch (e) { toast(e.message, 'bad', 7000); }
  }

  modal({ title: 'إدخال حضور سابق من ورقة', wide: true, body,
    actions: [{ label: 'حفظ الحضور', onClick: (close) => save(close) }, { label: 'إلغاء', cls: 'ghost' }] });
  draw(); update(); q.focus();
}

// ═════════════════════ سجل المحاضرات ═════════════════════

const KIND_STATUS = { active: 'جارية', ended: 'منتهية' };

// محاضرة مسجّلة مسبقًا لنفس الأسبوع: متابعتها أو حذفها والبدء من جديد
function askClash(c, p) {
  modal({
    title: 'هذه المحاضرة مسجّلة مسبقًا',
    body: h('div', null,
      h('p', null, `${c.subject} – ${c.kind} / الأسبوع ${c.week} / ${c.date} (${c.sheets.join('، ')}) — ${c.present} حاضر.`),
      h('p', { class: 'hint' }, 'تستطيع متابعتها لإضافة من فاته التسجيل، أو حذفها (تُزال علاماتها من Excel) والبدء من جديد.')),
    actions: [
      { label: 'متابعتها', onClick: async (close) => { close(); await reopen(c.id); } },
      { label: 'حذفها والبدء من جديد', cls: 'danger', onClick: async (close) => {
        close();
        try {
          await invoke('delete_session', { sessionId: c.id });
          await invoke('sync_now');
          await resume(await invoke('start_session', { p }));
        } catch (e) { toast(e.message, 'bad', 6000); }
      } },
      { label: 'إلغاء', cls: 'ghost', onClick: (close) => close() },
    ],
  });
}

async function reopen(id) {
  try { await resume(await invoke('reopen_session', { sessionId: id })); }
  catch (e) { toast(e.message, 'bad', 6000); }
}

function historyCard() {
  const body = h('div', { class: 'body' });
  const card = h('div', { class: 'card mt' }, h('header', null, h('h2', null, 'سجل المحاضرات'), h('span', { class: 'hint' }, 'كل ما سُجّل في هذا الكورس')), body);

  async function load() {
    let rows;
    try { rows = await invoke('list_sessions'); } catch (e) { body.replaceChildren(h('div', { class: 'hint' }, e.message)); return; }
    if (!rows.length) { body.replaceChildren(h('div', { class: 'hint' }, 'لا توجد محاضرات مسجّلة بعد.')); return; }
    const wipe = h('button', { class: 'btn sm danger', onclick: wipeAll }, 'حذف كل المحاضرات (تنظيف التجارب)');
    body.replaceChildren(
      h('table', { class: 't' },
        h('thead', null, h('tr', null, ['المادة', 'الأسبوع', 'التاريخ', 'الشعب', 'الحضور', 'الحالة', ''].map((t) => h('th', null, t)))),
        h('tbody', null, rows.map(rowEl))),
      h('div', { class: 'toolbar mt' }, wipe));
  }

  function rowEl(r) {
    const state = [KIND_STATUS[r.status] || r.status, r.synced ? 'مكتوبة في Excel' : 'لم تُكتب بعد'].join(' · ');
    return h('tr', null,
      h('td', null, `${r.subject} – ${r.kind}`),
      h('td', null, r.week),
      h('td', null, r.date),
      h('td', null, r.sheets.join('، ')),
      h('td', null, r.present + (r.unmatched ? ` (+${r.unmatched} غير مطابَق)` : '')),
      h('td', null, state),
      h('td', { class: 'acts-cell' },
        h('button', { class: 'btn sm', onclick: () => reopen(r.id) }, 'متابعة'),
        h('button', { class: 'btn sm ghost', onclick: () => rewrite(r) }, 'إعادة كتابة في Excel'),
        h('button', { class: 'btn sm danger', onclick: () => del(r) }, 'حذف')));
  }

  async function syncAndReload(okMsg) {
    const r = await invoke('sync_now');
    toast(r.locked ? 'Excel مفتوح — أغلقه ليكتمل التنفيذ (سيُنفَّذ تلقائيًا بعد ذلك)' : (r.errors[0] || okMsg), r.locked || r.errors.length ? 'warn' : 'ok', 5000);
    await refreshInfo();
    load();
  }

  async function del(r) {
    if (!(await confirmBox('حذف المحاضرة', `ستُحذف «${r.subject} – ${r.kind} / الأسبوع ${r.week}» وكل حضورها، وتُزال علاماتها من Excel. هل أنت متأكد؟`, 'نعم، احذفها', true))) return;
    try { await invoke('delete_session', { sessionId: r.id }); await syncAndReload('حُذفت المحاضرة'); }
    catch (e) { toast(e.message, 'bad', 6000); }
  }

  async function rewrite(r) {
    if (!(await confirmBox('إعادة الكتابة في Excel', 'يُعاد وضع علامات الحضور والتاريخ لهذه المحاضرة في الملف من واقع قاعدة البرنامج (مفيد إن عدّلت الملف يدويًا). هل تريد المتابعة؟', 'أعد الكتابة'))) return;
    try { await invoke('rewrite_session', { sessionId: r.id }); await syncAndReload('أُعيدت كتابة المحاضرة في Excel'); }
    catch (e) { toast(e.message, 'bad', 6000); }
  }

  async function wipeAll() {
    if (!(await confirmBox('حذف كل المحاضرات', 'ستُحذف كل محاضرات هذا الكورس وحضورها، وتُزال علاماتها من ملفات Excel، لتبدأ من أسبوع 1 من جديد. استعملها لتنظيف التجارب فقط. هل أنت متأكد؟', 'نعم، احذف الكل', true))) return;
    try { const n = await invoke('delete_all_sessions'); await syncAndReload(`حُذفت ${n} محاضرة`); }
    catch (e) { toast(e.message, 'bad', 6000); }
  }

  load();
  return card;
}

// ═════════════════════ المسح ═════════════════════

async function resume(s) {
  sound.unlock();
  session = s;
  lastText = ''; lastTextAt = 0;
  render();
  await startCamera();
  clearInterval(syncTimer); clearInterval(stateTimer);
  syncTimer = setInterval(doSync, 60000);   // كتابة تلقائية كل دقيقة
  doSync();
}

function renderScan(el) {
  const s = session;
  const camSel = h('select', { id: 'camSel', style: 'max-width:260px', onchange: () => { localStorage.setItem('cameraId', camSel.value); startCamera(camSel.value); } });
  const video = h('video', { id: 'scanVideo', playsinline: true, muted: true });
  const flash = h('div', { class: 'flash', id: 'flash' });
  const camMsg = h('div', { class: 'cam-msg', id: 'camMsg' }, 'جارٍ تشغيل الكاميرا…');

  el.append(
    h('div', { class: 'scan-head' },
      h('div', null,
        h('div', { class: 't' }, `${s.subject} — ${s.kind} | الأسبوع ${s.week}`),
        h('div', { class: 's' }, `${s.date} | ` + s.sheets.map((x) => x.label).join('  +  '))),
      h('span', { class: 'syncchip', id: 'syncChip' }, '…')),
    h('div', { class: 'scan-grid', id: 'scanGrid' },
      h('div', { class: 'cam-col' },
        h('div', { class: 'cam-box' }, video, h('div', { class: 'vf' }, h('i'), h('i'), h('i'), h('i')), flash, camMsg),
        h('div', { class: 'cam-bar' }, h('label', { class: 'f' }, 'الكاميرا'), camSel)),
      h('div', { class: 'side-col' },
        h('div', { class: 'result', id: 'result' },
          h('div', { class: 'state' }, 'جاهز'), h('div', { class: 'who' }, 'ضع كود الطالب أمام الكاميرا')),
        h('div', { class: 'counters' },
          h('div', { class: 'counter' }, h('b', { id: 'cPresent' }, s.present), h('span', null, 'حاضر')),
          h('div', { class: 'counter' }, h('b', { id: 'cTotal' }, s.sheets.reduce((a, x) => a + x.count, 0)), h('span', null, 'مجموع الطلاب')),
          h('div', { class: 'counter' }, h('b', { id: 'cUnmatched' }, 0), h('span', null, 'غير مطابَق'))),
        h('div', { class: 'toolbar' },
          h('button', { class: 'btn ghost', onclick: undo }, '↶ تراجع'),
          h('button', { class: 'btn ghost', onclick: manualAdd }, '＋ إضافة يدوية'),
          h('button', { class: 'btn danger', onclick: deleteSession }, 'حذف الجلسة'),
          h('span', { class: 'grow' }),
          h('button', { class: 'btn gold', onclick: () => finish(s, false) }, 'إنهاء المحاضرة')),
        h('div', { class: 'card recent-card' },
          h('header', null, h('h2', null, 'آخر من سُجّل')),
          h('ul', { class: 'recent', id: 'recent' })))));
  fitScan();
  refreshState();
}

// شاشة المسح تملأ ارتفاع النافذة بالضبط (كاميرا كبيرة بلا فراغ ولا سكرول)
function fitScan() {
  const g = $('#scanGrid');
  if (!g) return;
  const h = window.innerHeight - g.getBoundingClientRect().top - window.scrollY - 36;   // مكان لسطر الحقوق
  g.style.setProperty('--scan-h', Math.max(440, h) + 'px');
}
window.addEventListener('resize', fitScan);
function setScanning(v) { document.body.classList.toggle('scanning', v); }

async function startCamera(deviceId) {
  const video = $('#scanVideo'); const msg = $('#camMsg');
  if (!video) return;
  if (scanner) { scanner.onCode = null; scanner.stop(); }
  scanner = new Scanner(video);       // ماسح جديد لكل جلسة: لا شيء يبقى من الجلسة السابقة
  try {
    const saved = deviceId || localStorage.getItem('cameraId') || undefined;
    let info;
    try { info = await scanner.start(saved); } catch (e) { if (saved) info = await scanner.start(undefined); else throw e; }
    const devs = await Scanner.devices();
    const sel = $('#camSel');
    sel.replaceChildren(...devs.map((d, i) => h('option', { value: d.deviceId }, d.label || 'كاميرا ' + (i + 1))));
    const cur = scanner.stream.getVideoTracks()[0].getSettings().deviceId;
    if (cur) sel.value = cur;
    msg.hidden = true;
    scanner.onCode = onCode;
    scanner.onRestart = () => toast('أُعيد تشغيل الكاميرا تلقائيًا', 'warn');
  } catch (e) {
    msg.hidden = false;
    msg.textContent = 'تعذّر تشغيل الكاميرا: ' + (e.message || e.name) + '. تأكد من الإذن وأن تطبيقًا آخر لا يستخدمها.';
  }
}

function setPaused(v) { if (scanner) scanner.paused = v; }

function stopCamera() { if (scanner) { scanner.onCode = null; scanner.paused = false; scanner.stop(); scanner = null; } }

function showResult(cls, state, who, where, actions, shift, note) {
  const r = $('#result'); if (!r) return;
  r.className = 'result ' + cls;
  const badge = shift ? h('span', { class: 'shift ' + (shift === 'مسائي' ? 'eve' : 'mor') }, shift) : null;
  r.replaceChildren(...[
    h('div', { class: 'state' }, state),
    h('div', { class: 'who-row' }, h('div', { class: 'who' }, who), badge),
    where ? h('div', { class: 'where' }, where) : null,
    note ? h('div', { class: 'note' }, '⚠ ' + note) : null,
    actions ? h('div', { class: 'acts' }, actions) : null,
  ].filter(Boolean));
  const f = $('#flash');
  if (f && cls) { f.className = 'flash ' + cls; clearTimeout(flashTimer); flashTimer = setTimeout(() => { f.className = 'flash'; }, 160); }
}

async function onCode(text) {
  if (busy || !session) return;
  const now = performance.now();
  if (text === lastText && now - lastTextAt < 2200) { lastTextAt = now; return; }  // الكود نفسه ما زال أمام الكاميرا
  lastText = text; lastTextAt = now;
  busy = true;
  try {
    const o = await invoke('record_scan', { sessionId: session.id, text });
    await handleOutcome(o, text);
  } catch (e) {
    showResult('bad', 'خطأ', e.message); sound.bad();
  } finally { busy = false; refreshState(); }
}

async function handleOutcome(o, text) {
  switch (o.kind) {
    case 'Recorded':
      showResult('ok', 'تم تسجيل الحضور', o.name, o.sheet_label, null, o.shift, o.note); o.note ? sound.dup() : sound.ok();
      break;
    case 'Duplicate':
      showResult('warn', 'مسجّل مسبقًا', o.name, 'لم يُكتب شيء جديد', null, o.shift); sound.dup();
      break;
    case 'Invalid':
      showResult('bad', 'كود غير صالح', 'هذا ليس كود طالب من النظام'); sound.bad();
      break;
    case 'OtherSection': {
      sound.dup();
      setPaused(true);
      showResult('warn', 'من شعبة أخرى', o.name, o.sheet_label, null, o.shift);
      modal({
        title: 'طالب من شعبة أخرى',
        body: h('p', null, `الطالب «${o.name}» من شعبة ${o.sheet_label}. هل تسجّله حاضرًا في ورقته؟`),
        actions: [
          { label: 'نعم، سجّله', onClick: async (close) => {
            close();
            try {
              const r = await invoke('confirm_other_section', { sessionId: session.id, email: o.email, sheet: o.sheet, raw: text });
              await handleOutcome(r, text);
            } catch (e) { toast(e.message, 'bad', 6000); }
            refreshState();
          } },
          { label: 'لا', cls: 'ghost', onClick: (c) => c() },
        ],
        onClose: () => setPaused(false),
      });
      break;
    }
    case 'NotFound': {
      sound.bad();
      const sheets = session.sheets;
      const qrIn = o.qr_sheet && sheets.find((x) => x.sheet === o.qr_sheet);
      // الشعبة التي يقول عنها الكود تأتي أولًا وبزر بارز
      const ordered = qrIn ? [qrIn, ...sheets.filter((x) => x.sheet !== o.qr_sheet)] : sheets;
      const acts = ordered.map((x, i) => h('button', { class: 'btn sm' + (qrIn && i > 0 ? ' ghost' : ''), onclick: () => addUnmatched(o.scan_id, x.sheet) }, 'إضافته إلى ' + x.label));
      const where = o.qr_label ? `${o.email_qr} — الكود يذكر: ${o.qr_label}` : o.email_qr;
      showResult('bad', 'غير موجود في الشعب المؤشَّرة', o.name_qr || o.email_qr, where, acts);
      break;
    }
  }
}

async function addUnmatched(scanId, sheet) {
  try {
    const r = await invoke('add_unmatched', { sessionId: session.id, scanId, sheet });
    await handleOutcome(r, '');
    await refreshInfo();
  } catch (e) { toast(e.message, 'bad', 6000); }
  refreshState();
}

async function refreshState() {
  if (!session) return;
  try {
    const st = await invoke('session_state', { sessionId: session.id });
    session = st.session;
    const set = (id, v) => { const e = $(id); if (e) e.textContent = v; };
    set('#cPresent', session.present);
    set('#cTotal', session.sheets.reduce((a, x) => a + x.count, 0));
    set('#cUnmatched', st.unmatched);
    const ul = $('#recent');
    if (ul) ul.replaceChildren(...st.recent.map((r) => h('li', null,
      h('span', null, h('span', { class: 'nm' }, r.name), r.status === 'manual' ? h('span', { class: 'tag' }, 'يدوي') : null, r.status === 'other_section' ? h('span', { class: 'tag' }, 'شعبة أخرى') : null, r.status === 'unmatched' ? h('span', { class: 'tag', style: 'background:var(--bad-l);color:var(--bad)' }, 'غير مطابَق') : null),
      h('span', { class: 'mt2' }, `${r.sheet_label} · ${r.time}`))));
  } catch (_) { /* لا نزعج المستخدم */ }
}

async function doSync() {
  const chip = $('#syncChip');
  try {
    const r = await invoke('sync_now');
    if (!chip) return r;
    if (r.locked) { chip.className = 'syncchip bad'; chip.textContent = 'Excel مفتوح — أغلقه ليُكمل الحفظ'; }
    else if (r.errors.length) { chip.className = 'syncchip bad'; chip.textContent = 'خطأ في الكتابة: ' + r.errors[0]; }
    else if (r.pending > 0) { chip.className = 'syncchip wait'; chip.textContent = `محفوظ محليًا (${r.pending} بانتظار Excel)`; }
    else { chip.className = 'syncchip ok'; chip.textContent = 'محفوظ في Excel'; }
    return r;
  } catch (e) {
    if (chip) { chip.className = 'syncchip bad'; chip.textContent = 'تعذّرت المزامنة: ' + e.message; }
  }
}

async function undo() {
  try {
    const r = await invoke('undo_last', { sessionId: session.id });
    showResult('warn', 'تم التراجع عن', r.name);
    refreshState();
  } catch (e) { toast(e.message, 'warn'); }
}

function manualAdd() {
  setPaused(true);
  const list = h('ul', { class: 'list' });
  const q = h('input', { type: 'search', placeholder: 'ابحث بالاسم أو الإيميل…', style: 'width:100%', oninput: search });
  async function search() {
    const rs = await invoke('search_students', { query: q.value, sessionId: session.id });
    list.replaceChildren(...rs.map((s) => h('li', { onclick: () => pick(s) }, h('span', null, s.name), h('span', { class: 'hint ltr' }, s.email))));
    if (!rs.length) list.replaceChildren(h('li', { style: 'cursor:default' }, 'لا نتائج'));
  }
  async function pick(s) {
    try {
      const r = await invoke('manual_add', { sessionId: session.id, sheet: s.sheet, email: s.email });
      m.close();
      await handleOutcome(r, '');
    } catch (e) { toast(e.message, 'bad', 5000); }
    refreshState();
  }
  const m = modal({
    title: 'إضافة طالب يدويًا', wide: true,
    body: h('div', null, h('p', { class: 'hint' }, 'للطالب الذي نسي موبايله أو كوده. يظهر في السجل بعلامة «يدوي».'), q, h('div', { class: 'mt' }, list)),
    actions: [{ label: 'إغلاق', cls: 'ghost' }],
    onClose: () => setPaused(false),
  });
  q.focus(); search();
}

async function deleteSession() {
  if (!(await confirmBox('حذف الجلسة', 'ستُلغى المحاضرة وكل ما مُسح فيها، وتُزال علامة «عُقدت» من الملف. هل أنت متأكد؟', 'نعم، احذفها', true))) return;
  try {
    await invoke('delete_session', { sessionId: session.id });
    await doSync();
    leave();
    toast('حُذفت الجلسة', 'ok');
  } catch (e) { toast(e.message, 'bad'); }
}

function leave() {
  stopCamera();
  clearInterval(syncTimer); clearInterval(stateTimer);
  session = null;
  refreshInfo().then(render);
}

async function finish(s, fromBanner) {
  if (!fromBanner && !(await confirmBox('إنهاء المحاضرة', 'سيُكتب الحضور في ملف Excel وتؤخذ نسخة احتياطية.', 'إنهاء'))) return;
  setPaused(true);
  let rep;
  try { rep = await invoke('end_session', { sessionId: s.id }); }
  catch (e) { toast(e.message, 'bad', 6000); setPaused(false); return; }
  stopCamera();
  clearInterval(syncTimer);
  session = null;
  await refreshInfo();
  render();                 // نعود لشاشة الإعداد فورًا، والملخص فوقها
  showSummary(s, rep);
}

function showSummary(s, rep) {
  const status = rep.synced
    ? h('div', { class: 'banner ok' }, h('div', null, h('b', null, 'تمت الكتابة في Excel. '), rep.backup ? 'أُخذت نسخة احتياطية.' : ''))
    : rep.locked
      ? h('div', { class: 'banner bad' }, h('div', null, h('b', null, 'أغلق ملف Excel لنكمل الحفظ. '), 'الحضور محفوظ محليًا ولن يضيع، وسيُكتب عند الإغلاق.'))
      : h('div', { class: 'banner bad' }, h('div', null, rep.errors.length ? rep.errors.join(' | ') : 'لم تكتمل الكتابة'));
  const body = h('div', null, status,
    rep.unmatched ? h('div', { class: 'banner warn' }, h('div', null, `${rep.unmatched} مسح غير مطابَق (في ورقة «غير مطابَق»)`)) : null,
    ...rep.summary.map((x) => h('div', { class: 'card' },
      h('header', null, h('h2', null, x.label), h('span', { class: 'hint' }, `حاضر ${x.present} من ${x.total}`)),
      h('div', { class: 'body' },
        h('div', { class: 'stat-grid', style: 'grid-template-columns:repeat(3,1fr)' },
          h('div', null, h('b', null, x.present), h('span', null, 'حاضر')), h('div', null, h('b', null, x.absent.length), h('span', null, 'غائب')), h('div', null, h('b', null, x.total), h('span', null, 'المجموع'))),
        x.absent.length ? h('details', { class: 'mt' }, h('summary', null, 'أسماء الغائبين'), h('div', { class: 'chips' }, x.absent.map((n) => h('span', null, n)))) : null))));
  const actions = [];
  if (!rep.synced) actions.push({ label: 'إعادة محاولة الكتابة', onClick: async (close) => { const r = await invoke('sync_now'); if (!r.locked && r.ok) { close(); toast('تمت الكتابة في Excel', 'ok'); await refreshInfo(); render(); } else toast(r.locked ? 'ما زال الملف مفتوحًا في Excel' : (r.errors[0] || 'لم تكتمل الكتابة'), 'bad'); } });
  actions.push({ label: 'إغلاق', cls: 'ghost' });
  modal({ title: 'ملخص المحاضرة', body, actions, wide: true, onClose: () => refreshInfo().then(render) });
}

export function onLeaveView() { /* الكاميرا تبقى عاملة أثناء الجلسة حتى لو فُتح تبويب آخر؟ لا: نوقفها */ if (scanner && session) scanner.paused = true; setScanning(false); }
export function onEnterView() { if (scanner && session) scanner.paused = false; setScanning(!!session); fitScan(); }

export const isScanning = () => !!session;

window.__onScanText = (t) => onCode(t); // للاختبار الآلي فقط
window.__scanAge = () => Math.round(performance.now() - lastTextAt); // للاختبار الآلي فقط
