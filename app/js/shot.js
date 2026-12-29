// 📸 Lớp phủ chụp màn hình (shot.html, PLAN.md 20): nối chuột / phím với canvas.
// Mọi toạ độ lưu theo pixel ảnh (pixel thật của màn hình) để ảnh xuất ra đúng từng pixel
// ở mọi tỉ lệ DPI; hình học nằm ở shot-core.js. Rust (shot.rs) giữ khung hình gốc, đặt
// ảnh vào clipboard, mở hộp Lưu file và huỷ cửa sổ.
(function () {
  const { invoke, log } = window.DC;
  const C = window.ShotCore;
  const $ = (id) => document.getElementById(id);
  const T = (key, vars) => window.I18n.t(key, vars);

  const img = $('frame');
  const canvas = $('layer');
  const ctx = canvas.getContext('2d');
  const tools = $('tools'); // cột đứng: công cụ vẽ, màu, hoàn tác
  const toolbar = $('toolbar'); // hàng ngang: đọc chữ, ghim, chép, lưu, đóng
  const statusEl = $('status');
  const textIn = $('textIn');

  const COLORS = ['#ff3b30', '#ffcc00', '#34c759', '#0a84ff', '#ffffff', '#111111'];
  const ERR_CODES = ['image', 'clipboard', 'write', 'noocr', 'notext', 'ocr', 'pins', 'nokey', 'big'];
  // Tên các ngôn ngữ OCR Windows đã cài, để câu hướng dẫn nói rõ máy đang đọc được gì.
  let ocrLangNames = '';

  let W = 0; // cỡ ảnh = cỡ màn hình tính bằng pixel thật
  let H = 0;
  let sel = null; // vùng chọn đã chốt { x, y, w, h }
  let shapes = []; // nét chú thích đã vẽ, theo thứ tự (hoàn tác = bỏ cái cuối)
  let tool = 'select'; // 'select' | 'pen' | 'line' | 'arrow' | 'rect' | 'ellipse' | 'marker' | 'text' | 'step' | 'blur' | 'sticker'
  // 🤖 Đọc chữ bằng AI (Rust: shot_ai_mode): 'always' | 'ask' | 'never'. Hỏi lúc mở; chưa
  // có câu trả lời thì coi như 'never' (không gửi ảnh đi khi chưa chắc).
  let aiMode = 'never';
  // Nút 🤖 trên thanh công cụ: bấm là đọc chữ bằng AI rồi dịch luôn (OCR của Windows không
  // báo lỗi khi gặp ngôn ngữ nó không có gói, chỉ trả chữ rác, nên phải có lối đi thẳng tới
  // AI). Chỉ hiện ở chế độ 'ask'; ở 'always' thì 🌐 / 📄 đã đọc bằng AI sẵn.
  // Trang chờ sẵn từ trước khi bấm phím, nên chế độ AI và danh sách OCR hỏi lại ở mỗi lần chụp
  // (người dùng có thể vừa đổi Cài đặt).
  function askSettings() {
    invoke('shot_ocr_langs').then((list) => { ocrLangNames = list.map(([, name]) => name).join(', '); }).catch(() => {});
    invoke('shot_ai_mode').then((m) => {
      aiMode = String(m);
      $('aiBtn').style.display = aiMode === 'ask' ? '' : 'none';
      placeToolbar(); // thanh công cụ vừa rộng thêm một nút
    }).catch(() => {});
  }
  const mosaic = document.createElement('canvas'); // canvas tạm cho ô khảm, dùng lại
  let color = COLORS[0];
  let width = C.DEFAULT_WIDTH; // nấc độ dày nét, lăn chuột để đổi
  let widthTimer = 0;
  let drag = null; // { kind: 'sel', mode, start, x0, y0, rect } | { kind: 'shape', shape } | { kind: 'sticker', s, dx, dy }
  const picker = $('picker'); // bảng chọn sticker
  let stickerEl = null; // hình đang chọn (chính <img> trong bảng, đã nạp xong)
  let stickerSize = C.STICKER_SIZE; // cạnh dài (CSS px) của cái sắp gắn
  let ghost = null; // [x, y]: bóng mờ của sticker sắp gắn, đi theo con trỏ
  let textAt = null; // chỗ đang gõ chữ (pixel ảnh)
  let busy = false; // đang chép / lưu
  let queued = false;

  // Pixel ảnh trên mỗi CSS px, theo từng chiều (≈ devicePixelRatio; đo trực tiếp để lệch
  // 1–2 px do bo cỡ cửa sổ không làm sai toạ độ).
  const kx = () => (W && window.innerWidth ? W / window.innerWidth : 1);
  const ky = () => (H && window.innerHeight ? H / window.innerHeight : 1);
  const toImg = (e) => [e.clientX * kx(), e.clientY * ky()];

  // ─── Vẽ ────────────────────────────────────────────────────────────────────

  /**
   * ▦ Làm mờ: vẽ lại vùng ảnh GỐC bên dưới thành các ô khảm to (thu vùng đó về lưới
   * cols × rows rồi phóng lại không làm mịn). Lấy từ ảnh gốc chứ không từ canvas, nên
   * không phụ thuộc thứ tự vẽ và không bao giờ để lộ pixel thật.
   */
  function paintBlur(c, s) {
    const r = C.cropRect(C.normRect(s.x1, s.y1, s.x2, s.y2), W, H);
    if (r.w < 1 || r.h < 1) return;
    const g = C.mosaicGrid(r.w, r.h, C.mosaicBlock(r.w, r.h, s.k));
    mosaic.width = g.cols;
    mosaic.height = g.rows;
    const m = mosaic.getContext('2d');
    m.imageSmoothingEnabled = true;
    m.imageSmoothingQuality = 'high';
    m.drawImage(img, r.x, r.y, r.w, r.h, 0, 0, g.cols, g.rows);
    c.save();
    c.imageSmoothingEnabled = false;
    c.drawImage(mosaic, 0, 0, g.cols, g.rows, r.x, r.y, r.w, r.h);
    c.restore();
  }

  function paintShape(c, s) {
    if (s.type === 'blur') { paintBlur(c, s); return; }
    c.save();
    c.strokeStyle = s.color;
    c.fillStyle = s.color;
    c.lineWidth = s.lw;
    c.lineCap = 'round';
    c.lineJoin = 'round';
    if (s.type === 'pen' || s.type === 'marker') {
      // Bút dạ quang: nét to, trong mờ. Vẽ cả nét bằng một lần stroke nên chỗ nét tự cắt
      // nhau không bị đậm lên.
      if (s.type === 'marker') c.globalAlpha = 0.4;
      c.beginPath();
      s.pts.forEach(([x, y], i) => (i ? c.lineTo(x, y) : c.moveTo(x, y)));
      c.stroke();
    } else if (s.type === 'rect') {
      const r = C.normRect(s.x1, s.y1, s.x2, s.y2);
      c.strokeRect(r.x, r.y, r.w, r.h);
    } else if (s.type === 'ellipse') {
      c.beginPath();
      c.ellipse((s.x1 + s.x2) / 2, (s.y1 + s.y2) / 2, Math.abs(s.x2 - s.x1) / 2, Math.abs(s.y2 - s.y1) / 2, 0, 0, Math.PI * 2);
      c.stroke();
    } else if (s.type === 'sticker') {
      c.imageSmoothingQuality = 'high';
      c.drawImage(s.el, s.x - s.w / 2, s.y - s.h / 2, s.w, s.h);
    } else if (s.type === 'line') {
      c.beginPath();
      c.moveTo(s.x1, s.y1);
      c.lineTo(s.x2, s.y2);
      c.stroke();
    } else if (s.type === 'arrow') {
      const a = C.arrowShape(s.x1, s.y1, s.x2, s.y2, s.lw, s.k);
      if (a) {
        c.beginPath();
        c.moveTo(s.x1, s.y1);
        c.lineTo(a.neck[0], a.neck[1]);
        c.stroke();
        c.beginPath();
        c.moveTo(s.x2, s.y2);
        c.lineTo(a.head[0][0], a.head[0][1]);
        c.lineTo(a.head[1][0], a.head[1][1]);
        c.closePath();
        c.fill();
      }
    } else if (s.type === 'step') {
      // ① Vòng tròn đánh số: nền màu đang chọn, viền mảnh + số tương phản.
      const ink = C.inkOn(s.color);
      c.beginPath();
      c.arc(s.x, s.y, s.r, 0, Math.PI * 2);
      c.fill();
      c.lineWidth = Math.max(1, s.r / 8);
      c.strokeStyle = ink === '#ffffff' ? 'rgba(255,255,255,0.9)' : 'rgba(0,0,0,0.7)';
      c.stroke();
      c.fillStyle = ink;
      c.font = `700 ${s.r * (s.n > 9 ? 1.0 : 1.25)}px "Segoe UI", sans-serif`;
      c.textAlign = 'center';
      c.textBaseline = 'middle';
      c.fillText(String(s.n), s.x, s.y + s.r * 0.06);
    } else if (s.type === 'text') {
      c.font = `600 ${s.size}px "Segoe UI", sans-serif`;
      c.textBaseline = 'top';
      // Viền mảnh tương phản để chữ đọc được trên mọi nền.
      c.lineWidth = Math.max(1, s.size / 9);
      c.strokeStyle = s.color === '#111111' ? 'rgba(255,255,255,0.75)' : 'rgba(0,0,0,0.55)';
      c.strokeText(s.text, s.x, s.y);
      c.fillText(s.text, s.x, s.y);
    }
    c.restore();
  }

  const liveSel = () => (drag && drag.kind === 'sel' && drag.rect ? drag.rect : sel);

  function draw() {
    queued = false;
    if (!W) return;
    const u = kx();
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = 'rgba(0, 0, 0, 0.45)';
    ctx.fillRect(0, 0, W, H);
    const r = liveSel();
    if (!C.usable(r)) return;

    // Vùng chọn: khoét lớp tối để lộ ảnh gốc, rồi vẽ nét chú thích (cắt theo vùng chọn).
    ctx.clearRect(r.x, r.y, r.w, r.h);
    ctx.save();
    ctx.beginPath();
    ctx.rect(r.x, r.y, r.w, r.h);
    ctx.clip();
    shapes.forEach((s) => paintShape(ctx, s));
    if (drag && drag.kind === 'shape') paintShape(ctx, drag.shape);
    if (ghost && !drag) {
      ctx.globalAlpha = 0.55;
      paintShape(ctx, newSticker(ghost[0], ghost[1]));
    }
    ctx.restore();

    // Viền nét đứt hai màu: thấy được trên cả nền sáng lẫn nền tối.
    ctx.lineWidth = Math.max(1, Math.round(u));
    ctx.strokeStyle = 'rgba(0, 0, 0, 0.7)';
    ctx.strokeRect(r.x, r.y, r.w, r.h);
    ctx.setLineDash([6 * u, 4 * u]);
    ctx.strokeStyle = '#fff';
    ctx.strokeRect(r.x, r.y, r.w, r.h);
    ctx.setLineDash([]);

    // 8 tay nắm.
    const hs = 7 * u;
    const pts = C.handlePoints(r);
    for (const name of C.HANDLES) {
      const [hx, hy] = pts[name];
      ctx.fillStyle = '#fff';
      ctx.fillRect(hx - hs / 2, hy - hs / 2, hs, hs);
      ctx.strokeStyle = 'rgba(0, 0, 0, 0.75)';
      ctx.strokeRect(hx - hs / 2, hy - hs / 2, hs, hs);
    }

    // Nhãn kích thước (pixel thật), phía trên góc trái; sát mép trên thì chui vào trong.
    const label = `${r.w} × ${r.h}`;
    ctx.font = `600 ${12 * u}px "Segoe UI", sans-serif`;
    ctx.textBaseline = 'middle';
    const lw = ctx.measureText(label).width + 12 * u;
    const lh = 20 * u;
    const ly = r.y - lh - 6 * u >= 0 ? r.y - lh - 6 * u : r.y + 6 * u;
    const lx = Math.min(r.x, W - lw);
    ctx.fillStyle = 'rgba(20, 20, 28, 0.85)';
    ctx.fillRect(lx, ly, lw, lh);
    ctx.fillStyle = '#fff';
    ctx.fillText(label, lx + 6 * u, ly + lh / 2);
  }

  function redraw() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(draw);
  }

  // ─── Thanh công cụ ─────────────────────────────────────────────────────────

  function placeToolbar() {
    const show = C.usable(sel) && !(drag && drag.kind === 'sel');
    toolbar.classList.toggle('show', show);
    tools.classList.toggle('show', show);
    $('hint').style.display = C.usable(liveSel()) || drag ? 'none' : '';
    if (!show) {
      statusEl.classList.remove('show');
      closePicker();
      return;
    }
    const css = { x: sel.x / kx(), y: sel.y / ky(), w: sel.w / kx(), h: sel.h / ky() };
    const box = toolbar.getBoundingClientRect();
    const p = C.toolbarPos(css, { w: box.width, h: box.height }, window.innerWidth, window.innerHeight, 8);
    toolbar.style.left = p.x + 'px';
    toolbar.style.top = p.y + 'px';
    const side = tools.getBoundingClientRect();
    const v = C.sidebarPos(css, { w: side.width, h: side.height }, { x: p.x, y: p.y, w: box.width, h: box.height }, window.innerWidth, window.innerHeight, 8);
    tools.style.left = v.x + 'px';
    tools.style.top = v.y + 'px';
    placePicker();
    placeStatus();
  }

  /** Dòng trạng thái nằm ngay dưới thanh ngang, hết chỗ thì lên trên (đo cỡ thật vì có lúc kèm nút). */
  function placeStatus() {
    if (!statusEl.classList.contains('show')) return;
    const bar = toolbar.getBoundingClientRect();
    statusEl.style.left = '0px'; // đo bề rộng khi chưa bị mép phải màn hình ép lại
    const s = statusEl.getBoundingClientRect();
    const below = bar.bottom + 6;
    const y = below + s.height <= window.innerHeight ? below : Math.max(0, bar.top - 6 - s.height);
    let x = Math.max(0, Math.min(bar.left, window.innerWidth - s.width));
    // Đừng che cột công cụ: vướng thì né sang trái nó, hết chỗ thì sang phải.
    const v = tools.getBoundingClientRect();
    if (x < v.right && v.left < x + s.width && y < v.bottom && v.top < y + s.height) {
      x = v.left - 6 - s.width >= 0 ? v.left - 6 - s.width : Math.min(v.right + 6, window.innerWidth - s.width);
    }
    statusEl.style.left = x + 'px';
    statusEl.style.top = y + 'px';
  }

  /** `actions` = [{ label, run }]: thêm các nút vào dòng trạng thái (vd "Đọc bằng AI"). */
  function setStatus(msg, kind, actions) {
    statusEl.textContent = msg || '';
    statusEl.className = (msg ? 'show' : '') + (kind ? ' ' + kind : '');
    if (!msg) return;
    for (const action of actions || []) {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = action.label;
      b.addEventListener('click', action.run);
      statusEl.appendChild(b);
    }
    placeStatus();
  }

  function setTool(next) {
    commitText();
    closePicker();
    ghost = null;
    tool = tool === next ? 'select' : next; // bấm lại công cụ đang bật = quay về chỉnh vùng chọn
    syncTools();
    redraw();
  }

  function syncTools() {
    tools.querySelectorAll('[data-tool]').forEach((b) => b.classList.toggle('on', b.dataset.tool === tool));
    $('stickerBtn').classList.toggle('on', tool === 'sticker' || pickerOpen());
  }

  // ─── Sticker ───────────────────────────────────────────────────────────────

  const pickerOpen = () => picker.classList.contains('show');

  /** Nút sticker: mở bảng chọn; bấm lại lúc bảng đang mở = đóng, thôi gắn sticker. */
  function togglePicker() {
    commitText();
    if (pickerOpen()) {
      closePicker();
      if (tool === 'sticker') setTool('sticker');
      return;
    }
    if (!picker.childElementCount) fillPicker();
    picker.classList.add('show');
    placePicker();
    syncTools();
  }

  function closePicker() {
    if (!pickerOpen()) return;
    picker.classList.remove('show');
    syncTools();
  }

  function placePicker() {
    if (!pickerOpen()) return;
    const v = tools.getBoundingClientRect();
    const box = picker.getBoundingClientRect();
    const top = $('stickerBtn').getBoundingClientRect().top;
    const p = C.panelPos({ x: v.x, y: v.y, w: v.width, h: v.height }, top, { w: box.width, h: box.height }, window.innerWidth, window.innerHeight, 8);
    picker.style.left = p.x + 'px';
    picker.style.top = p.y + 'px';
  }

  /** Chỉ nạp hình ở lần mở bảng đầu tiên: trang chờ sẵn trong nền không phải giữ 24 ảnh trong RAM. */
  function fillPicker() {
    for (let i = 1; i <= C.STICKER_COUNT; i++) {
      const b = document.createElement('button');
      b.type = 'button';
      b.disabled = true; // nạp xong mới cho chọn
      b.setAttribute('aria-label', T('shot.stickerN', { n: i }));
      const el = document.createElement('img');
      el.alt = '';
      el.draggable = false;
      el.addEventListener('load', () => { b.disabled = false; });
      el.addEventListener('error', () => { log('[shot] không nạp được sticker ' + i); b.remove(); });
      el.src = `media/shot/stickers/${String(i).padStart(2, '0')}.webp`;
      b.addEventListener('click', () => pickSticker(el));
      b.appendChild(el);
      picker.appendChild(b);
    }
  }

  function pickSticker(el) {
    stickerEl = el;
    picker.querySelectorAll('button').forEach((b) => b.classList.toggle('on', b.firstChild === el));
    if (tool !== 'sticker') setTool('sticker');
    else closePicker();
    setStatus(T('shot.stickerHint'));
  }

  function newSticker(x, y) {
    return { type: 'sticker', el: stickerEl, x, y, ...C.fitSize(stickerEl.naturalWidth, stickerEl.naturalHeight, stickerSize * kx()) };
  }

  /** Lăn chuột khi đang gắn sticker: đổi cỡ cái dưới con trỏ, không có thì cỡ của cái sắp gắn. */
  function resizeSticker(x, y, dir) {
    const s = drag ? drag.s : C.stickerAt(shapes, x, y);
    if (s) stickerSize = Math.max(s.w, s.h) / kx();
    stickerSize = C.stepSticker(stickerSize, dir);
    if (s) Object.assign(s, C.fitSize(s.w, s.h, stickerSize * kx()));
    redraw();
  }

  function setColor(next) {
    color = next;
    document.querySelectorAll('#colors button').forEach((b) => b.firstChild.classList.toggle('on', b.dataset.color === color));
    textIn.style.color = color;
  }

  function undo() {
    if (textAt) { cancelText(); return; }
    shapes.pop();
    syncUndo();
    redraw();
  }

  const syncUndo = () => { $('undoBtn').disabled = shapes.length === 0; };

  // ─── Chữ ───────────────────────────────────────────────────────────────────

  function openText(x, y) {
    textAt = { x, y };
    textIn.value = '';
    textIn.style.color = color;
    textIn.style.fontSize = C.strokeFor('text', width) + 'px';
    textIn.style.left = x / kx() + 'px';
    textIn.style.top = y / ky() + 'px';
    textIn.style.display = 'block';
    setTimeout(() => textIn.focus(), 0);
  }

  function cancelText() {
    textAt = null;
    textIn.style.display = 'none';
    textIn.value = '';
  }

  function commitText() {
    if (!textAt) return;
    const text = textIn.value.trim();
    if (text) {
      // Ô gõ có viền 1px + đệm 2px: dịch chữ vào cho trùng chỗ đang thấy.
      shapes.push({ type: 'text', x: textAt.x + 3 * kx(), y: textAt.y + 3 * ky(), text, color, size: C.strokeFor('text', width) * kx() });
      syncUndo();
    }
    cancelText();
    redraw();
  }

  textIn.addEventListener('keydown', (e) => {
    e.stopPropagation(); // phím trong ô chữ không phải phím tắt của lớp phủ
    if (e.key === 'Enter') { e.preventDefault(); commitText(); }
    else if (e.key === 'Escape') { e.preventDefault(); cancelText(); }
  });
  textIn.addEventListener('blur', commitText);

  // ─── Chuột ─────────────────────────────────────────────────────────────────

  canvas.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || busy || !W) return;
    if (pickerOpen()) { closePicker(); return; } // bấm ra ngoài bảng chỉ để đóng bảng
    commitText();
    setStatus('');
    const [x, y] = toImg(e);
    const hit = C.hitTest(sel, x, y, 8 * kx());
    canvas.setPointerCapture(e.pointerId);
    if (tool !== 'select' && hit === 'move') {
      if (tool === 'text') { openText(x, y); e.preventDefault(); return; }
      if (tool === 'sticker') {
        // Bấm vào sticker đã gắn = kéo nó đi; chỗ trống = gắn cái mới (giữ chuột thì kéo luôn).
        let s = C.stickerAt(shapes, x, y);
        if (!s) {
          s = newSticker(x, y);
          shapes.push(s);
          syncUndo();
        }
        ghost = null;
        drag = { kind: 'sticker', s, dx: s.x - x, dy: s.y - y };
        canvas.style.cursor = 'grabbing';
        redraw();
        return;
      }
      if (tool === 'step') {
        // Bấm là đặt luôn một vòng số, không cần kéo.
        shapes.push({ type: 'step', x, y, n: C.nextStep(shapes), color, r: C.strokeFor('step', width) * kx() });
        syncUndo();
        redraw();
        return;
      }
      const free = tool === 'pen' || tool === 'marker'; // nét vẽ tay: chuỗi điểm
      const base = { type: tool, color, lw: C.strokeFor(tool, width) * kx(), k: kx() };
      drag = { kind: 'shape', shape: free ? { ...base, pts: [[x, y]] } : { ...base, x1: x, y1: y, x2: x, y2: y } };
    } else {
      drag = { kind: 'sel', mode: hit, start: sel ? { ...sel } : null, x0: x, y0: y, rect: null };
    }
    placeToolbar();
  });

  canvas.addEventListener('pointermove', (e) => {
    const [x, y] = toImg(e);
    if (!drag) {
      const hit = C.hitTest(sel, x, y, 8 * kx());
      canvas.style.cursor = tool !== 'select' && hit === 'move' ? (tool === 'text' ? 'text' : 'crosshair') : C.cursorFor(hit);
      if (tool === 'sticker') {
        const over = hit === 'move' && C.stickerAt(shapes, x, y);
        if (over) canvas.style.cursor = 'grab';
        ghost = hit === 'move' && !over ? [x, y] : null;
        redraw();
      }
      return;
    }
    if (drag.kind === 'sel') {
      if (drag.mode === 'new') {
        const cand = C.cropRect(C.normRect(drag.x0, drag.y0, x, y), W, H);
        drag.rect = C.usable(cand) ? cand : null; // nhích vài pixel chưa tính là khoanh lại
      } else {
        const cand = C.dragRect(drag.start, drag.mode, x - drag.x0, y - drag.y0, W, H);
        drag.rect = C.usable(cand) ? cand : drag.rect;
      }
      placeToolbar();
    } else if (drag.kind === 'sticker') {
      // Tâm luôn ở trong vùng chọn: kéo lố ra ngoài thì mất dấu, không nắm lại được.
      drag.s.x = Math.min(Math.max(x + drag.dx, sel.x), sel.x + sel.w);
      drag.s.y = Math.min(Math.max(y + drag.dy, sel.y), sel.y + sel.h);
    } else if (drag.shape.pts) {
      drag.shape.pts.push([x, y]);
    } else {
      const s = drag.shape;
      // Giữ Shift: đường thẳng / mũi tên bẻ về ngang, dọc hoặc chéo 45°.
      const straight = e.shiftKey && (s.type === 'line' || s.type === 'arrow');
      const round = e.shiftKey && s.type === 'ellipse'; // Shift: tròn đều
      [s.x2, s.y2] = straight ? C.snapEnd(s.x1, s.y1, x, y) : round ? C.squareEnd(s.x1, s.y1, x, y) : [x, y];
    }
    redraw();
  });

  function endDrag() {
    if (!drag) return;
    if (drag.kind === 'sel') {
      if (drag.rect) sel = drag.rect;
    } else if (drag.kind === 'sticker') {
      canvas.style.cursor = 'grab';
    } else {
      const s = drag.shape;
      const long = s.pts ? s.pts.length > 1 : Math.hypot(s.x2 - s.x1, s.y2 - s.y1) >= 3 * kx();
      if (long) shapes.push(s);
      syncUndo();
    }
    drag = null;
    placeToolbar();
    redraw();
  }
  canvas.addEventListener('pointerup', endDrag);
  canvas.addEventListener('pointercancel', endDrag);
  canvas.addEventListener('pointerleave', () => { if (ghost) { ghost = null; redraw(); } });
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());

  // Lăn chuột: lên = nét dày hơn, xuống = mỏng hơn (chữ thì to / nhỏ). Đang kéo dở một nét
  // hay đang gõ chữ thì đổi luôn trên nét / ô chữ đó để thấy ngay.
  window.addEventListener('wheel', (e) => {
    e.preventDefault();
    if (busy || !e.deltaY || pickerOpen()) return;
    if (tool === 'sticker' && (!drag || drag.kind === 'sticker')) { resizeSticker(...toImg(e), e.deltaY < 0 ? 1 : -1); return; }
    width = C.stepWidth(width, e.deltaY < 0 ? 1 : -1);
    if (drag && drag.kind === 'shape') drag.shape.lw = C.strokeFor(drag.shape.type, width) * kx();
    if (textAt) textIn.style.fontSize = C.strokeFor('text', width) + 'px';
    setStatus(T('shot.width', { n: width }));
    clearTimeout(widthTimer);
    widthTimer = setTimeout(() => setStatus(''), 900);
    redraw();
  }, { passive: false });

  // ─── Xuất ảnh ──────────────────────────────────────────────────────────────

  /**
   * PNG (data URL) của vùng chọn: phần ảnh gốc được cắt + các nét chú thích.
   * `plain`: bỏ nét chú thích và phóng `scale` lần (ảnh đưa cho bộ đọc chữ). Vùng đã làm
   * mờ hay bị sticker đè thì ở ảnh nào cũng vậy: người dùng che nó đi thì bộ đọc chữ (nhất là AI, vì ảnh rời
   * máy) cũng không được thấy.
   */
  function render(plain, scale = 1) {
    const out = document.createElement('canvas');
    out.width = Math.max(1, Math.round(sel.w * scale));
    out.height = Math.max(1, Math.round(sel.h * scale));
    const c = out.getContext('2d');
    c.imageSmoothingQuality = 'high';
    c.drawImage(img, sel.x, sel.y, sel.w, sel.h, 0, 0, out.width, out.height);
    const sx = out.width / sel.w;
    const sy = out.height / sel.h;
    c.setTransform(sx, 0, 0, sy, -sel.x * sx, -sel.y * sy);
    shapes.forEach((s) => { if (!plain || C.covers(s)) paintShape(c, s); });
    return out.toDataURL('image/png');
  }

  /** Ảnh gửi cho AI: thu nhỏ dần cho tới khi vừa trần cỡ; vẫn quá lớn thì null. */
  function renderForAi() {
    let scale = C.aiScale(sel.w, sel.h);
    for (let i = 0; i < 5; i++) {
      const png = render(true, scale);
      if (png.length <= C.AI_MAX_CHARS) return png;
      scale *= 0.75;
    }
    return null;
  }

  const errText = (e) => {
    const code = String(e);
    // Lỗi từ nhà cung cấp AI đi kèm lý do thật (hết hạn mức, sai key, mất mạng...).
    if (code.startsWith('ai:')) return T('shot.err.ai', { msg: code.slice(3) });
    if (code === 'lang') return T('shot.err.lang', { langs: ocrLangNames || T('shot.langNone') });
    return T(ERR_CODES.includes(code) ? 'shot.err.' + code : 'shot.err.fail');
  };

  /**
   * Kết thúc lần chụp theo `kind`: 'copy' (chép ảnh), 'save' (lưu file), 'translate' / 'text'
   * (đọc chữ trong ảnh rồi dịch / chép chữ), 'reply' (gợi ý câu trả lời cho tin nhắn trong ảnh:
   * gửi thẳng ảnh, hoặc chỉ gửi chữ Windows đọc được khi Cài đặt không cho AI đọc ảnh), 'pin'
   * (ghim lên màn hình). Xong thì Rust tự đóng cửa sổ; lỗi thì ở lại và báo lý do.
   * `engine` = 'ai': người dùng vừa bấm "Đọc bằng AI" (đọc chữ bằng mô hình AI thay cho OCR của
   * Windows); 'force': dùng kết quả của Windows dù nó có vẻ đã bỏ sót phần lớn chữ (lỗi "lang").
   */
  async function finish(kind, engine) {
    commitText();
    closePicker();
    if (busy || !C.usable(sel)) return;
    busy = true;
    clearTimeout(widthTimer);
    const reading = kind === 'translate' || kind === 'text' || kind === 'reply';
    const ai = reading && aiMode !== 'never' && (engine === 'ai' || aiMode === 'always' || kind === 'reply');
    setStatus(T(kind === 'reply' && ai ? 'shot.working' : ai ? 'shot.readingAi' : reading ? 'shot.reading' : 'shot.working'));
    try {
      await frameReady; // lớp phủ hiện trước khi ảnh tới: thao tác thật nhanh thì chờ ảnh
      if (kind === 'save') {
        const done = await invoke('shot_save', { png: render(), name: C.fileName(new Date()) });
        if (!done) setStatus(''); // bấm Huỷ ở hộp Lưu: ở lại để chép hoặc lưu lại
      } else if (reading) {
        const png = ai ? renderForAi() : render(true, C.ocrScale(sel.w, sel.h));
        if (!png) throw 'big';
        if (kind === 'reply' && ai) await invoke('shot_reply', { png });
        else await invoke('shot_ocr', { png, action: kind === 'text' ? 'copy' : kind, engine: ai ? 'ai' : 'windows', force: engine === 'force' });
      } else if (kind === 'pin') {
        await invoke('shot_pin', { png: render(), x: sel.x, y: sel.y, w: sel.w, h: sel.h });
      } else {
        await invoke('shot_copy', { png: render() });
      }
    } catch (e) {
      log('[shot] ' + kind + ': ' + e);
      // Windows không đọc được: mời đọc bằng AI. Ảnh chỉ được gửi đi sau cú bấm này.
      const code = String(e);
      const actions = [];
      // Ảnh có chữ mà Windows không có gói OCR cho ngôn ngữ đó: dẫn tới chỗ cài, và vẫn cho
      // dùng kết quả nếu phép đo đoán sai (ảnh nhiều biểu tượng / hình vẽ).
      if (code === 'lang') actions.push({ label: T('shot.langOpen'), run: () => invoke('shot_open_lang_settings') });
      if (reading && !ai && C.aiFallback(code, aiMode)) actions.push({ label: T('shot.aiBtn'), run: () => finish(kind, 'ai') });
      if (code === 'lang') actions.push({ label: T('shot.langForce'), run: () => finish(kind, 'force') });
      setStatus(errText(e), 'err', actions);
    }
    busy = false;
  }

  const close = () => invoke('shot_close');

  // ─── Phím + nút ────────────────────────────────────────────────────────────

  window.addEventListener('keydown', (e) => {
    const key = e.key.toLowerCase();
    if (e.key === 'Escape') {
      e.preventDefault();
      if (pickerOpen()) closePicker(); // Esc đầu chỉ đóng bảng sticker
      else close();
      return;
    }
    if (!(e.ctrlKey || e.metaKey)) return;
    if (key === 'c') { e.preventDefault(); finish('copy'); }
    else if (key === 's') { e.preventDefault(); finish('save'); }
    else if (key === 'z') { e.preventDefault(); undo(); }
    else if (key === 'a' && W && !busy) {
      e.preventDefault();
      sel = { x: 0, y: 0, w: W, h: H }; // chọn cả màn hình
      placeToolbar();
      redraw();
    }
  });

  tools.querySelectorAll('[data-tool]').forEach((b) => b.addEventListener('click', () => setTool(b.dataset.tool)));
  $('stickerBtn').addEventListener('click', togglePicker);
  $('undoBtn').addEventListener('click', undo);
  $('copyBtn').addEventListener('click', () => finish('copy'));
  $('saveBtn').addEventListener('click', () => finish('save'));
  $('aiBtn').addEventListener('click', () => finish('translate', 'ai'));
  $('ocrBtn').addEventListener('click', () => finish('translate'));
  $('textBtn').addEventListener('click', () => finish('text'));
  $('replyBtn').addEventListener('click', () => finish('reply'));
  $('pinBtn').addEventListener('click', () => finish('pin'));
  $('closeBtn').addEventListener('click', close);
  // Bấm nút không được lấy focus khỏi ô chữ đang gõ (blur = chốt chữ) trước khi kịp đổi màu.
  tools.addEventListener('pointerdown', (e) => { if (e.target.closest('#colors')) e.preventDefault(); });

  for (const c of COLORS) {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.color = c;
    b.title = c;
    const dot = document.createElement('span');
    dot.className = 'swatch';
    dot.style.background = c;
    b.appendChild(dot);
    b.addEventListener('click', () => setColor(c));
    $('colors').appendChild(b);
  }
  setColor(color);
  syncUndo();

  window.addEventListener('resize', () => { placeToolbar(); redraw(); });

  // ─── Nạp khung hình ────────────────────────────────────────────────────────

  function fail(why) {
    log('[shot] không nạp được khung hình: ' + why);
    close();
  }

  // Cửa sổ được dựng sẵn và ẩn (shot.rs: warm), mỗi lần nạp trang phục vụ đúng một lần chụp.
  let taken = false; // đã nhận khung hình (hoặc trang sắp nạp lại): không nhận thêm

  // Rust gọi khi đóng lớp phủ: nạp lại trang cho sạch. Khoá trước, kẻo lần chụp tới gửi
  // "shot-go" vào đúng trang sắp mất này.
  window.shotReset = () => { taken = true; location.reload(); };

  /** Chờ tới lượt vẽ kế tiếp; rAF không chạy (cửa sổ bị coi là khuất) thì thôi chờ. */
  const painted = () => new Promise((done) => {
    requestAnimationFrame(done);
    setTimeout(done, 200);
  });

  let frameLoaded;
  const frameReady = new Promise((done) => { frameLoaded = done; });
  let loaded = false;

  /** Biết cỡ ảnh là phủ lớp tối và hiện ra luôn; ảnh tới sau nằm bên dưới, mắt không thấy khác. */
  async function begin(w, h) {
    if (W) return;
    W = w;
    H = h;
    canvas.width = W;
    canvas.height = H;
    draw();
    setTimeout(() => { if (!loaded) fail('chờ ảnh quá lâu'); }, 8000);
    await invoke('shot_ready'); // cửa sổ vẫn còn che, chờ vẽ xong mới lộ ra
    await painted();
    invoke('shot_reveal');
    askSettings();
  }

  /** `size` = [w, h] khi Rust vừa báo có khung hình; không có thì chỉ là hỏi thử lúc nạp trang. */
  async function load(size) {
    if (taken) return;
    if (size) await begin(size[0], size[1]); // hiện trước đã: nhận + giải mã ảnh làm nghẽn khung vẽ đầu
    if (taken) return;
    let buf;
    try {
      buf = await invoke('shot_frame'); // byte thô của file BMP
    } catch (_) {
      return; // chưa ai chụp, hoặc lượt hỏi kia đã lấy rồi (hỏng thật thì hẹn giờ ở begin dọn)
    }
    if (taken) return;
    taken = true;
    // Blob cùng nguồn với trang: canvas xuất ảnh được (ảnh từ nguồn khác sẽ làm canvas bị khoá).
    img.src = URL.createObjectURL(new Blob([buf], { type: 'image/bmp' }));
    try {
      await img.decode();
    } catch (_) {
      fail('WebView không giải mã được BMP');
      return;
    }
    loaded = true;
    frameLoaded();
    if (!W) begin(img.naturalWidth, img.naturalHeight);
    else if (shapes.length || drag) redraw(); // ô làm mờ vẽ lúc chưa có ảnh: giờ mới có gì để khảm
  }

  // Nghe trước rồi mới hỏi thử: khung hình tới lúc nào cũng có một trong hai lối nhận.
  window.DC.listen('shot-go', (e) => load(e.payload)).then(() => load(null));
})();
