// 📦 Thả file vào pet (Rust: src-tauri/src/file_drop.rs): viền "thả vào đây" lúc file còn lơ
// lửng, rồi thẻ hỏi → tiến độ → kết quả. Rust gửi sẵn mọi câu; ở đây chỉ có chữ trên nút.
// Trang chỉ gửi về mã của lần thả và nút đã bấm, không bao giờ biết đường dẫn file.
//
// Thẻ báo hộp của mình cho Rust (`filedrop:rect`) để bấm được cả lúc click-through, như thẻ
// ❓ Hướng dẫn (tour.js).
import { vscode } from './core.js';

export const LABELS = {
  vi: {
    title: 'Nén và giải nén file',
    sevenZ: 'Nén .7z', sevenZHint: 'nhỏ nhất',
    zip: 'Nén .zip', zipHint: 'máy nào cũng mở',
    unpack: 'Giải nén', open: 'Mở bằng app khác', no: 'Thôi', stop: 'Dừng', show: 'Mở thư mục', close: 'Đóng',
  },
  ja: {
    title: 'ファイルの圧縮と解凍',
    sevenZ: '.7z で圧縮', sevenZHint: '一番小さい',
    zip: '.zip で圧縮', zipHint: 'どのPCでも開ける',
    unpack: '解凍する', open: 'ほかのアプリで開く', no: 'やめる', stop: '中止', show: 'フォルダーを開く', close: '閉じる',
  },
  en: {
    title: 'Compress and unpack files',
    sevenZ: 'Make .7z', sevenZHint: 'smallest',
    zip: 'Make .zip', zipHint: 'opens anywhere',
    unpack: 'Unpack', open: 'Open with another app', no: 'No thanks', stop: 'Stop', show: 'Show in folder', close: 'Close',
  },
};
// Không ai bấm gì thì thẻ tự đóng. Đang chạy thì không bao giờ tự đóng.
const IDLE_CLOSE_MS = { ask: 90_000, done: 60_000, error: 60_000, stopped: 6_000 };
// Nới hộp báo cho Rust một chút, như tour.js.
const RECT_PAD = 6;

/** Nút của thẻ: [nhãn, lệnh gửi về, action, chú thích dưới nút, nút chính]. Lệnh null = chỉ đóng. */
export function buttonsFor(data, L) {
  if (data.state === 'run') return [[L.stop, 'filedrop:cancel']];
  if (data.state === 'done') return [[L.close, 'filedrop:close'], [L.show, 'filedrop:show', null, null, true]];
  if (data.state !== 'ask') return [[L.close, 'filedrop:close']];
  const no = [L.no, 'filedrop:close'];
  if (data.kind === 'pack') {
    return [
      [L.sevenZ, 'filedrop:go', '7z', L.sevenZHint, true],
      [L.zip, 'filedrop:go', 'zip', L.zipHint, true],
      no,
    ];
  }
  if (data.kind === 'unpack') return [no, [L.unpack, 'filedrop:go', 'unpack', null, true]];
  return [no, [L.open, 'filedrop:go', 'open', null, true]];
}

let card = null;
let shown = null; // dữ liệu của thẻ đang hiện
let hint = null;
let idleTimer = 0;
let reportedRect = '';

function injectStyle() {
  if (document.getElementById('filedrop-style')) return;
  const style = document.createElement('style');
  style.id = 'filedrop-style';
  style.textContent = `
    .fd-card {
      position: absolute;
      left: 50%;
      bottom: 34px;
      width: min(94%, 280px);
      max-height: calc(100% - 40px);
      overflow-y: auto;
      box-sizing: border-box;
      transform: translateX(-50%);
      z-index: 1260;
      padding: 10px 12px;
      border-radius: 14px;
      border: 2px solid rgba(255, 150, 190, 0.6);
      background: linear-gradient(135deg, rgba(255, 236, 245, 0.98), rgba(255, 214, 231, 0.98));
      box-shadow: 0 6px 18px rgba(255, 120, 170, 0.35);
      color: #5b2f47;
      font: 12.5px/1.45 "Segoe UI", system-ui, sans-serif;
    }
    .fd-card.fd-in { animation: fd-in 0.3s ease-out; }
    @keyframes fd-in { from { opacity: 0; transform: translate(-50%, 8px); } }
    .fd-card .fd-title { font-weight: 700; font-size: 13px; overflow-wrap: anywhere; }
    .fd-card .fd-detail { color: #8a5472; font-variant-numeric: tabular-nums; }
    .fd-card.fd-done .fd-detail { font-weight: 700; font-size: 14px; color: #5b2f47; }
    .fd-card .fd-text { margin-top: 4px; overflow-wrap: anywhere; }
    .fd-card .fd-note { margin-top: 4px; font-size: 11.5px; color: #8a5472; }
    .fd-card .fd-warn {
      margin-top: 6px; padding: 5px 8px; border-radius: 8px;
      background: rgba(255, 190, 90, 0.28); font-size: 11.5px; overflow-wrap: anywhere;
    }
    .fd-card .fd-bar {
      margin-top: 8px; height: 8px; border-radius: 4px; overflow: hidden;
      background: rgba(232, 110, 160, 0.22);
    }
    .fd-card .fd-bar i { display: block; height: 100%; width: 0; border-radius: 4px; background: #ff73ab; transition: width 0.2s linear; }
    .fd-card .fd-bar.fd-busy i { width: 35%; animation: fd-slide 1.2s ease-in-out infinite alternate; }
    @keyframes fd-slide { from { transform: translateX(0); } to { transform: translateX(186%); } }
    .fd-card .fd-foot { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; margin-top: 9px; }
    .fd-card button {
      border-radius: 8px; padding: 5px 10px;
      border: 1px solid rgba(232, 110, 160, 0.45);
      background: #fff; color: #5b2f47;
      font: inherit; font-weight: 600; cursor: pointer;
    }
    .fd-card button:hover { background: #ffe3ef; }
    .fd-card button:focus-visible { outline: 2px solid #c2286b; outline-offset: 1px; }
    .fd-card button.fd-main { background: #d63a7c; color: #fff; border-color: transparent; }
    .fd-card button.fd-main:hover { background: #c2286b; }
    .fd-card button small { display: block; font-weight: 400; font-size: 10.5px; line-height: 1.3; }
    .fd-card.fd-pack button.fd-main { flex: 1 1 45%; padding: 5px 6px; }

    /* Pet thu nhỏ: cửa sổ thấp thì thẻ lấy gần hết chiều cao, dài quá thì cuộn. */
    @media (max-height: 340px) { .fd-card { bottom: 6px; max-height: calc(100% - 12px); } }

    .fd-hint {
      position: absolute; inset: 4px; z-index: 1255;
      display: flex; align-items: flex-end; justify-content: center;
      padding-bottom: 40px; box-sizing: border-box;
      border: 3px dashed rgba(255, 115, 171, 0.9); border-radius: 22px;
      background: rgba(255, 200, 224, 0.22);
      pointer-events: none;
    }
    .fd-hint span {
      max-width: 88%; padding: 6px 12px; border-radius: 999px;
      background: rgba(255, 236, 245, 0.97); color: #5b2f47;
      font: 600 12.5px/1.4 "Segoe UI", system-ui, sans-serif; text-align: center;
      box-shadow: 0 4px 12px rgba(255, 120, 170, 0.35);
    }

    .fd-eat { position: absolute; left: 50%; top: 42%; z-index: 1254; pointer-events: none; font-size: 34px; line-height: 1; animation: fd-eat 0.9s ease-in forwards; }
    @keyframes fd-eat {
      0% { opacity: 0; transform: translate(-50%, 70px) scale(1.1); }
      25% { opacity: 1; }
      70% { transform: translate(-50%, 0) scale(0.8) rotate(-8deg); }
      100% { opacity: 0; transform: translate(-50%, -8px) scale(0.1) rotate(20deg); }
    }
    @media (prefers-reduced-motion: reduce) {
      .fd-card.fd-in, .fd-card .fd-bar.fd-busy i { animation: none; }
      .fd-card .fd-bar i { transition: none; }
      .fd-eat { display: none; }
    }
    @media (prefers-color-scheme: dark) {
      .fd-card {
        background: linear-gradient(135deg, rgba(90, 50, 75, 0.98), rgba(120, 60, 95, 0.98));
        border-color: rgba(200, 120, 170, 0.45); color: #ffd4e8;
      }
      .fd-card .fd-detail, .fd-card .fd-note { color: #e6bcd2; }
      .fd-card.fd-done .fd-detail { color: #ffd4e8; }
      .fd-card button { background: rgba(40, 20, 32, 0.8); color: #ffd4e8; }
      .fd-card button:hover { background: rgba(70, 35, 55, 0.9); }
    }
  `;
  document.head.appendChild(style);
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

function host() {
  return document.querySelector('.companion-container') || document.body;
}

/** Báo hộp thẻ (px màn hình) cho Rust; null khi đóng. Chỉ gửi khi đổi. */
function reportRect() {
  const S = window.PetSeeThrough;
  let rect = null;
  if (card && card.isConnected && S) {
    const r = card.getBoundingClientRect();
    const p = RECT_PAD;
    rect = S.toScreenRect({ left: r.left - p, top: r.top - p, width: r.width + 2 * p, height: r.height + 2 * p }, window);
  }
  const key = JSON.stringify(rect);
  if (key === reportedRect) return;
  reportedRect = key;
  vscode.postMessage({ command: 'filedrop:rect', rect });
}

function remove() {
  clearTimeout(idleTimer);
  if (card) card.remove();
  card = null;
  shown = null;
  window.removeEventListener('keydown', onKey, true);
  reportRect();
}

/** Đóng thẻ và bảo Rust bỏ việc đang chờ. Đang chạy thì phải bấm Dừng, không đóng được. */
function dismiss() {
  if (!shown || shown.state === 'run') return;
  vscode.postMessage({ command: 'filedrop:close', id: shown.id });
  remove();
}

function onKey(e) {
  if (e.key === 'Escape' && shown && shown.state !== 'run') {
    e.stopPropagation();
    dismiss();
  }
}

function press(button, command, action) {
  if (command === 'filedrop:close') return dismiss();
  // Bấm hai lần liền không gửi hai lệnh; Rust sẽ gửi thẻ mới.
  if (command !== 'filedrop:show') {
    for (const b of card.querySelectorAll('button')) b.disabled = true;
  }
  const message = { command, id: shown.id };
  if (action) message.action = action;
  vscode.postMessage(message);
  // Mở bằng app khác: việc của pet xong rồi. Lỗi thì Rust gửi thẻ mới.
  if (command === 'filedrop:show' || action === 'open') remove();
}

function bar(pct) {
  const known = Number.isFinite(pct);
  const box = el('div', known ? 'fd-bar' : 'fd-bar fd-busy');
  box.setAttribute('role', 'progressbar');
  box.setAttribute('aria-valuemin', '0');
  box.setAttribute('aria-valuemax', '100');
  box.appendChild(el('i'));
  setBar(box, pct);
  return box;
}

function setBar(box, pct) {
  const known = Number.isFinite(pct);
  box.classList.toggle('fd-busy', !known);
  if (known) {
    box.setAttribute('aria-valuenow', String(pct));
    box.firstChild.style.width = `${pct}%`;
  } else {
    box.removeAttribute('aria-valuenow');
    box.firstChild.style.width = '';
  }
}

function show(data) {
  const L = LABELS[data.lang] || LABELS.vi;
  // Chỉ nhích tiến độ: sửa tại chỗ, để nút Dừng không bị dựng lại ngay lúc đang bấm.
  if (card && shown && data.state === 'run' && shown.state === 'run' && shown.id === data.id) {
    shown = data;
    const text = card.querySelector('.fd-text');
    if (text.textContent !== data.text) text.textContent = data.text;
    const pct = card.querySelector('.fd-pct');
    pct.textContent = Number.isFinite(data.pct) ? `${data.pct}%` : '';
    setBar(card.querySelector('.fd-bar'), data.pct);
    return;
  }

  injectStyle();
  clearTimeout(idleTimer);
  const fresh = !card;
  if (fresh) {
    card = el('div');
    card.setAttribute('role', 'dialog');
    // Bấm trong thẻ không bị tính là chọc / kéo pet.
    for (const type of ['pointerdown', 'mousedown', 'mouseup', 'click', 'dblclick', 'contextmenu', 'wheel']) {
      card.addEventListener(type, (e) => e.stopPropagation());
    }
    card.addEventListener('animationend', reportRect);
    host().appendChild(card);
    window.addEventListener('keydown', onKey, true);
  }
  shown = data;
  card.setAttribute('aria-label', L.title);
  card.className = `fd-card fd-${data.state}${data.kind ? ` fd-${data.kind}` : ''}${fresh ? ' fd-in' : ''}`;
  card.textContent = '';
  const icon = { done: '✅ ', error: '⚠️ ' }[data.state] || '📦 ';
  card.appendChild(el('div', 'fd-title', icon + (data.title || '')));
  if (data.detail) card.appendChild(el('div', 'fd-detail', data.detail));
  if (data.text) {
    const text = el('div', 'fd-text', data.text);
    text.setAttribute('role', data.state === 'error' ? 'alert' : 'status');
    card.appendChild(text);
  }
  if (data.note) card.appendChild(el('div', 'fd-note', data.note));
  if (data.warn) card.appendChild(el('div', 'fd-warn', data.warn));
  if (data.state === 'run') card.appendChild(bar(data.pct));

  const foot = el('div', 'fd-foot');
  if (data.state === 'run') {
    const pct = el('span', 'fd-pct', Number.isFinite(data.pct) ? `${data.pct}%` : '');
    pct.style.cssText = 'margin-right:auto;align-self:center;font-variant-numeric:tabular-nums';
    foot.appendChild(pct);
  }
  for (const [label, command, action, small, main] of buttonsFor(data, L)) {
    const b = el('button', main ? 'fd-main' : '', label);
    b.type = 'button';
    if (small) b.appendChild(el('small', '', small));
    b.addEventListener('click', () => press(b, command, action));
    foot.appendChild(b);
  }
  card.appendChild(foot);

  const idle = IDLE_CLOSE_MS[data.state];
  if (idle) idleTimer = setTimeout(dismiss, idle);
  // Cao thấp đổi theo chữ: báo lại hộp sau khi trình duyệt dàn trang.
  requestAnimationFrame(reportRect);
}

function hover(data) {
  if (hint) hint.remove();
  hint = null;
  if (!data.on) return;
  injectStyle();
  hint = el('div', 'fd-hint');
  hint.appendChild(el('span', '', data.text || ''));
  host().appendChild(hint);
}

function eat() {
  injectStyle();
  const bite = el('div', 'fd-eat', '📦');
  bite.setAttribute('aria-hidden', 'true');
  host().appendChild(bite);
  setTimeout(() => bite.remove(), 1000);
}

/** Xử lý lệnh filedrop:* từ Rust. Trả true nếu đã xử lý. */
export function handleFileDropMessage(data) {
  switch (data && data.command) {
    case 'filedrop:hover':
      hover(data);
      return true;
    case 'filedrop:card':
      show(data);
      return true;
    case 'filedrop:eat':
      eat();
      return true;
    default:
      return false;
  }
}
