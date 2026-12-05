// الإعدادات والتشخيص: المسارات، النسخ الاحتياطي، تجربة الكاميرا
import { $, h, invoke, app, toast, Scanner, sound } from './core.js';

const root = () => $('#view-settings');
let scanner = null;

export function render() {
  const el = root();
  stopTest();
  el.replaceChildren();
  const info = app.info;

  el.append(h('div', { class: 'card' },
    h('header', null, h('h2', null, 'المسارات')),
    h('div', { class: 'body' },
      h('dl', { class: 'kv' },
        h('dt', null, 'مجلد البيانات'), h('dd', { class: 'ltr' }, info.root),
        h('dt', null, 'مجلد الكورسات'), h('dd', { class: 'ltr' }, info.courses_dir),
        h('dt', null, 'النسخ الاحتياطية'), h('dd', { class: 'ltr' }, info.backup_dir + '  (آخر 30 نسخة لكل كورس)'),
        h('dt', null, 'الكورس الحالي'), h('dd', { class: 'ltr' }, info.course ? info.course.path : '—')),
      h('div', { class: 'row mt' },
        h('button', { class: 'btn ghost', onclick: () => invoke('reveal_path', { path: info.backup_dir }) }, 'فتح مجلد النسخ'),
        h('button', { class: 'btn ghost', disabled: !info.course, onclick: async () => { try { const p = await invoke('backup_now'); toast('تمت النسخة: ' + p, 'ok', 6000); } catch (e) { toast(e.message, 'bad'); } } }, 'نسخة احتياطية الآن')),
      h('p', { class: 'hint mt' }, 'حد الغياب يُعدَّل من ورقة «الإعدادات» داخل ملف Excel نفسه. عدد الأسابيع يُحدَّد عند إنشاء الكورس ولا يُغيَّر بعده.'))));

  el.append(h('div', { class: 'card' },
    h('header', null, h('h2', null, 'تجربة الأصوات')),
    h('div', { class: 'body row', style: 'align-items:center' },
      h('button', { class: 'btn ghost', onclick: () => sound.ok() }, '▶ نجاح'),
      h('button', { class: 'btn ghost', onclick: () => sound.dup() }, '▶ مسجّل مسبقًا'),
      h('button', { class: 'btn ghost', onclick: () => sound.bad() }, '▶ خطأ / مشكلة'),
      h('span', { class: 'hint' }, 'إن لم تسمع شيئًا فتحقق من صوت الجهاز.'))));

  // تجربة الكاميرا (المرحلة 0)
  const video = h('video', { playsinline: true, muted: true, style: 'width:100%;border-radius:8px;background:#0d1223;transform:scaleX(-1)' });
  const camSel = h('select', { style: 'max-width:280px' });
  const widthSel = h('select', null, [480, 640, 960, 1280].map((w) => h('option', { value: w, selected: w === 640 }, w)));
  const both = h('input', { type: 'checkbox' });
  const startB = h('button', { class: 'btn', onclick: startTest }, 'تشغيل الكاميرا');
  const stopB = h('button', { class: 'btn ghost', disabled: true, onclick: stopTest }, 'إيقاف');
  const info2 = h('div', { class: 'hint mt', id: 'diagInfo' });
  const nameOut = h('div', { style: 'font-size:34px;font-weight:700;color:var(--navy);min-height:50px' }, '—');
  const mailOut = h('div', { class: 'ltr', style: 'font-size:18px;min-height:28px' }, '—');
  const verdict = h('div', { style: 'font-weight:700;min-height:26px' });
  const st = { ok: h('b', null, '0'), fail: h('b', null, '0'), last: h('b', null, '—'), read: h('b', null, '—') };
  let okN = 0, failN = 0, searchStart = null, lastSeen = 0, lastTxt = '', lastTxtAt = 0;

  async function fillDevices() {
    const devs = await Scanner.devices();
    camSel.replaceChildren(...devs.map((d, i) => h('option', { value: d.deviceId }, d.label || 'كاميرا ' + (i + 1))));
    const cur = scanner?.stream?.getVideoTracks()[0]?.getSettings().deviceId || localStorage.getItem('cameraId');
    if (cur) camSel.value = cur;
  }
  async function startTest() {
    stopTest();
    scanner = new Scanner(video);
    scanner.maxWidth = parseInt(widthSel.value, 10);
    scanner.both = both.checked;
    try {
      const r = await scanner.start(camSel.value || localStorage.getItem('cameraId') || undefined);
      const s = r.settings;
      info2.textContent = `${r.label} — ${s.width}×${s.height} @ ${Math.round(s.frameRate || 0)}fps`;
      localStorage.setItem('cameraId', s.deviceId || '');
      await fillDevices();
      startB.disabled = true; stopB.disabled = false;
      okN = failN = 0; searchStart = null; lastSeen = 0;
      scanner.onFrame = (found, ms) => {
        st.last.textContent = ms.toFixed(0);
        const now = performance.now();
        if (found) { lastSeen = now; searchStart = null; }
        else { failN++; st.fail.textContent = failN; if (searchStart === null && now - lastSeen > 1000) searchStart = now; }
      };
      scanner.onCode = (bin, dat) => {
        const now = performance.now();
        if (bin === lastTxt && now - lastTxtAt < 1500) { lastTxtAt = now; return; }
        lastTxt = bin; lastTxtAt = now;
        okN++; st.ok.textContent = okN;
        st.read.textContent = searchStart !== null ? (now - searchStart).toFixed(0) : '—';
        const i = bin.indexOf('|');
        nameOut.textContent = i >= 0 ? bin.slice(0, i).trim() : bin;
        mailOut.textContent = i >= 0 ? bin.slice(i + 1).trim() : '(لا يوجد | في النص)';
        const same = bin === dat;
        verdict.style.color = same ? 'var(--ok)' : 'var(--bad)';
        verdict.textContent = same ? 'binaryData و data متطابقان' : 'مختلفان — يُعتمد binaryData (UTF-8)';
        sound.ok();
      };
    } catch (e) { info2.textContent = 'تعذّر تشغيل الكاميرا: ' + (e.message || e.name); }
  }
  widthSel.addEventListener('change', () => { if (scanner) scanner.maxWidth = parseInt(widthSel.value, 10); });
  both.addEventListener('change', () => { if (scanner) scanner.both = both.checked; });

  el.append(h('div', { class: 'card' },
    h('header', null, h('h2', null, 'تجربة الكاميرا'), h('span', { class: 'hint' }, 'للتأكد قبل المحاضرة')),
    h('div', { class: 'body' },
      h('div', { class: 'row', style: 'align-items:center' },
        h('label', { class: 'f' }, 'الكاميرا'), camSel,
        h('label', { class: 'f' }, 'أقصى عرض للإطار'), widthSel,
        h('label', { class: 'pick' }, both, 'جرّب المعكوس دائمًا'), startB, stopB),
      h('div', { class: 'scan-grid mt', style: 'grid-template-columns:1fr 1fr' },
        h('div', null, video, info2),
        h('div', null,
          h('div', { class: 'hint' }, 'الاسم'), nameOut, h('div', { class: 'hint' }, 'الإيميل'), mailOut, verdict,
          h('div', { class: 'stat-grid mt' },
            h('div', null, st.last, h('span', null, 'زمن فك الإطار (ms)')),
            h('div', null, st.read, h('span', null, 'زمن القراءة (ms)')),
            h('div', null, st.ok, h('span', null, 'قراءات ناجحة')),
            h('div', null, st.fail, h('span', null, 'إطارات فاشلة'))))))));
  Scanner.devices().then((d) => { camSel.replaceChildren(...d.map((x, i) => h('option', { value: x.deviceId }, x.label || 'كاميرا ' + (i + 1)))); const c = localStorage.getItem('cameraId'); if (c) camSel.value = c; }).catch(() => {});
}

export function leave() { stopTest(); }
function stopTest() { if (scanner) { scanner.stop(); scanner = null; } }
