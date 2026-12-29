// 💬 Gợi ý trả lời, trong tab Trả lời của Trợ lý văn bản (popup.html) và ngay dưới bản dịch nhanh
// (quick.html); hai trang có cùng bộ id rp*. Rust: src-tauri/src/reply.rs. AI gợi ý 2–3 cách trả lời
// kèm nghĩa và lý do; hoặc viết lại ý người dùng tự gõ thành một câu trả lời. Người dùng tự chép
// rồi gửi: app không bao giờ tự gửi gì vào app khác.
(function (root) {
  const ERR_CODES = ['format', 'notext', 'stale', 'nokey', 'nosource'];

  /** Khoá chữ của lỗi, null = lý do thật từ nhà cung cấp AI, hiện nguyên văn. */
  function errorKey(e) {
    const code = String(e);
    return ERR_CODES.includes(code) ? 'popup.rpErr.' + code : null;
  }

  /** Câu trả lời còn chỗ trống "___" mà chỉ người dùng mới điền được. */
  const needsFill = (text) => /_{2,}/.test(String(text));

  /** Chữ điền vào ô tự gõ khi bấm ✏️: nghĩa của câu, để sửa bằng tiếng của mình. */
  const editText = (o) => o.meaning || o.reply;

  const core = { ERR_CODES, errorKey, needsFill, editText };
  if (typeof module !== 'undefined' && module.exports) {
    module.exports = core;
    return;
  }

  const { invoke, log } = window.DC;
  const $ = (id) => document.getElementById(id);
  const T = (key, vars) => window.I18n.t(key, vars);

  let ctx = null;
  // Mỗi lần mở bảng (hay bấm lại) là một lượt mới: kết quả về muộn của lượt cũ thì bỏ.
  const run = { suggest: 0, own: 0 };
  let gist = '';
  let options = [];
  let own = null;

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  /** Báo ngay cạnh nút vừa bấm: nút của ô tự gõ nằm tận cuối bảng. */
  function status(kind, msg, tone) {
    const s = $(kind === 'own' ? 'rpOwnStatus' : 'rpStatus');
    s.className = 'status' + (tone ? ' ' + tone : '');
    s.textContent = msg;
  }

  function button(label, onClick) {
    const b = el('button', 'ghost', label);
    b.type = 'button';
    b.addEventListener('click', () => onClick(b));
    return b;
  }

  async function copy(text, b) {
    try {
      await navigator.clipboard.writeText(text);
      b.textContent = T('popup.copied');
    } catch (e) {
      log('[reply] copy: ' + e);
      b.textContent = T('popup.copyFail');
    }
    setTimeout(() => { b.textContent = T('popup.copy'); }, 1500);
  }

  function edit(o) {
    const input = $('rpInput');
    input.value = editText(o);
    input.scrollIntoView({ block: 'center' });
    input.focus();
  }

  function card(o, head, best) {
    const c = el('div', 'result rp-opt');
    const h = el('div', 'rp-head');
    h.append(el('span', 'rp-n', head), el('span', 'rp-label', o.label));
    if (best) h.append(el('span', 'rp-best', T('popup.rpBest')));
    c.append(h, el('div', 'rp-text', o.reply));
    if (needsFill(o.reply)) c.append(el('div', 'rp-fill', T('popup.rpFill')));
    if (o.meaning) c.append(el('div', 'rp-mean', o.meaning));
    if (o.why) c.append(el('div', 'rp-why', '💡 ' + o.why));
    const foot = el('div', 'rp-foot');
    foot.append(button(T('popup.copy'), (b) => copy(o.reply, b)), button(T('popup.rpEdit'), () => edit(o)));
    c.append(foot);
    return c;
  }

  function render() {
    $('rpGist').textContent = gist ? T('popup.rpGist', { gist }) : '';
    const list = $('rpList');
    list.textContent = '';
    if (own) list.append(card(own, T('popup.rpOwn'), false));
    options.forEach((o, i) => list.append(card(o, T('popup.rpOption', { n: i + 1 }), i === 0 && options.length > 1)));
  }

  /** `kind`: 'suggest' (AI gợi ý) hoặc 'own' (viết lại ý trong ô tự gõ). */
  async function go(kind) {
    const { text, imageSeq } = ctx.source();
    const idea = kind === 'own' ? $('rpInput').value.trim() : '';
    if (!text && !imageSeq) return status(kind, T(ctx.manual() ? 'popup.rpNeedManual' : 'popup.rpNeedSource'), 'err');
    if (kind === 'own' && !idea) {
      $('rpInput').focus();
      return status(kind, T('popup.rpNeedReply'), 'err');
    }
    const mine = ++run[kind];
    const b = $(kind === 'own' ? 'rpGo' : 'rpSuggest');
    b.disabled = true;
    status(kind, T(imageSeq ? 'popup.rpReading' : 'popup.replying'));
    try {
      const out = await invoke('reply_suggest', { source: text, idea, target: $('rpTarget').value, imageSeq });
      if (mine !== run[kind]) return;
      if (imageSeq && out.message) ctx.gotMessage(imageSeq, out.message);
      if (out.gist) gist = out.gist;
      if (kind === 'own') own = out.options[0];
      else options = out.options;
      render();
      status(kind, '');
      // Câu của ý tự gõ nằm đầu danh sách, còn người dùng đang ở cuối bảng.
      if (kind === 'own') $('rpList').firstChild.scrollIntoView({ block: 'start' });
    } catch (e) {
      if (mine !== run[kind]) return;
      log('[reply] ' + kind + ' failed');
      const key = errorKey(e);
      status(kind, key ? T(key) : String(e), 'err');
    }
    b.disabled = false;
  }

  function reset() {
    run.suggest += 1;
    run.own += 1;
    gist = '';
    options = [];
    own = null;
    $('rpInput').value = '';
    $('rpGo').disabled = false;
    $('rpSuggest').disabled = false;
    status('suggest', '');
    status('own', '');
    render();
  }

  $('rpSuggest').addEventListener('click', () => go('suggest'));
  $('rpGo').addEventListener('click', () => go('own'));
  $('rpInput').addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      go('own');
    }
  });

  root.ReplyPanel = {
    /** `source()` → {text, imageSeq}; `gotMessage(seq, text)`: chữ AI đọc được từ ảnh; `manual()`. */
    init(c) { ctx = c; },
    reset,
    suggest: () => go('suggest'),
    relabel: render,
  };
})(typeof window !== 'undefined' ? window : globalThis);
