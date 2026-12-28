// 📋 Cửa sổ lịch sử clipboard (clips.html). Rust hiện cửa sổ rồi gửi "clips-show"; có mục
// mới lúc đang mở thì gửi "clips-changed". Tìm trong toàn văn làm ở Rust (clips_data).
(function () {
  const { invoke, listen, log } = window.DC;
  const C = window.ClipsCore;
  const $ = (id) => document.getElementById(id);
  const T = (key, vars) => window.I18n.t(key, vars);
  const ICON = { keep: '📍', copy: '📋', translate: '🌐', task: '✅', link: '🔗', pin: '📌', delete: '🗑' };
  const ERRS = ['missing', 'clipboard', 'image', 'pins', 'keepFull', 'write', 'link'];

  let data = { enabled: false, items: [], total: 0, paused_ms: 0, error: '', deaf: false };
  let sel = 0;
  let filter = '';
  let loadNo = 0;
  let hideTimer = 0;
  let busy = false;
  // Ảnh thu nhỏ đã tải: id → blob URL. Bỏ khi mục không còn hoặc cửa sổ đóng.
  const thumbs = new Map();

  function dropThumbs(keep) {
    for (const [id, url] of thumbs) {
      if (keep && keep.has(id)) continue;
      if (url) URL.revokeObjectURL(url);
      thumbs.delete(id);
    }
  }

  function msg(text, err) {
    $('msg').hidden = !text;
    $('msg').className = 'msg' + (err ? ' err' : '');
    $('msg').textContent = text || '';
  }
  const errText = (e) => T('clips.err.' + (ERRS.includes(String(e)) ? String(e) : 'fail'));

  function warnText() {
    if (data.deaf) return T('clips.warn.deaf');
    return data.error ? T('clips.warn.' + data.error) : '';
  }

  async function load(keepId) {
    const no = ++loadNo;
    try {
      const d = await invoke('clips_data', { query: $('q').value, filter });
      if (no !== loadNo) return; // đã gõ tiếp: kết quả cũ
      data = d;
    } catch (e) {
      log('[clips] clips_data: ' + e);
      msg(errText(e), true);
      return;
    }
    const i = data.items.findIndex((x) => x.id === keepId);
    sel = i >= 0 ? i : C.move(sel, 0, data.items.length);
    render();
  }

  async function showThumb(img, id) {
    if (!thumbs.has(id)) {
      thumbs.set(id, '');
      try {
        const buf = await invoke('clips_thumb', { id });
        thumbs.set(id, URL.createObjectURL(new Blob([buf], { type: 'image/png' })));
      } catch (e) {
        thumbs.delete(id);
        return;
      }
      // Danh sách có thể đã vẽ lại trong lúc chờ.
      img = $('list').querySelector(`img[data-id="${id}"]`) || img;
    }
    if (thumbs.get(id)) img.src = thumbs.get(id);
  }

  function rowEl(it, i) {
    const row = document.createElement('div');
    row.className = 'row' + (i === sel ? ' sel' : '');
    row.setAttribute('role', 'option');
    row.setAttribute('aria-selected', String(i === sel));
    row.dataset.i = String(i);
    if (it.kind === 'image') {
      const img = document.createElement('img');
      img.className = 'pic';
      img.alt = T('clips.image');
      img.draggable = false;
      img.dataset.id = String(it.id);
      row.append(img);
      showThumb(img, it.id);
    } else {
      const txt = document.createElement('div');
      txt.className = 'txt';
      txt.textContent = it.preview;
      row.append(txt);
    }
    const a = C.ago(it.at, Date.now());
    const size = it.kind === 'image' ? `${it.w} × ${it.h}` : T('clips.chars', { n: it.chars });
    const meta = document.createElement('div');
    meta.className = 'meta';
    meta.textContent = [(it.pinned ? '📍 ' : '') + T(a.key, { n: a.n }), it.app, size].filter(Boolean).join(' · ');
    const btns = document.createElement('div');
    btns.className = 'btns';
    for (const act of C.actions(it)) {
      const b = document.createElement('button');
      b.type = 'button';
      b.tabIndex = -1;
      b.dataset.act = act;
      b.textContent = ICON[act];
      b.title = T(act === 'keep' && it.pinned ? 'clips.act.unkeep' : 'clips.act.' + act);
      b.setAttribute('aria-label', b.title);
      if (act === 'keep' && it.pinned) b.className = 'on';
      btns.append(b);
    }
    const foot = document.createElement('div');
    foot.className = 'foot';
    foot.append(meta, btns);
    row.append(foot);
    return row;
  }

  function paintSel(scroll) {
    [...$('list').querySelectorAll('.row')].forEach((r, i) => {
      r.classList.toggle('sel', i === sel);
      r.setAttribute('aria-selected', String(i === sel));
      if (i === sel && scroll) r.scrollIntoView({ block: 'nearest' });
    });
  }

  function render() {
    $('intro').hidden = data.enabled;
    $('main').hidden = !data.enabled;
    if (!data.enabled) return;
    const paused = data.paused_ms > 0;
    $('pauseBtn').textContent = paused ? T('clips.resume', { n: Math.ceil(data.paused_ms / 60000) }) : T('clips.pause');
    $('pauseBtn').classList.toggle('on', paused);
    for (const c of document.querySelectorAll('.chip')) c.classList.toggle('on', c.dataset.filter === filter);
    dropThumbs(new Set(data.items.map((x) => x.id)));
    const list = $('list');
    const top = list.scrollTop;
    if (data.items.length) {
      list.replaceChildren(...data.items.map(rowEl));
    } else {
      const e = document.createElement('div');
      e.className = 'empty';
      e.textContent = T(data.total ? 'clips.noMatch' : 'clips.empty');
      list.replaceChildren(e);
    }
    list.scrollTop = top;
    paintSel(true);
    if ($('msg').hidden && warnText()) msg(warnText(), true);
  }

  const close = () => invoke('clips_hide').catch(() => {});

  async function use(it, paste) {
    if (busy) return;
    busy = true;
    try {
      const done = await invoke('clips_use', { id: it.id, paste });
      if (done !== 'pasted') {
        // Đã chép nhưng không dán được: nói lý do rồi tự đóng.
        msg(T('clips.done.' + done));
        clearTimeout(hideTimer);
        hideTimer = setTimeout(close, done === 'copied' ? 700 : 2500);
      }
    } catch (e) {
      msg(errText(e), true);
    } finally {
      busy = false;
    }
  }

  async function act(name, it) {
    if (!it) return;
    if (name === 'paste' || name === 'copy') return use(it, name === 'paste');
    try {
      if (name === 'keep') {
        await invoke('clips_keep', { id: it.id, on: !it.pinned });
        await load(it.id);
      } else if (name === 'delete') {
        await invoke('clips_delete', { id: it.id });
        await load();
      } else {
        await invoke('clips_action', { id: it.id, action: name });
        if (name === 'task') msg(T('clips.taskAdded'));
      }
    } catch (e) {
      msg(errText(name === 'keep' && e === 'pins' ? 'keepFull' : e), true);
    }
  }

  $('q').addEventListener('input', () => {
    sel = 0;
    msg('');
    load();
  });
  document.addEventListener('keydown', (e) => {
    const onButton = e.target.closest && e.target.closest('button');
    if (onButton && (e.key === 'Enter' || e.key === ' ')) return; // Tab tới nút rồi Enter
    const a = C.keyAction(e, $('q').value);
    if (!a) return;
    e.preventDefault();
    if (a === 'close') {
      if (!$('ask').hidden) $('ask').hidden = true;
      else close();
      return;
    }
    if (!data.enabled || a === 'none') return;
    const step = { down: 1, up: -1, pageDown: 6, pageUp: -6 }[a];
    if (step) {
      sel = C.move(sel, step, data.items.length);
      paintSel(true);
    } else act(a, data.items[sel]);
  });
  $('list').addEventListener('mousedown', (e) => e.preventDefault()); // giữ focus ở ô tìm
  $('list').addEventListener('click', (e) => {
    const row = e.target.closest('.row');
    if (!row) return;
    sel = Number(row.dataset.i);
    paintSel(false);
    const b = e.target.closest('button');
    act(b ? b.dataset.act : 'paste', data.items[sel]);
  });
  for (const c of document.querySelectorAll('.chip')) {
    c.addEventListener('click', () => {
      filter = c.dataset.filter;
      sel = 0;
      load();
      $('q').focus();
    });
  }
  $('pauseBtn').addEventListener('click', async () => {
    await invoke('clips_pause', { on: !(data.paused_ms > 0) });
    load();
    $('q').focus();
  });
  $('clearBtn').addEventListener('click', () => { $('ask').hidden = !$('ask').hidden; });
  $('clearNo').addEventListener('click', () => { $('ask').hidden = true; $('q').focus(); });
  async function clear(all) {
    $('ask').hidden = true;
    await invoke('clips_clear', { all });
    msg('');
    load();
    $('q').focus();
  }
  $('clearSome').addEventListener('click', () => clear(false));
  $('clearAll').addEventListener('click', () => clear(true));
  $('introNo').addEventListener('click', close);
  $('enableBtn').addEventListener('click', async () => {
    try {
      await invoke('clips_enable');
      onShow();
    } catch (e) {
      $('introMsg').hidden = false;
      $('introMsg').textContent = String(e);
    }
  });

  // Bấm ra ngoài là ẩn. Đang dán thì Rust tự ẩn sau khi app đích đã nhận focus.
  window.addEventListener('blur', () => {
    dropThumbs();
    $('list').replaceChildren(); // không giữ nội dung trên trang khi đã đóng
    if (data.enabled) data.items = [];
    close();
  });

  function onShow() {
    clearTimeout(hideTimer);
    $('q').value = '';
    $('ask').hidden = true;
    $('introMsg').hidden = true;
    filter = '';
    sel = 0;
    msg('');
    load().then(() => (data.enabled ? $('q') : $('enableBtn')).focus());
  }

  window.I18n.onChange(render);
  listen('clips-show', onShow);
  listen('clips-changed', () => {
    if (document.hasFocus()) load(data.items[sel] && data.items[sel].id);
  });
  onShow();
})();
