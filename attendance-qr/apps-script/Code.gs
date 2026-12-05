/**
 * نظام حضور الطلاب — الفورم وإرسال أكواد QR
 *
 * الاستخدام: أنشئ Google Sheet فارغًا، ثم Extensions > Apps Script، والصق هذا الملف.
 * شغّل الدالة setup() مرة واحدة (توافق على الصلاحيات). تُنشئ الفورم والمشغّلات وورقة Students.
 * الشرح الكامل في docs/google-form-setup-ar.md
 */

// ───────── إعدادات تُعدَّل لاحقًا حسب ما تدرّسه ─────────
var CONFIG = {
  FORM_TITLE: 'تسجيل الطالب وإصدار كود الحضور',
  DEPARTMENTS: ['الذكاء الاصطناعي', 'الأمن السيبراني', 'هندسة تقنيات الحاسوب'],
  STAGES: ['الأولى', 'الثانية', 'الثالثة'],
  SHIFTS: ['صباحي', 'مسائي'],
  SHEET: 'Students',
  QR_SIZE: '400x400',
  SENDER_NAME: 'نظام حضور الطلاب — جامعة مدينة العلم'
};

var COL = { TIME: 1, EMAIL: 2, NAME: 3, DEPT: 4, STAGE: 5, SHIFT: 6, STATUS: 7, COUNT: 8 };
var ST = { DONE: 'تم', WAIT: 'بانتظار', FAIL: 'فشل' };

// ───────── الإعداد (مرة واحدة) ─────────
function setup() {
  var ss = SpreadsheetApp.getActiveSpreadsheet();
  // حماية: إعادة التشغيل تنشئ فورمًا جديدًا وتمسح ورقة Students وتلغي مشغّل الفورم القديم
  var existing = PropertiesService.getScriptProperties().getProperty('FORM_ID');
  if (existing) {
    Logger.log('الإعداد تم سابقًا (الفورم ' + existing + '). لم يتغيّر شيء. لإعادة بناء ورقة Students شغّل rebuildStudents().');
    return;
  }

  var form = FormApp.create(CONFIG.FORM_TITLE);
  form.setDescription(
    'يُسجَّل كل طالب مرة واحدة فقط، ثم يصله على إيميله كود QR خاص به.\n\n' +
    'شرط مهم: سجّل الدخول بحساب Google الذي تريد أن يصلك عليه الكود. إيميل حسابك هو الإيميل المعتمد ولا يمكن تغييره.\n\n' +
    'احفظ صورة الكود في موبايلك، وأظهرها للكاميرا عند دخول القاعة.');
  form.setCollectEmail(true);
  try { form.setEmailCollectionType(FormApp.EmailCollectionType.VERIFIED); }
  catch (e) { Logger.log('اضبط "جمع عناوين البريد" على "الموثّق" يدويًا: ' + e); }
  form.setLimitOneResponsePerUser(false);   // نمنع التكرار بأنفسنا (الطالب قد يطلب الكود ثانيةً)
  form.setConfirmationMessage('تم استلام طلبك. سيصلك الكود على إيميلك خلال دقائق (راجع مجلد Spam).');

  var nameItem = form.addTextItem().setTitle('الاسم الرباعي').setRequired(true)
    .setHelpText('اكتب اسمك الرباعي كما في الكشوفات الرسمية');
  nameItem.setValidation(FormApp.createTextValidation()
    .setHelpText('اكتب الاسم الرباعي (أربعة مقاطع على الأقل)')
    .requireTextMatchesPattern('^\\s*\\S+(\\s+\\S+){3,}\\s*$').build());
  form.addListItem().setTitle('القسم').setChoiceValues(CONFIG.DEPARTMENTS).setRequired(true);
  form.addListItem().setTitle('المرحلة').setChoiceValues(CONFIG.STAGES).setRequired(true);
  form.addListItem().setTitle('الدوام').setChoiceValues(CONFIG.SHIFTS).setRequired(true);

  // ردود الفورم الخام تذهب لورقة مستقلة؛ ورقة Students هي النظيفة (إيميل فريد) وهي التي تُنزَّل CSV
  form.setDestination(FormApp.DestinationType.SPREADSHEET, ss.getId());

  var sh = ss.getSheetByName(CONFIG.SHEET) || ss.insertSheet(CONFIG.SHEET);
  sh.clear();
  sh.getRange(1, 1, 1, 8).setValues([['الوقت', 'الإيميل', 'الاسم الرباعي', 'القسم', 'المرحلة', 'الدوام', 'حالة الإرسال', 'عدد مرات الطلب']])
    .setFontWeight('bold').setBackground('#1b2a5c').setFontColor('#ffffff');
  sh.setFrozenRows(1);

  // المشغّلات
  ScriptApp.getProjectTriggers().forEach(function (t) { ScriptApp.deleteTrigger(t); });
  ScriptApp.newTrigger('onFormSubmit').forForm(form).onFormSubmit().create();
  ScriptApp.newTrigger('retryPending').timeBased().everyHours(1).create();

  PropertiesService.getScriptProperties().setProperty('FORM_ID', form.getId());
  Logger.log('رابط الفورم للطلاب: ' + form.getPublishedUrl());
  Logger.log('رابط تعديل الفورم: ' + form.getEditUrl());
  Logger.log('الحصة المتبقية اليوم: ' + MailApp.getRemainingDailyQuota() + ' إيميل');
}

function onOpen() {
  SpreadsheetApp.getUi().createMenu('حضور QR')
    .addItem('إعادة إرسال المعلّق الآن', 'retryPending')
    .addItem('إرسال كود لإيميل محدد…', 'resendPrompt')
    .addItem('تحديث أكواد الجميع (يعاد إرسالها حسب الحصة)', 'resendAllUpdated')
    .addItem('إعادة بناء ورقة Students من ردود الفورم', 'rebuildStudents')
    .addItem('ربط الفورم الذي أوزّعه (إصلاح عدم وصول الأكواد)', 'connectForm')
    .addItem('إضافة من سجّل ولم يصله كود وإرسال أكواد لهم', 'rebuildAndSend')
    .addItem('حذف التسجيلات المكررة بنفس الإيميل (يبقى واحد)', 'removeDuplicateResponses')
    .addItem('فحص الأسماء المكررة', 'duplicateNames')
    .addItem('فحص الحالة (الحصة والمشغّلات)', 'diagnose')
    .addItem('اختبار توليد QR', 'testQr')
    .addToUi();
}

// ───────── عند كل إرسال للفورم ─────────
function onFormSubmit(e) {
  var lock = LockService.getScriptLock();
  lock.waitLock(30000);
  try {
    var resp = e.response;
    var email = normEmail(resp.getRespondentEmail());
    if (!email) { Logger.log('رد بلا إيميل — تحقق من إعداد "جمع عناوين البريد"'); return; }
    var f = {};
    resp.getItemResponses().forEach(function (ir) { f[ir.getItem().getTitle()] = ir.getResponse(); });

    var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
    var row = findRow(sh, email);
    if (row) {
      // طلب مكرر: لا صف جديد، يُعاد إرسال الكود نفسه، ويزداد العدّاد
      var cnt = Number(sh.getRange(row, COL.COUNT).getValue()) || 1;
      sh.getRange(row, COL.COUNT).setValue(cnt + 1);
    } else {
      sh.appendRow([resp.getTimestamp(), email, cleanName(f['الاسم الرباعي']), f['القسم'], f['المرحلة'], f['الدوام'], ST.WAIT, 1]);
      row = sh.getLastRow();
    }
    sendRow(sh, row);
  } finally {
    lock.releaseLock();
  }
}

// ───────── إرسال الكود ─────────
function sendRow(sh, row) {
  var v = sh.getRange(row, 1, 1, 8).getValues()[0];
  var email = v[COL.EMAIL - 1], name = v[COL.NAME - 1];
  var dept = v[COL.DEPT - 1], stage = v[COL.STAGE - 1], shift = v[COL.SHIFT - 1];
  if (MailApp.getRemainingDailyQuota() < 1) { setStatus(sh, row, ST.WAIT); return false; }
  try {
    var blob = qrBlob(qrText(name, email, dept, stage, shift));
    var html =
      '<div dir="rtl" style="font-family:Tahoma,Arial,sans-serif;font-size:15px;line-height:1.8;color:#1d2433">' +
      '<p>الطالب/ة <b>' + esc(name) + '</b>،</p>' +
      '<p>هذا كودك الخاص لتسجيل الحضور. احفظ الصورة في موبايلك وأظهرها للكاميرا عند دخول القاعة.</p>' +
      '<p style="text-align:center"><img src="cid:qr" width="300" height="300" alt="QR"></p>' +
      '<p style="color:#667085;font-size:13px">الكود ثابت طوال دراستك، فلا تحتاج إلى طلب كود جديد. لا تشاركه مع غيرك.<br>الصورة مرفقة أيضًا بالرسالة.</p>' +
      '</div>';
    MailApp.sendEmail({
      to: email,
      subject: 'كود حضورك — جامعة مدينة العلم',
      body: 'كود الحضور مرفق كصورة. احفظها وأظهرها للكاميرا عند دخول القاعة.',
      htmlBody: html,
      name: CONFIG.SENDER_NAME,
      inlineImages: { qr: blob },
      attachments: [blob.copyBlob().setName('attendance-qr.png')]
    });
    setStatus(sh, row, ST.DONE);
    return true;
  } catch (err) {
    Logger.log('فشل الإرسال إلى ' + email + ': ' + err);
    // خطأ الحصة يُعاد لاحقًا، وغيره يُعلَّم فشلًا
    setStatus(sh, row, /quota|limit/i.test(String(err)) ? ST.WAIT : ST.FAIL);
    return false;
  }
}

/** كل ما هو «بانتظار» أو «فشل» يُعاد إرساله حتى تنفد الحصة. يعمل كل ساعة ويدويًا من القائمة. */
function retryPending() {
  var lock = LockService.getScriptLock();
  lock.waitLock(30000);
  try {
    var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
    var last = sh.getLastRow();
    if (last < 2) return;
    var status = sh.getRange(2, COL.STATUS, last - 1, 1).getValues();
    for (var i = 0; i < status.length; i++) {
      if (status[i][0] === ST.DONE) continue;
      if (MailApp.getRemainingDailyQuota() < 1) { Logger.log('نفدت الحصة اليومية'); break; }
      sendRow(sh, i + 2);
    }
  } finally {
    lock.releaseLock();
  }
}

/** يعلّم كل الصفوف «بانتظار» فيعاد إرسال أكواد بالصيغة الجديدة تدريجيًا حسب الحصة اليومية */
function resendAllUpdated() {
  var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
  var last = sh.getLastRow();
  if (last < 2) return;
  sh.getRange(2, COL.STATUS, last - 1, 1).setValue(ST.WAIT);
  retryPending();
}

/**
 * يعيد ملء ورقة Students من تبويبات الردود الخام (إن مُسحت أو حُذفت صفوفها).
 * لا يرسل إيميلات، ولا يغيّر صفًّا موجودًا: يضيف فقط من إيميله غير موجود، بأول رد له، وعدد مرات الطلب.
 */
function rebuildStudents(withSend) {
  var ss = SpreadsheetApp.getActive();
  var sh = ss.getSheetByName(CONFIG.SHEET);
  var have = {};
  var last = sh.getLastRow();
  if (last > 1) sh.getRange(2, COL.EMAIL, last - 1, 1).getValues().forEach(function (r) { have[normEmail(r[0])] = true; });

  var found = {};
  ss.getSheets().forEach(function (s) {
    if (s.getName() === CONFIG.SHEET || s.getLastRow() < 2) return;
    var data = s.getDataRange().getValues();
    var head = data[0].map(String);
    var col = function (re) { for (var i = 0; i < head.length; i++) if (re.test(head[i])) return i; return -1; };
    var iName = col(/الاسم الرباعي/), iDept = col(/^القسم/), iStage = col(/^المرحلة/), iShift = col(/^الدوام/), iMail = col(/mail|البريد|الإيميل/i);
    if (iName < 0 || iDept < 0 || iStage < 0 || iShift < 0 || iMail < 0) return;   // ليس تبويب ردود
    for (var r = 1; r < data.length; r++) {
      var email = normEmail(data[r][iMail]);
      if (!email || have[email]) continue;
      if (found[email]) { found[email].count++; continue; }
      found[email] = { time: data[r][0], email: email, name: cleanName(data[r][iName]), dept: data[r][iDept], stage: data[r][iStage], shift: data[r][iShift], count: 1 };
    }
  });

  var rows = Object.keys(found).map(function (k) { return found[k]; })
    .sort(function (a, b) { return new Date(a.time) - new Date(b.time); })
    .map(function (f) { return [f.time, f.email, f.name, f.dept, f.stage, f.shift, withSend === true ? ST.WAIT : ST.DONE, f.count]; });
  if (rows.length) sh.getRange(sh.getLastRow() + 1, 1, rows.length, 8).setValues(rows);
  if (withSend === true && rows.length) retryPending();   // الجدد بحالة «بانتظار» فتُرسل أكوادهم حسب الحصة
  var msg = 'أُضيف ' + rows.length + ' طالب إلى ورقة Students' +
    (withSend === true ? ' وأُرسلت أكوادهم (ما زاد عن الحصة يُرسل لاحقًا تلقائيًا).' : ' (بحالة «تم»، دون إرسال إيميلات).');
  Logger.log(msg);
  try { SpreadsheetApp.getUi().alert(msg); } catch (e) { /* يُشغَّل من المحرر */ }
}

/** لمن سجّل في الردود الخام ولم يصله كود (مثلًا أثناء انقطاع المشغّل): يضيفه ويرسل له كوده */
function rebuildAndSend() { rebuildStudents(true); }

/**
 * يربط الفورم الذي توزّعه على الطلاب بالسكربت (يحذف مشغّل الفورم القديم وينشئ مشغّلًا له).
 * لا يمسح ورقة Students ولا ينشئ فورمًا جديدًا ولا يغيّر رابط الفورم.
 */
function connectForm() {
  var ui = SpreadsheetApp.getUi();
  var r = ui.prompt('ربط فورم موجود', 'الصق رابط «التعديل» للفورم الذي توزّعه على الطلاب (يحتوي /forms/d/…/edit):', ui.ButtonSet.OK_CANCEL);
  if (r.getSelectedButton() !== ui.Button.OK) return;
  var m = String(r.getResponseText()).match(/\/forms\/d\/([a-zA-Z0-9_-]+)\/edit/);
  if (!m) { ui.alert('الرابط غير صحيح. افتح الفورم من Google Forms وانسخ رابط شريط العنوان (فيه /forms/d/…/edit).'); return; }
  var form = FormApp.openById(m[1]);
  ScriptApp.getProjectTriggers().forEach(function (t) { if (t.getHandlerFunction() === 'onFormSubmit') ScriptApp.deleteTrigger(t); });
  ScriptApp.newTrigger('onFormSubmit').forForm(form).onFormSubmit().create();
  PropertiesService.getScriptProperties().setProperty('FORM_ID', form.getId());
  var msg = 'رُبط الفورم «' + form.getTitle() + '» (' + form.getResponses().length + ' رد). كل تسجيل جديد فيه سيصله كوده تلقائيًا.';
  Logger.log(msg);
  ui.alert(msg);
}

/** يفحص سبب عدم وصول الأكواد: الحصة، الفورم المرتبط، المشغّلات، وحالات الإرسال. لا يغيّر شيئًا. */
function diagnose() {
  var lines = [];
  lines.push('الحصة المتبقية اليوم: ' + MailApp.getRemainingDailyQuota() + ' إيميل');

  var id = PropertiesService.getScriptProperties().getProperty('FORM_ID');
  try {
    var f = FormApp.openById(id);
    var rs = f.getResponses();
    var lastT = rs.length ? Utilities.formatDate(rs[rs.length - 1].getTimestamp(), Session.getScriptTimeZone(), 'yyyy-MM-dd HH:mm') : 'لا ردود';
    lines.push('الفورم المرتبط بالمشغّل: ' + f.getPublishedUrl());
    lines.push('يستقبل الردود: ' + (f.isAcceptingResponses() ? 'نعم' : 'لا (مغلق!)') + ' | عدد الردود: ' + rs.length + ' | آخر رد: ' + lastT);
  } catch (e) {
    lines.push('تعذّر فتح الفورم المرتبط (' + id + '): ' + e);
  }

  var tr = ScriptApp.getProjectTriggers().map(function (t) { return t.getHandlerFunction() + ' [' + t.getEventType() + ']'; });
  lines.push('المشغّلات: ' + (tr.length ? tr.join('، ') : 'لا يوجد أي مشغّل!'));

  var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
  var last = sh.getLastRow(), cnt = {};
  if (last > 1) sh.getRange(2, COL.STATUS, last - 1, 1).getValues().forEach(function (r) { cnt[r[0]] = (cnt[r[0]] || 0) + 1; });
  lines.push('حالات الإرسال في Students: ' + (Object.keys(cnt).map(function (k) { return k + '=' + cnt[k]; }).join('، ') || 'الورقة فارغة'));

  var msg = lines.join('\n');
  Logger.log(msg);
  try { SpreadsheetApp.getUi().alert(msg); } catch (e) { /* يُشغَّل من المحرر */ }
}

/**
 * يحذف التسجيلات المكررة بنفس الإيميل ويُبقي أقدم صف فقط: في تبويبات الردود الخام وفي Students.
 * (في Students يُجمع عدد مرات الطلب في الصف المُبقى). لا يرسل إيميلات.
 */
function removeDuplicateResponses() {
  var ss = SpreadsheetApp.getActive();
  var removedRaw = 0, removedStudents = 0;

  ss.getSheets().forEach(function (s) {
    if (s.getName() === CONFIG.SHEET || s.getLastRow() < 3) return;
    var data = s.getDataRange().getValues();
    var head = data[0].map(String);
    var iMail = -1, iName = -1;
    head.forEach(function (h, i) { if (/mail|البريد|الإيميل/i.test(h)) iMail = i; if (/الاسم الرباعي/.test(h)) iName = i; });
    if (iMail < 0 || iName < 0) return;   // ليس تبويب ردود
    var seen = {}, del = [];
    for (var r = 1; r < data.length; r++) {
      var em = normEmail(data[r][iMail]);
      if (!em) continue;
      if (seen[em]) del.push(r + 1); else seen[em] = true;
    }
    del.reverse().forEach(function (row) { s.deleteRow(row); });
    removedRaw += del.length;
  });

  var sh = ss.getSheetByName(CONFIG.SHEET);
  var last = sh.getLastRow();
  if (last > 2) {
    var vals = sh.getRange(2, 1, last - 1, 8).getValues();
    var first = {}, del2 = [];
    vals.forEach(function (r, i) {
      var em = normEmail(r[COL.EMAIL - 1]);
      if (!em) return;
      if (first[em] === undefined) { first[em] = i; return; }
      var k = first[em];
      vals[k][COL.COUNT - 1] = (Number(vals[k][COL.COUNT - 1]) || 1) + (Number(r[COL.COUNT - 1]) || 1);
      del2.push(i + 2);
    });
    if (del2.length) {
      sh.getRange(2, 1, vals.length, 8).setValues(vals);
      del2.reverse().forEach(function (row) { sh.deleteRow(row); });
    }
    removedStudents = del2.length;
  }

  var msg = 'حُذف ' + removedRaw + ' صف مكرر من تبويبات الردود، و' + removedStudents + ' صف مكرر من Students. بقي صف واحد لكل إيميل.';
  Logger.log(msg);
  try { SpreadsheetApp.getUi().alert(msg); } catch (e) { /* يُشغَّل من المحرر */ }
}

/** يعرض الأسماء التي تتكرر في Students بإيميلات مختلفة (لتحذف أنت الصف غير المطلوب). لا يحذف شيئًا. */
function duplicateNames() {
  var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
  var last = sh.getLastRow();
  var groups = {};
  if (last > 1) {
    sh.getRange(2, 1, last - 1, 8).getValues().forEach(function (r, i) {
      var key = String(r[COL.NAME - 1]).replace(/[ً-ْـ]/g, '').replace(/[أإآٱ]/g, 'ا').replace(/ى/g, 'ي').replace(/ة/g, 'ه').replace(/\s+/g, '');
      if (!key) return;
      (groups[key] = groups[key] || []).push('صف ' + (i + 2) + ': ' + r[COL.EMAIL - 1] + ' (' + r[COL.NAME - 1] + ')');
    });
  }
  var dup = Object.keys(groups).filter(function (k) { return groups[k].length > 1; });
  var msg = dup.length
    ? 'أسماء مكررة بإيميلات مختلفة:\n\n' + dup.map(function (k) { return groups[k].join('\n'); }).join('\n\n') + '\n\nاحذف الصف غير المطلوب من ورقة Students يدويًا.'
    : 'لا توجد أسماء مكررة في Students.';
  Logger.log(msg);
  try { SpreadsheetApp.getUi().alert(msg); } catch (e) { /* يُشغَّل من المحرر */ }
}

function resendPrompt() {
  var ui = SpreadsheetApp.getUi();
  var r = ui.prompt('إرسال الكود', 'اكتب إيميل الطالب:', ui.ButtonSet.OK_CANCEL);
  if (r.getSelectedButton() !== ui.Button.OK) return;
  var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
  var row = findRow(sh, normEmail(r.getResponseText()));
  if (!row) { ui.alert('الإيميل غير موجود في ورقة Students'); return; }
  ui.alert(sendRow(sh, row) ? 'أُرسل الكود.' : 'لم يُرسل (الحصة أو خطأ). راجع عمود حالة الإرسال.');
}

// ───────── QR ─────────
/**
 * محتوى الكود (مختصر ليبقى صغيرًا وسهل القراءة): الاسم|الإيميل|أول كلمة من القسم|رقم المرحلة|حرف الدوام
 * مثال: محمد علي حسن حسين|a@b.com|هندسة|2|م
 * البرنامج يقبل أيضًا الصيغة القديمة (الاسم|الإيميل) والصيغة الكاملة.
 */
function qrText(name, email, dept, stage, shift) {
  var stageNo = CONFIG.STAGES.indexOf(stage) + 1;
  var deptWord = String(dept || '').trim().split(/\s+/)[0];
  var shiftLetter = String(shift || '').trim().charAt(0);
  return [name, email, deptWord, stageNo > 0 ? stageNo : stage, shiftLetter].join('|');
}

function qrBlob(text) {
  var url = 'https://api.qrserver.com/v1/create-qr-code/?size=' + CONFIG.QR_SIZE +
    '&ecc=M&margin=10&charset-source=UTF-8&data=' + encodeURIComponent(text);
  var res = UrlFetchApp.fetch(url, { muteHttpExceptions: true });
  var type = String(res.getHeaders()['Content-Type'] || '');
  if (res.getResponseCode() !== 200 || type.indexOf('image') !== 0) {
    throw new Error('تعذّر توليد QR: ' + res.getResponseCode() + ' ' + type);
  }
  return res.getBlob().setName('attendance-qr.png');
}

/** يرسل لك صورة QR تجريبية باسم عربي لتفحصها ببرنامج الحضور (تجربة الكاميرا) */
function testQr() {
  var me = Session.getActiveUser().getEmail();
  var text = qrText('محمد علي حسن حسين', me, 'الأمن السيبراني', 'الأولى', 'مسائي');
  var blob = qrBlob(text);
  MailApp.sendEmail({ to: me, subject: 'اختبار QR', body: 'النص: ' + text, attachments: [blob] });
  SpreadsheetApp.getUi().alert('أُرسلت صورة اختبار إلى ' + me + '. افحصها ببرنامج الحضور؛ يجب أن يظهر: ' + text);
}

// ───────── رابط يجلب منه البرنامج قائمة الطلاب (بدل تنزيل CSV يدويًا) ─────────
/** شغّلها مرة واحدة: تولّد رمزًا سريًا وتطبع في السجل ما يُضاف لآخر رابط النشر */
function createApiToken() {
  var t = Utilities.getUuid().replace(/-/g, '');
  PropertiesService.getScriptProperties().setProperty('API_TOKEN', t);
  Logger.log('أضف هذا إلى آخر رابط تطبيق الويب:  ?token=' + t);
}

/** يعيد ورقة Students كملف CSV لمن يملك الرمز فقط */
function doGet(e) {
  var token = PropertiesService.getScriptProperties().getProperty('API_TOKEN');
  if (!token || !e || !e.parameter || e.parameter.token !== token) {
    return ContentService.createTextOutput('forbidden');
  }
  var sh = SpreadsheetApp.getActive().getSheetByName(CONFIG.SHEET);
  var tz = Session.getScriptTimeZone();
  var rows = sh.getDataRange().getValues().map(function (r) {
    return r.map(function (c) {
      if (c instanceof Date) c = Utilities.formatDate(c, tz, 'yyyy-MM-dd HH:mm');
      c = String(c);
      return /[",\n\r]/.test(c) ? '"' + c.replace(/"/g, '""') + '"' : c;
    }).join(',');
  });
  return ContentService.createTextOutput(rows.join('\n')).setMimeType(ContentService.MimeType.CSV);
}

// ───────── أدوات ─────────
function findRow(sh, email) {
  var last = sh.getLastRow();
  if (last < 2) return 0;
  var emails = sh.getRange(2, COL.EMAIL, last - 1, 1).getValues();
  for (var i = 0; i < emails.length; i++) if (normEmail(emails[i][0]) === email) return i + 2;
  return 0;
}
function setStatus(sh, row, s) { sh.getRange(row, COL.STATUS).setValue(s); }
function normEmail(s) { return String(s || '').replace(/\s+/g, '').toLowerCase(); }
function cleanName(s) { return String(s || '').replace(/[\u200B-\u200F\u202A-\u202E]/g, '').replace(/\s+/g, ' ').trim(); }
function esc(s) { return String(s).replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
