// Quick-translate window: fetch the selection, translate with the default
// context, show the result + a Copy button. 💬 opens reply suggestions right below (popup-reply.js).
(function () {
  const { invoke, listen, log } = window.DC;
  const $ = (id) => document.getElementById(id);
  const T = (key, vars) => window.I18n.t(key, vars);
  let lastResult = '';
  let lastSource = '';
  // Lần bắt chữ đang hiện (seq) và có dán đè lại được vào app nguồn không.
  let lastSeq = 0;
  let canReplace = false;
  // Chữ đến từ OCR của Windows và app còn giữ ảnh: đọc lại bằng AI được (nút 🤖).
  let canReread = false;
  // Chữ chờ đang hiện ở khung bản dịch / nội dung gốc (khoá i18n), '' = đang hiện văn bản thật.
  let resultKey = '';
  let sourceKey = '';

  // --- Cửa sổ tự co/giãn chiều cao theo nội dung -------------------------
  const TAURI = window.__TAURI__ || {};
  const getWin =
    (TAURI.window && TAURI.window.getCurrentWindow) ||
    (TAURI.webviewWindow && TAURI.webviewWindow.getCurrentWebviewWindow);
  const MIN_H = 90;   // logical px — đủ cho 1 dòng + icon
  const MAX_H = 620;
  const MAX_H_REPLY = 720; // đang mở phần gợi ý trả lời: có tới ba thẻ

  // Trừ thanh tiêu đề: màn hình thấp thì cuộn trong cửa sổ, đừng cao hơn cả màn hình.
  const maxHeight = () =>
    Math.min(document.body.classList.contains('replying') ? MAX_H_REPLY : MAX_H, (window.screen.availHeight || 9999) - 48);

  let fitting = false;
  let refit = false; // có yêu cầu fit đến trong lúc đang fit → chạy bù 1 lần
  async function fitHeight() {
    if (!getWin) return;
    if (fitting) { refit = true; return; }
    fitting = true;
    try {
      const win = getWin();
      const LogicalSize =
        (TAURI.window && TAURI.window.LogicalSize) || (TAURI.dpi && TAURI.dpi.LogicalSize);
      // Chiều cao nội dung = #wrap + padding trên/dưới của body.
      const wrap = $('wrap');
      const pad = parseFloat(getComputedStyle(document.body).paddingTop) || 0;
      const want = Math.round(
        Math.max(MIN_H, Math.min(maxHeight(), wrap.getBoundingClientRect().height + pad * 2))
      );
      // Bề rộng giữ nguyên (đổi theo tỉ lệ DPI về logical px).
      const dpr = window.devicePixelRatio || 1;
      const cur = await win.innerSize();
      const curH = Math.round(cur.height / dpr);
      if (Math.abs(curH - want) <= 2) return; // đã vừa, khỏi nhấp nháy
      const w = Math.round(cur.width / dpr);
      if (LogicalSize) await win.setSize(new LogicalSize(w, want));
      else await win.setSize({ type: 'Logical', width: w, height: want });
      // Dài ra ở sát đáy màn hình thì phần mới nằm ngoài: Rust đẩy cửa sổ lên cho vừa.
      if (want > curH) await invoke('keep_on_screen');
    } catch (e) {
      log('[quick] fitHeight: ' + e);
    } finally {
      fitting = false;
      if (refit) { refit = false; requestAnimationFrame(fitHeight); }
    }
  }
  // Bám mọi thay đổi chiều cao nội dung (dịch xong, bật/tắt nội dung gốc,
  // hiện status, người dùng kéo rộng cửa sổ làm chữ xuống dòng lại).
  if (window.ResizeObserver) {
    new ResizeObserver(() => fitHeight()).observe($('wrap'));
  }

  function setStatus(msg, kind) {
    const el = $('status');
    el.className = 'status' + (kind ? ' ' + kind : '');
    el.textContent = msg || '';
  }

  async function run() {
    lastResult = '';
    lastSource = '';
    canReplace = false;
    canReread = false;
    paintReplace();
    paintReread();
    $('foot').hidden = true;
    showReply(false);
    window.ReplyPanel.reset();
    $('source').textContent = '...';
    resultKey = 'quick.translating';
    sourceKey = '';
    $('result').textContent = T(resultKey);
    $('result').classList.add('empty');
    setSourceVisible(false); // mỗi lần dịch mới lại thu gọn về chỉ bản dịch
    setStatus('');
    let sel;
    try {
      sel = await invoke('get_selection');
    } catch (e) {
      setStatus(String(e), 'err');
      return;
    }
    if (!sel || !sel.text) {
      sourceKey = 'quick.noText';
      resultKey = 'quick.noSelection';
      $('source').textContent = T(sourceKey);
      $('result').textContent = T(resultKey);
      return;
    }
    $('source').textContent = sel.text;
    lastSource = sel.text;
    lastSeq = sel.seq || 0;
    canReplace = !!sel.replace;
    canReread = !!sel.reread;
    paintReread();
    $('foot').hidden = false; // khỏi chờ dịch xong mới trả lời được
    try {
      // Empty context → Rust falls back to the default context from Settings.
      // Rust tự lấy đích + ngữ cảnh từ Cài đặt; đoạn đã là ngôn ngữ đích thì mô hình dịch
      // sang ngôn ngữ thứ hai và báo `already`.
      const res = await invoke('llm_translate_quick', { text: sel.text });
      const out = res.text;
      lastResult = out;
      resultKey = '';
      $('result').textContent = out;
      $('result').classList.remove('empty');
      paintReplace();
      if (res.already) {
        setStatus(T('quick.already', { from: T('quick.lang.' + res.from), to: T('quick.lang.' + res.lang) }));
      }
    } catch (e) {
      resultKey = '';
      $('result').textContent = '';
      setStatus(String(e), 'err');
    }
  }

  // Copy + nháy dấu ✓ ngay trên icon (gọn hơn dòng status).
  async function copyWithFeedback(btn, text) {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      btn.textContent = '✓';
      setTimeout(() => { btn.textContent = '📋'; }, 1000);
    } catch (e) {
      setStatus(T('quick.copyFail'), 'err');
    }
  }

  $('copyBtn').addEventListener('click', (e) => copyWithFeedback(e.currentTarget, lastResult));
  $('copySrcBtn').addEventListener('click', (e) => copyWithFeedback(e.currentTarget, lastSource));

  // 🔁 Thay: dán bản dịch đè lên đoạn đang bôi đen ở app nguồn (Rust lo đổi focus + Ctrl+V,
  // xong thì tự ẩn cửa sổ này). Lỗi là mã, dịch ở đây.
  function paintReplace() {
    $('replaceBtn').style.display = canReplace && lastResult ? '' : 'none';
  }
  $('replaceBtn').addEventListener('click', async () => {
    if (!canReplace || !lastResult) return;
    const btn = $('replaceBtn');
    btn.disabled = true;
    setStatus('');
    try {
      await invoke('replace_selection', { seq: lastSeq, text: lastResult });
      canReplace = false; // đoạn bôi đen đã bị thay, không dán chồng lần hai
    } catch (e) {
      const code = String(e);
      if (code === 'stale') canReplace = false;
      setStatus(T(['stale', 'focus', 'clipboard'].includes(code) ? 'replace.err.' + code : 'replace.err.fail'), 'err');
    }
    btn.disabled = false;
    paintReplace();
  });

  // 💬 Gợi ý trả lời cho đúng đoạn đang hiện, mở ra ngay dưới bản dịch.
  function showReply(on) {
    $('reply').hidden = !on;
    document.body.classList.toggle('replying', on);
  }
  window.ReplyPanel.init({
    manual: () => false,
    source: () => ({ text: lastSource, imageSeq: 0 }),
    gotMessage() {},
  });
  $('replyBtn').addEventListener('click', () => {
    $('foot').hidden = true; // từ giờ dùng nút ✨ Gợi ý lại
    showReply(true);
    window.ReplyPanel.suggest();
  });

  // 🤖 Đọc lại bằng AI: OCR của Windows gặp ngôn ngữ nó không có gói thì trả chữ rác chứ
  // không báo lỗi. Rust gửi lại chính vùng ảnh đó cho AI, thay chữ gốc, rồi dịch lại.
  function paintReread() {
    $('rereadBtn').style.display = canReread ? '' : 'none';
  }
  $('rereadBtn').addEventListener('click', async () => {
    if (!canReread) return;
    const btn = $('rereadBtn');
    btn.disabled = true;
    setStatus(T('quick.rereading'));
    try {
      await invoke('shot_reread_ai', { seq: lastSeq });
      btn.disabled = false;
      run();
      return;
    } catch (e) {
      const code = String(e);
      if (code === 'stale') { canReread = false; paintReread(); }
      setStatus(
        code.startsWith('ai:')
          ? T('quick.reread.err.ai', { msg: code.slice(3) })
          : T(['stale', 'nokey', 'notext'].includes(code) ? 'quick.reread.err.' + code : 'quick.reread.err.fail'),
        'err'
      );
    }
    btn.disabled = false;
  });

  // Nội dung gốc ẩn mặc định; nút 👁 bật/tắt.
  function setSourceVisible(on) {
    $('srcBox').classList.toggle('show', on);
    // .dual bật nhãn "Nội dung gốc" / "Bản dịch" để phân biệt 2 khung.
    document.body.classList.toggle('dual', on);
    const btn = $('toggleSrcBtn');
    btn.classList.toggle('on', on);
    btn.title = on ? T('quick.hideSource') : T('quick.showSource');
  }
  $('toggleSrcBtn').addEventListener('click', () => {
    setSourceVisible(!$('srcBox').classList.contains('show'));
  });

  // Đổi ngôn ngữ: vẽ lại chữ chờ và tooltip 👁 (bản dịch đã có thì giữ nguyên).
  window.I18n.onChange(() => {
    if (resultKey) $('result').textContent = T(resultKey);
    if (sourceKey) $('source').textContent = T(sourceKey);
    $('toggleSrcBtn').title = $('srcBox').classList.contains('show') ? T('quick.hideSource') : T('quick.showSource');
    window.ReplyPanel.relabel();
  });

  listen('quick-refresh', run);
  run();
  log('quick.js ready');
})();
