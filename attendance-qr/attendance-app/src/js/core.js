// أدوات مشتركة: استدعاء الخلفية، بناء العناصر، النوافذ، الإشعارات، الصوت، الكاميرا

const tauri = window.__TAURI__;
export const invoke = (cmd, args) => tauri.core.invoke(cmd, args).catch((e) => { throw new Error(typeof e === 'string' ? e : (e && e.message) || String(e)); });

export const $ = (sel, root = document) => root.querySelector(sel);

/** h('div', {class:'x', onclick:fn}, child, ...) — نصوص آمنة بلا innerHTML */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'value') el.value = v;
    else if (v === true) el.setAttribute(k, '');
    else el.setAttribute(k, v);
  }
  for (const c of kids.flat(Infinity)) {
    if (c == null || c === false) continue;
    el.append(c.nodeType ? c : document.createTextNode(String(c)));
  }
  return el;
}

export function toast(msg, type = '', ms = 3200) {
  const t = h('div', { class: 'toast ' + type }, msg);
  $('#toasts').append(t);
  setTimeout(() => t.remove(), ms);
}

/** نافذة منبثقة. actions: [{label, cls, onClick(close)}] */
export function modal({ title, body, actions = [], wide = false, onClose }) {
  const root = $('#modalRoot');
  const close = () => { ov.remove(); if (onClose) onClose(); };
  const foot = h('div', { class: 'mf' }, actions.map((a) =>
    h('button', { class: 'btn ' + (a.cls || ''), onclick: () => a.onClick ? a.onClick(close) : close() }, a.label)));
  const ov = h('div', { class: 'overlay' },
    h('div', { class: 'modal' + (wide ? ' wide' : ''), role: 'dialog' },
      h('h3', null, title), h('div', { class: 'mb' }, body), actions.length ? foot : null));
  root.append(ov);
  return { close, el: ov };
}

export function confirmBox(title, text, okLabel = 'تأكيد', danger = false) {
  return new Promise((res) => {
    modal({
      title, body: h('p', null, text),
      actions: [
        { label: okLabel, cls: danger ? 'danger' : '', onClick: (c) => { res(true); c(); } },
        { label: 'إلغاء', cls: 'ghost', onClick: (c) => { res(false); c(); } },
      ],
      onClose: () => res(false),
    });
  });
}

export const todayStr = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
};

// ───────── الصوت (Web Audio، بلا ملفات) ─────────
let actx;
function tone(freq, start, dur, type = 'sine', vol = 0.18) {
  try {
    actx = actx || new AudioContext();
    const o = actx.createOscillator(), g = actx.createGain();
    o.type = type; o.frequency.value = freq;
    const t0 = actx.currentTime + start;
    g.gain.setValueAtTime(0, t0);
    g.gain.linearRampToValueAtTime(vol, t0 + 0.01);
    g.gain.exponentialRampToValueAtTime(0.0001, t0 + dur);
    o.connect(g); g.connect(actx.destination);
    o.start(t0); o.stop(t0 + dur + 0.02);
  } catch (_) { /* الصوت غير ضروري */ }
}
export const sound = {
  // تفعيل الصوت بعد نقرة المستخدم (المتصفح يمنعه قبلها)
  unlock() { try { actx = actx || new AudioContext(); if (actx.state === 'suspended') actx.resume(); } catch (_) {} },
  // نجاح: «توت» واحد قصير وعالٍ
  ok() { this.unlock(); tone(1500, 0, 0.11, 'square', 0.12); },
  // مسجّل مسبقًا: نغمتان قصيرتان متوسطتان
  dup() { this.unlock(); tone(700, 0, 0.09, 'triangle', 0.2); tone(700, 0.15, 0.09, 'triangle', 0.2); },
  // خطأ/مشكلة: نغمة منخفضة طويلة هابطة (مختلفة تمامًا عن النجاح)
  bad() { this.unlock(); tone(330, 0, 0.22, 'sawtooth', 0.16); tone(220, 0.2, 0.4, 'sawtooth', 0.16); },
};

// ───────── الكاميرا وفك الـ QR ─────────
const utf8 = new TextDecoder('utf-8', { fatal: false });

export class Scanner {
  constructor(video) {
    this.video = video;
    this.canvas = document.createElement('canvas');
    this.ctx = this.canvas.getContext('2d', { willReadFrequently: true });
    this.stream = null; this.running = false; this.paused = false;
    this.maxWidth = 640; this.both = false; this.frame = 0;
    this.onCode = null; this.onFrame = null;
    this.deviceId = undefined; this.lastLoopAt = 0; this.watchdog = null; this.onRestart = null;
  }
  static async devices() {
    const d = await navigator.mediaDevices.enumerateDevices();
    return d.filter((x) => x.kind === 'videoinput');
  }
  async start(deviceId) {
    this.stop();
    this.paused = false;          // لا نرث «إيقاف مؤقت» من جلسة سابقة
    this.deviceId = deviceId;
    const video = { width: { ideal: 1280 }, height: { ideal: 720 } };
    if (deviceId) video.deviceId = { exact: deviceId };
    try {
      this.stream = await navigator.mediaDevices.getUserMedia({ video, audio: false });
    } catch (e) {
      // كاميرا محفوظة لم تعد موجودة: نرجع للكاميرا الافتراضية
      if (!deviceId) throw e;
      delete video.deviceId;
      this.stream = await navigator.mediaDevices.getUserMedia({ video, audio: false });
    }
    this.video.srcObject = this.stream;
    await this.video.play();
    this.running = true;
    this.lastLoopAt = performance.now();
    this.loop();
    this.startWatchdog();
    const t = this.stream.getVideoTracks()[0];
    return { label: t.label, settings: t.getSettings() };
  }
  /** إن توقفت الكاميرا (غُطّيت، أو سُحبت، أو نام الجهاز) أو لم تعد الحلقة تعمل: نعيد تشغيلها */
  startWatchdog() {
    clearInterval(this.watchdog);
    this.watchdog = setInterval(async () => {
      if (!this.running || this.restarting) return;
      const t = this.stream && this.stream.getVideoTracks()[0];
      const dead = !t || t.readyState === 'ended' || this.video.readyState < 2 || performance.now() - this.lastLoopAt > 4000;
      if (!dead) { if (this.video.paused) this.video.play().catch(() => {}); return; }
      this.restarting = true;
      try {
        const keep = { onCode: this.onCode, onFrame: this.onFrame, paused: this.paused };
        await this.start(this.deviceId);
        Object.assign(this, keep);
        if (this.onRestart) this.onRestart();
      } catch (_) { /* نحاول في الدورة التالية */ }
      this.restarting = false;
    }, 3000);
  }
  stop() {
    clearInterval(this.watchdog);
    this.running = false;
    if (this.stream) this.stream.getTracks().forEach((t) => t.stop());
    this.stream = null;
    this.video.srcObject = null;
  }
  decode() {
    const v = this.video;
    if (!v.videoWidth) return null;
    const s = Math.min(1, this.maxWidth / v.videoWidth);
    const w = Math.round(v.videoWidth * s), hh = Math.round(v.videoHeight * s);
    if (this.canvas.width !== w || this.canvas.height !== hh) { this.canvas.width = w; this.canvas.height = hh; }
    this.ctx.drawImage(v, 0, 0, w, hh);
    const img = this.ctx.getImageData(0, 0, w, hh);
    this.frame++;
    // الكود المعكوس: نجرّبه كل 6 إطارات فقط كي لا نبطّئ القراءة العادية
    const mode = this.both || this.frame % 6 === 0 ? 'attemptBoth' : 'dontInvert';
    return window.jsQR(img.data, w, hh, { inversionAttempts: mode });
  }
  loop() {
    if (!this.running) return;
    this.lastLoopAt = performance.now();
    if (!this.paused) {
      const t0 = performance.now();
      let code = null;
      try { code = this.decode(); } catch (_) { /* إطار تالف */ }
      const ms = performance.now() - t0;
      if (this.onFrame) this.onFrame(!!code, ms);
      if (code && this.onCode) {
        const bin = utf8.decode(new Uint8Array(code.binaryData));
        this.onCode(bin || code.data, code.data);
      }
    }
    setTimeout(() => this.loop(), 40);
  }
}

// ───────── حالة عامة ─────────
export const app = { info: null };
export async function refreshInfo() {
  app.info = await invoke('app_info');
  const chip = $('#courseChip');
  const c = app.info.course;
  chip.textContent = c ? c.name.replace(/\.xlsx$/i, '').replace(/_/g, ' ').replace(/كورس(\d)/, 'كورس $1') : 'لا يوجد كورس مفتوح';
  chip.classList.toggle('empty', !c);
  return app.info;
}

/** حقل اختيار ملف بتسميات عربية (بدل عنصر المتصفح الإنجليزي) */
export function fileField(accept, label = 'اختيار ملف…') {
  const input = h('input', { type: 'file', accept, hidden: true });
  const name = h('span', { class: 'hint' }, 'لم يُختر ملف');
  const btn = h('button', { type: 'button', class: 'btn ghost', onclick: () => input.click() }, label);
  input.addEventListener('change', () => { name.textContent = input.files[0] ? input.files[0].name : 'لم يُختر ملف'; });
  const el = h('div', { class: 'row', style: 'gap:10px;align-items:center' }, btn, name, input);
  return { el, file: () => input.files[0] || null };
}
