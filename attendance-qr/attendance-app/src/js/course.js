// شاشة الكورس: فتح/إنشاء الملف، استيراد الردود، الترفيع، نقل الطالب
import { $, h, invoke, app, refreshInfo, toast, modal, fileField } from './core.js';
import { isScanning } from './lecture.js';

const root = () => $('#view-course');
let onChanged = () => {};
export function setOnChanged(f) { onChanged = f; }

export async function render() {
  const el = root();
  el.replaceChildren();
  const info = app.info;
  const course = info.course;
  const courses = await invoke('list_courses');
  await loadUrl();

  // ── الكورس الحالي ──
  const sel = h('select', { class: 'grow' }, courses.map((c) => h('option', { value: c.path, selected: course && c.path === course.path }, c.name)));
  el.append(h('div', { class: 'card' },
    h('header', null, h('h2', null, 'الكورس الحالي')),
    h('div', { class: 'body' },
      course
        ? h('dl', { class: 'kv' },
          h('dt', null, 'الكورس'), h('dd', null, h('b', null, course.name), h('div', { class: 'hint ltr' }, course.path)),
          h('dt', null, 'ملفات المواد'), h('dd', null, course.files.map((f) => h('div', { class: 'row', style: 'gap:10px;align-items:center;margin-bottom:4px' },
            h('span', null, h('b', null, f.subjects.join('، ')), h('span', { class: 'hint' }, '  —  ' + f.name)),
            h('button', { class: 'btn sm ghost', onclick: () => invoke('reveal_path', { path: f.path }).catch((e) => toast(e.message, 'bad')) }, 'فتح في Excel')))),
          h('dt', null, 'الشعب'), h('dd', null, course.sections.map((s) => h('div', null, `${s.label}: `, h('b', null, s.count), ' طالب'))))
        : h('div', { class: 'banner warn' }, h('div', null, 'لا يوجد كورس مفتوح. افتح كورسًا موجودًا أو أنشئ كورسًا جديدًا من الأسفل.')),
      h('div', { class: 'row mt' },
        courses.length ? h('div', { class: 'col grow' }, h('label', { class: 'f' }, 'الكورسات المحفوظة'), h('div', { class: 'row', style: 'gap:8px;flex-wrap:nowrap' }, sel, h('button', { class: 'btn ghost', onclick: () => openCourse(sel.value) }, 'فتح'))) : null,
        h('button', { class: 'btn ghost', onclick: async () => { const p = await invoke('pick_course_file'); if (p) openCourse(p); } }, 'فتح كورس (مجلد) من مكان آخر…'),
        course ? h('button', { class: 'btn ghost', onclick: () => invoke('reveal_path', { path: course.path }).catch((e) => toast(e.message, 'bad')) }, 'فتح مجلد الكورس') : null,
        h('button', { class: 'btn ghost', onclick: () => invoke('reveal_path', { path: info.courses_dir }) }, 'فتح مجلد الكورسات')))));

  if (course) {
    const grades = await invoke('grades_status').catch(() => []);
    el.append(importCard(), issueCard(course), gradesCard(grades), moveCard(course));
  }
  el.append(createCard(courses));
}

async function openCourse(path) {
  if (isScanning()) return toast('أنهِ المحاضرة الجارية أولًا ثم بدّل الكورس', 'warn', 5000);
  try {
    await invoke('open_course', { path });
    await refreshInfo();
    toast('فُتح الكورس', 'ok');
    onChanged();
    render();
  } catch (e) { toast(e.message, 'bad', 6000); }
}

// ── عرض تقرير الاستيراد ──
function report(rep, title) {
  const parts = [
    h('div', { class: 'banner ok' }, h('div', null, h('b', null, title + ': '), `أُضيف ${rep.added} طالب` + (rep.already_present ? `، و${rep.already_present} موجودون مسبقًا` : ''))),
    ...(rep.notes || []).map((n) => h('div', { class: 'banner info' }, h('div', null, n))),
    h('div', { class: 'stat-grid', style: 'grid-template-columns:repeat(2,1fr)' },
      ...rep.per_section.filter((s) => s.count).map((s) => h('div', null, h('b', null, s.count), h('span', null, s.label)))),
  ];
  if (rep.grades_added || (rep.grades_locked && rep.grades_locked.length)) {
    parts.push(h('div', { class: 'banner ' + (rep.grades_locked.length ? 'warn' : 'info') },
      h('div', null, rep.grades_added ? `أُضيف ${rep.grades_added} إلى ملفات الدرجات. ` : '',
        rep.grades_locked.length ? `ملفات درجات مفتوحة في Excel لم تُحدَّث: ${rep.grades_locked.join('، ')} — أغلقها ثم اضغط «إضافة الطلاب الجدد» في بطاقة الدرجات.` : '')));
  }
  if (rep.skipped.length) {
    parts.push(h('div', { class: 'banner warn mt' }, h('div', null, h('b', null, `${rep.skipped.length} رد لم يُضَف: `), 'لا توجد شعبة تطابقه أو الإيميل غير صالح.')));
    parts.push(h('div', { class: 'scroll' }, h('table', { class: 't' },
      h('thead', null, h('tr', null, h('th', null, 'الاسم'), h('th', null, 'الإيميل'), h('th', null, 'السبب'))),
      h('tbody', null, rep.skipped.map((s) => h('tr', null, h('td', null, s.name), h('td', { class: 'ltr' }, s.email), h('td', null, s.reason)))))));
  }
  if (rep.duplicate_names.length) {
    parts.push(h('div', { class: 'banner warn mt' }, h('div', null, h('b', null, 'أسماء رباعية متكررة: '), 'راجعها لتفرّق بين الطلاب (المفتاح الفعلي هو الإيميل).')));
    for (const d of rep.duplicate_names) {
      parts.push(h('div', { class: 'card', style: 'margin-bottom:8px' }, h('div', { class: 'body' }, h('b', null, d.name), d.entries.map((e) => h('div', { class: 'hint' }, `${e.sheet} — `, h('span', { class: 'ltr' }, e.email))))));
    }
  }
  modal({ title: 'نتيجة ' + title, body: h('div', null, parts), actions: [{ label: 'تم' }], wide: true });
}

// ── استيراد ردود جديدة ──
// الرابط يُحفظ في قاعدة البرنامج (لا في متصفح الواجهة) فيبقى في وضع التطوير والنسخة العادية معًا
const URL_KEY = 'responsesUrl';
let urlCache = '';
const localUrl = () => { try { return localStorage.getItem(URL_KEY) || ''; } catch (_) { return ''; } };
const getUrl = () => urlCache;
const saveUrl = (v) => {
  urlCache = v.trim();
  try { localStorage.setItem(URL_KEY, urlCache); } catch (_) {}
  invoke('set_pref', { key: URL_KEY, value: urlCache }).catch(() => {});
};
async function loadUrl() {
  const saved = await invoke('get_pref', { key: URL_KEY }).catch(() => null);
  urlCache = saved || localUrl();
  if (!saved && urlCache) saveUrl(urlCache);   // ترحيل ما حُفظ سابقًا في الواجهة
}

function importCard() {
  const file = fileField('.csv,text/csv', 'اختيار ملف CSV…');
  const url = h('input', { type: 'text', value: getUrl(), placeholder: 'https://script.google.com/macros/s/…/exec?token=…', class: 'ltr', style: 'width:100%' });
  const run = async (btn, getText) => {
    btn.disabled = true;
    try {
      const csvText = await getText();
      const rep = await invoke('import_responses', { csvText });
      await refreshInfo(); onChanged();
      report(rep, 'استيراد الردود');
      render();
    } catch (e) { toast(e.message, 'bad', 8000); }
    btn.disabled = false;
  };
  const btnUrl = h('button', { class: 'btn gold', onclick: () => run(btnUrl, async () => {
    if (!url.value.trim()) throw new Error('الصق رابط الفورم أولًا (مرة واحدة فقط)');
    saveUrl(url.value);
    return invoke('fetch_text', { url: url.value });
  }) }, 'تحديث الطلاب من الفورم');
  const btnFile = h('button', { class: 'btn ghost', onclick: () => run(btnFile, async () => {
    if (!file.file()) throw new Error('اختر ملف CSV أولًا');
    return file.file().text();
  }) }, 'استيراد من الملف');
  return h('div', { class: 'card' },
    h('header', null, h('h2', null, 'إضافة الطلاب الذين سجّلوا في الفورم')),
    h('div', { class: 'body' },
      h('p', { class: 'hint' }, 'يُضاف كل من سجّل بعد آخر استيراد إلى ورقة شعبته تلقائيًا، دون المساس بمن سبقه. لا حاجة لإضافة أي طالب يدويًا.'),
      h('label', { class: 'f' }, 'رابط الفورم (يُحفظ بعد أول مرة)'), url,
      h('div', { class: 'row mt' }, btnUrl, h('span', { class: 'hint' }, 'يحتاج إنترنت لحظة التحديث فقط')),
      h('details', { class: 'mt' }, h('summary', null, 'أو استيراد من ملف CSV'),
        h('div', { class: 'row mt', style: 'align-items:center' }, file.el, btnFile))));
}

// ── إصدار كود لطالب بلا فورم ──
function issueCard(course) {
  const name = h('input', { type: 'text', placeholder: 'الاسم الرباعي', style: 'width:100%' });
  const sec = h('select', null, course.sections.map((s) => h('option', { value: s.sheet }, s.label)));
  const email = h('input', { type: 'text', placeholder: 'الإيميل', class: 'ltr', style: 'width:100%' });
  const has = h('input', { type: 'radio', name: 'hasMail', checked: true, onchange: toggle });
  const no = h('input', { type: 'radio', name: 'hasMail', onchange: toggle });
  function toggle() { email.disabled = no.checked; if (no.checked) email.value = ''; }
  const btn = h('button', { class: 'btn gold', onclick: async () => {
    btn.disabled = true;
    try {
      const r = await invoke('issue_student', { name: name.value, email: no.checked ? null : email.value, sheet: sec.value });
      const sync = await invoke('sync_now').catch(() => null);
      await refreshInfo(); onChanged();
      showIssued(r, sync);
      name.value = ''; email.value = '';
      render();
    } catch (e) { toast(e.message, 'bad', 7000); }
    btn.disabled = false;
  } }, 'إصدار الكود وإضافة الطالب');
  return h('div', { class: 'card' },
    h('header', null, h('h2', null, 'إصدار كود لطالب لم يسجّل في الفورم')),
    h('div', { class: 'body' },
      h('p', { class: 'hint' }, 'يُضاف الطالب إلى ورقة شعبته في كل ملفات المواد، ويُولَّد كوده كصورة تحفظها أو ترسلها له. يعمل بدون إنترنت.'),
      h('div', { class: 'row' },
        h('div', { class: 'col grow' }, h('label', { class: 'f' }, 'الاسم الرباعي'), name),
        h('div', { class: 'col grow' }, h('label', { class: 'f' }, 'الشعبة'), sec)),
      h('div', { class: 'row mt', style: 'align-items:center' },
        h('label', { class: 'pick' }, has, 'يملك إيميلًا'),
        h('label', { class: 'pick' }, no, 'لا يملك (يُولَّد إيميل بديل داخلي)'),
        h('div', { class: 'col grow' }, email)),
      h('div', { class: 'mt' }, btn)));
}

function showIssued(r, sync) {
  const url = URL.createObjectURL(new Blob([new Uint8Array(r.png)], { type: 'image/png' }));
  const warn = sync && sync.locked ? h('div', { class: 'banner warn' }, h('div', null, 'ملف Excel مفتوح: أُضيف الطالب محليًا وسيُكتب في الملفات عند إغلاقها.')) : null;
  modal({
    title: 'كود الطالب', wide: true,
    body: h('div', { style: 'text-align:center' },
      warn,
      h('img', { src: url, style: 'width:300px;height:300px;image-rendering:pixelated;border:1px solid var(--line);border-radius:8px' }),
      h('div', { style: 'font-size:20px;font-weight:700;color:var(--navy);margin-top:10px' }, r.name),
      h('div', { class: 'hint' }, r.sheet_label),
      h('div', { class: 'hint ltr' }, r.fake_email ? 'إيميل بديل داخلي: ' + r.email : r.email),
      h('p', { class: 'hint' }, 'حُفظت الصورة في: ' + r.path)),
    actions: [
      { label: 'فتح الصورة', onClick: () => invoke('reveal_path', { path: r.path }).catch((e) => toast(e.message, 'bad')) },
      { label: 'فتح مجلد الأكواد', cls: 'ghost', onClick: () => invoke('reveal_path', { path: r.folder }).catch((e) => toast(e.message, 'bad')) },
      { label: 'إغلاق', cls: 'ghost' },
    ],
    onClose: () => URL.revokeObjectURL(url),
  });
}

// ── ملفات الدرجات ──
function gradesCard(grades) {
  const missing = grades.some((g) => !g.exists);
  const showReport = (rep) => {
    const body = [];
    if (rep.created.length) body.push(h('div', { class: 'banner ok' }, h('div', null, h('b', null, 'أُنشئت: '), rep.created.join('، '))));
    if (rep.existed.length) body.push(h('div', { class: 'hint' }, 'موجودة مسبقًا (لم تُمَس): ' + rep.existed.join('، ')));
    if (rep.added !== undefined && !rep.created.length) body.push(h('div', { class: 'banner ' + (rep.added ? 'ok' : 'info') }, h('div', null, rep.added ? `أُضيف ${rep.added} طالب جديد في آخر القوائم` : 'لا يوجد طلاب جدد لإضافتهم')));
    if (rep.locked.length) body.push(h('div', { class: 'banner warn' }, h('div', null, 'مفتوحة في Excel، أغلقها وأعد المحاولة: ' + rep.locked.join('، '))));
    for (const n of rep.notes) body.push(h('div', { class: 'banner warn' }, h('div', null, n)));
    modal({ title: 'ملفات الدرجات', body: h('div', null, body), actions: [{ label: 'تم' }] });
  };
  const run = (cmd) => async () => {
    try { const rep = await invoke(cmd); showReport(rep); render(); } catch (e) { toast(e.message, 'bad', 7000); }
  };
  return h('div', { class: 'card' },
    h('header', null, h('h2', null, 'ملفات الدرجات والامتحانات')),
    h('div', { class: 'body' },
      h('p', { class: 'hint' }, 'ملف مستقل لكل مادة (في مجلد «الدرجات» داخل الكورس): كوزات ومشاركات وملاحظات وامتحان نصفي ونهائي. أنت تكتب الدرجات في Excel، والبرنامج لا يمس ما تكتبه، ويضيف الطلاب الجدد في آخر القوائم فقط.'),
      grades.length ? h('table', { class: 't' },
        h('thead', null, h('tr', null, ['المادة', 'الملف', 'الحالة', ''].map((x) => h('th', null, x)))),
        h('tbody', null, grades.map((g) => h('tr', null,
          h('td', null, g.subject), h('td', { class: 'hint' }, g.name),
          h('td', null, g.exists ? 'موجود' : h('span', { style: 'color:var(--warn)' }, 'غير موجود')),
          h('td', null, g.exists ? h('button', { class: 'btn sm ghost', onclick: () => invoke('reveal_path', { path: g.path }).catch((e) => toast(e.message, 'bad')) }, 'فتح في Excel') : null))))) : null,
      h('div', { class: 'row mt' },
        missing ? h('button', { class: 'btn gold', onclick: run('create_grades_files') }, 'إنشاء ملفات الدرجات') : null,
        h('button', { class: 'btn ghost', onclick: run('append_grade_students') }, 'إضافة الطلاب الجدد إلى ملفات الدرجات'),
        h('button', { class: 'btn ghost', onclick: async () => { try { await invoke('reveal_path', { path: await invoke('grades_folder') }); } catch (e) { toast(e.message, 'bad'); } } }, 'فتح مجلد الدرجات'))));
}

// ── نقل طالب ──
function moveCard(course) {
  const q = h('input', { type: 'search', placeholder: 'ابحث عن الطالب بالاسم أو الإيميل…', style: 'width:100%', oninput: search });
  const list = h('ul', { class: 'list' });
  let t;
  function search() {
    clearTimeout(t);
    t = setTimeout(async () => {
      if (!q.value.trim()) { list.replaceChildren(); return; }
      const rs = await invoke('search_students', { query: q.value, sessionId: null });
      list.replaceChildren(...rs.map((s) => h('li', { onclick: () => choose(s) },
        h('span', null, s.name), h('span', { class: 'hint' }, course.sections.find((x) => x.sheet === s.sheet)?.label || s.sheet))));
    }, 200);
  }
  function choose(s) {
    const target = h('select', null, course.settings.sections.filter((x) => x.sheet !== s.sheet).map((x) => h('option', { value: x.sheet }, x.label)));
    modal({
      title: 'نقل الطالب',
      body: h('div', null, h('p', null, `نقل «${s.name}» مع سجل حضوره إلى:`), target, h('p', { class: 'hint mt' }, 'يبقى كود الـ QR كما هو. يجب أن تكون ملفات Excel مغلقة، ويُنقل في كل ملفات المواد.')),
      actions: [
        { label: 'نقل', onClick: async (close) => {
          try { await invoke('move_student', { email: s.email, toSheet: target.value }); close(); toast('تم النقل', 'ok'); await refreshInfo(); onChanged(); render(); }
          catch (e) { toast(e.message, 'bad', 6000); }
        } },
        { label: 'إلغاء', cls: 'ghost' },
      ],
    });
  }
  return h('div', { class: 'card' },
    h('header', null, h('h2', null, 'نقل طالب إلى شعبة أخرى')),
    h('div', { class: 'body' }, h('p', { class: 'hint' }, 'لطالب اختار دوامًا أو شعبة خطأ في الفورم.'), q, h('div', { class: 'mt' }, list)));
}

// ── محرر الإعدادات ──
function settingsEditor(settings) {
  const S = JSON.parse(JSON.stringify(settings));
  const secBody = h('tbody'); const blkBody = h('tbody');
  const kindSel = (v) => h('select', null, ['نظري', 'مختبر'].map((k) => h('option', { value: k, selected: k === v }, k)));
  const stageSel = (v) => h('select', null, ['الأولى', 'الثانية', 'الثالثة', 'الرابعة'].map((k) => h('option', { value: k, selected: k === v }, k)));
  const shiftSel = (v) => h('select', null, ['صباحي', 'مسائي'].map((k) => h('option', { value: k, selected: k === v }, k)));
  const inp = (v, type = 'text') => h('input', { type, value: v ?? '' });

  function addSec(s) {
    const tr = h('tr', null, h('td', null, inp(s.sheet)), h('td', null, inp(s.dept)), h('td', null, stageSel(s.stage)), h('td', null, shiftSel(s.shift)),
      h('td', null, h('button', { class: 'btn sm danger', onclick: () => tr.remove() }, '✕')));
    secBody.append(tr);
  }
  function addBlk(b) {
    const tr = h('tr', null, h('td', null, inp(b.subject)), h('td', null, kindSel(b.kind)), h('td', null, inp(b.weeks, 'number')), h('td', null, inp(b.max_absence, 'number')),
      h('td', null, inp(b.sections.length ? b.sections.join('،') : 'الكل')),
      h('td', null, h('button', { class: 'btn sm danger', onclick: () => tr.remove() }, '✕')));
    blkBody.append(tr);
  }
  S.sections.forEach(addSec); S.blocks.forEach(addBlk);

  const el = h('div', null,
    h('h4', { style: 'margin:6px 0;color:var(--navy)' }, 'الشعب'),
    h('div', { class: 'scroll', style: 'max-height:260px' }, h('table', { class: 't' },
      h('thead', null, h('tr', null, ['اسم الورقة', 'القسم', 'المرحلة', 'الدوام', ''].map((x) => h('th', null, x)))), secBody)),
    h('button', { class: 'btn sm ghost mt', onclick: () => addSec({ sheet: '', dept: '', stage: 'الأولى', shift: 'صباحي' }) }, '＋ شعبة'),
    h('h4', { style: 'margin:16px 0 6px;color:var(--navy)' }, 'المواد (كل مادة ونوع في صف)'),
    h('div', { class: 'scroll', style: 'max-height:260px' }, h('table', { class: 't' },
      h('thead', null, h('tr', null, ['المادة', 'النوع', 'الأسابيع', 'حد الغياب', 'الشعب (الكل أو أسماء أوراق بينها ،)', ''].map((x) => h('th', null, x)))), blkBody)),
    h('button', { class: 'btn sm ghost mt', onclick: () => addBlk({ subject: '', kind: 'نظري', weeks: 15, max_absence: 4, sections: [] }) }, '＋ مادة'));

  const cell = (tr, i) => tr.children[i].firstElementChild.value.trim();
  return {
    el,
    get() {
      const sections = [...secBody.children].map((tr) => ({ sheet: cell(tr, 0), dept: cell(tr, 1), stage: cell(tr, 2), shift: cell(tr, 3) }));
      const blocks = [...blkBody.children].map((tr) => {
        const raw = cell(tr, 4);
        const secs = raw.split(/[،,]/).map((x) => x.trim()).filter((x) => x && x !== 'الكل');
        return { subject: cell(tr, 0), kind: cell(tr, 1), weeks: parseInt(cell(tr, 2), 10) || 15, max_absence: parseInt(cell(tr, 3), 10) || 0, sections: secs };
      }).filter((b) => b.subject);
      return { sections, blocks };
    },
  };
}

// ── إنشاء كورس جديد ──
function createCard(courses) {
  const y = new Date().getFullYear();
  const year = h('input', { type: 'text', value: `${y}-${y + 1}`, style: 'width:130px' });
  const num = h('select', null, ['1', '2'].map((n) => h('option', { value: n }, 'كورس ' + n)));
  const csv = fileField('.csv,text/csv', 'اختيار ملف CSV…');
  const urlIn = h('input', { type: 'text', value: getUrl(), placeholder: 'أو الصق رابط الفورم', class: 'ltr', style: 'width:100%' });
  const promoteSel = h('select', { disabled: true }, courses.map((c) => h('option', { value: c.path }, c.name)));
  const promoteChk = h('input', { type: 'checkbox', disabled: !courses.length, onchange: async () => {
    promoteSel.disabled = !promoteChk.checked;
    if (promoteChk.checked) await loadSettings(await invoke('settings_from_file', { path: promoteSel.value }));
  } });
  promoteSel.addEventListener('change', async () => { if (promoteChk.checked) await loadSettings(await invoke('settings_from_file', { path: promoteSel.value })); });

  const editorHost = h('div');
  let editor = null;
  async function loadSettings(s) { editor = settingsEditor(s); editorHost.replaceChildren(editor.el); }
  invoke('default_settings').then(loadSettings);

  const btn = h('button', { class: 'btn gold lg', onclick: async () => {
    if (!editor) return;
    btn.disabled = true;
    try {
      let csvText = null;
      if (csv.file()) csvText = await csv.file().text();
      else if (urlIn.value.trim()) { saveUrl(urlIn.value); csvText = await invoke('fetch_text', { url: urlIn.value }); }
      const rep = await invoke('create_course', { p: { year: year.value, number: num.value, settings: editor.get(), csv_text: csvText, promote_from: promoteChk.checked ? promoteSel.value : null } });
      await refreshInfo(); onChanged();
      report(rep, rep.merged ? 'الإضافة إلى الكورس' : 'إنشاء الكورس');
      render();
    } catch (e) { toast(e.message, 'bad', 8000); }
    btn.disabled = false;
  } }, 'إنشاء الكورس / إضافة الشعب والمواد');

  return h('div', { class: 'card' },
    h('header', null, h('h2', null, 'إنشاء كورس جديد')),
    h('div', { class: 'body' },
      h('div', { class: 'row' },
        h('div', { class: 'col' }, h('label', { class: 'f' }, 'السنة الدراسية'), year),
        h('div', { class: 'col' }, h('label', { class: 'f' }, 'الكورس'), num),
        h('div', { class: 'col grow' }, h('label', { class: 'f' }, 'ردود الفورم — اختياري (ملف CSV أو الرابط)'), csv.el, urlIn)),
      h('div', { class: 'row mt' },
        h('label', { class: 'pick' }, promoteChk, 'ترفيع المرحلة من كورس سابق'), promoteSel,
        h('span', { class: 'hint' }, 'طلاب المرحلة الأولى يُنقلون إلى الثانية، والمواد تعدّلها بنفسك أدناه.')),
      h('div', { class: 'hint mt' }, 'إن كان الكورس (السنة + رقمه) موجودًا فلن يُنشأ من جديد: تُضاف إليه الشعب الجديدة للمواد الموجودة، وتُنشأ ملفات للمواد الجديدة، دون المساس بما فيه من طلاب وحضور.'),
      h('details', { class: 'mt', open: true }, h('summary', null, 'الشعب والمواد (يُنشأ ملف Excel مستقل لكل مادة)'), h('div', { class: 'mt' }, editorHost)),
      h('div', { class: 'mt' }, btn)));
}
