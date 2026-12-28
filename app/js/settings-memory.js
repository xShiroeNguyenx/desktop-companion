// Cài đặt → 🌸 Bạn đồng hành → 🧠 Điều em nhớ (Rust: memory_store.rs). Danh sách sửa / xoá có
// tác dụng ngay; riêng nút bật / tắt đi theo nút Lưu của cả bảng (settings.js).
(function () {
  const { invoke, listen, log } = window.DC;
  const $ = (id) => document.getElementById(id);
  const t = (key, vars) => window.I18n.t(key, vars);
  const SURE_MS = 4000;

  let data = { on: false, items: [], max: 200, error: '' };
  let editing = 0;
  let savedOn = null;

  const fold = (s) => s.normalize('NFD').replace(/\p{M}/gu, '').replace(/đ/gi, 'd').toLowerCase();

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function button(label, title, onClick) {
    const b = el('button', 'ghost', label);
    b.type = 'button';
    b.title = title;
    b.setAttribute('aria-label', title);
    b.addEventListener('click', onClick);
    return b;
  }

  /** Việc không hoàn tác được: bấm lần đầu chỉ đổi chữ, bấm lần nữa mới làm. */
  function twice(b, sure, run) {
    const label = b.textContent;
    let timer = 0;
    b.addEventListener('click', () => {
      if (timer) {
        clearTimeout(timer);
        timer = 0;
        b.textContent = label;
        run();
        return;
      }
      b.textContent = sure;
      timer = setTimeout(() => { timer = 0; b.textContent = label; }, SURE_MS);
    });
    return b;
  }

  function say(text, err) {
    $('memMsg').className = err ? 'status err' : 'status';
    $('memMsg').textContent = text;
  }

  async function act(cmd, args) {
    try {
      await invoke(cmd, args);
      say('');
      return true;
    } catch (e) {
      const key = 'settings.mem.err.' + e;
      say(t(key) === key ? String(e) : t(key), true);
      return false;
    } finally {
      await refresh();
    }
  }

  function editRow(m) {
    const li = el('li', 'mem-row');
    const box = el('textarea');
    box.rows = 2;
    box.maxLength = 160;
    box.value = m.text;
    box.setAttribute('aria-label', t('settings.mem.edit'));
    const done = () => { editing = 0; render(); };
    const save = async () => {
      if (box.value.trim() === m.text) { done(); return; }
      // Lưu được mới đóng ô sửa, kẻo mất chữ vừa gõ.
      editing = 0;
      if (!(await act('memory_edit', { id: m.id, text: box.value }))) {
        const typed = box.value;
        editing = m.id;
        render();
        const again = $('memList').querySelector('textarea');
        if (again) again.value = typed;
      }
    };
    box.addEventListener('keydown', (e) => {
      if (e.isComposing) return;
      if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); void save(); }
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); done(); }
    });
    const acts = el('div', 'mem-acts');
    acts.append(
      button(t('settings.mem.save'), t('settings.mem.save'), () => void save()),
      button(t('settings.mem.cancel'), t('settings.mem.cancel'), done),
    );
    li.append(box, acts);
    setTimeout(() => box.focus(), 0);
    return li;
  }

  function row(m) {
    if (m.id === editing) return editRow(m);
    const li = el('li', 'mem-row');
    const main = el('div', 'mem-main');
    main.append(el('div', 'mem-text', (m.pinned ? '📍 ' : '') + m.text));
    const day = (d) => new Intl.DateTimeFormat(window.I18n.lang(), { dateStyle: 'medium' }).format(d);
    const meta = [t('settings.mem.saved', { date: day(new Date(m.created)) })];
    if (m.on) meta.unshift(t('settings.mem.on', { date: day(new Date(m.on + 'T00:00:00')) }));
    main.append(el('div', 'mem-meta', meta.join(' · ')));
    const acts = el('div', 'mem-acts');
    const pin = button('📍', t(m.pinned ? 'settings.mem.unpin' : 'settings.mem.pin'), () =>
      void act('memory_edit', { id: m.id, pinned: !m.pinned }));
    pin.setAttribute('aria-pressed', String(m.pinned));
    acts.append(
      pin,
      button('✏️', t('settings.mem.edit'), () => { editing = m.id; render(); }),
      twice(button('🗑', t('settings.mem.delete'), () => {}), t('settings.mem.sure'), () =>
        void act('memory_delete', { id: m.id })),
    );
    li.append(main, acts);
    return li;
  }

  function render() {
    const q = fold($('memSearch').value.trim());
    const hits = data.items.filter((m) => !q || fold(m.text).includes(q));
    $('memList').replaceChildren(...hits.map(row));
    const none = data.items.length ? (hits.length ? '' : 'settings.mem.noHit') : 'settings.mem.empty';
    $('memEmpty').textContent = none ? t(none) : '';
    $('memSearch').hidden = data.items.length < 6;
    $('memClear').hidden = !data.items.length && !data.error;
    $('memCount').textContent = data.items.length ? `${data.items.length} / ${data.max}` : '';
    $('memError').hidden = !data.error;
    $('memError').textContent = data.error ? t('settings.mem.err.' + data.error) : '';
  }

  async function refresh() {
    try {
      data = await invoke('memory_list');
    } catch (e) {
      log('memory_list: ' + e);
      return;
    }
    // Vừa trả lời thẻ hỏi trên pet: nút ở đây theo, để bấm Lưu không tắt mất.
    if (savedOn !== null && savedOn !== data.on) $('memOn').checked = data.on;
    savedOn = data.on;
    // Đang sửa dở thì đừng vẽ lại, mất chữ đang gõ.
    if (!editing) render();
  }

  // Nút xoá hết: chữ do data-i18n đặt, nên đọc lại mỗi lần thay vì nhớ lúc đầu.
  let sureAll = 0;
  $('memClear').addEventListener('click', async () => {
    if (!sureAll) {
      $('memClear').textContent = t('settings.mem.clearSure');
      sureAll = setTimeout(() => {
        sureAll = 0;
        $('memClear').textContent = t('settings.mem.clear');
      }, SURE_MS);
      return;
    }
    clearTimeout(sureAll);
    sureAll = 0;
    $('memClear').textContent = t('settings.mem.clear');
    editing = 0;
    if (await act('memory_clear')) say(t('settings.mem.cleared'));
  });

  $('memSearch').addEventListener('input', render);
  window.I18n.onChange(() => { if (!editing) render(); });
  listen('memory-changed', refresh);
  listen('settings-refresh', refresh);
  window.addEventListener('focus', refresh);
  refresh();
})();
