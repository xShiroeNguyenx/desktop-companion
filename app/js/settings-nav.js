// Menu nhóm bên trái cửa sổ Cài đặt: mỗi .set-group[data-tab] thành một nút, chỉ
// hiện nhóm đang chọn. Tên nút lấy từ <h3> của nhóm (đã dịch), nên thêm nhóm mới
// chỉ cần thêm HTML. File này lỗi thì mọi nhóm vẫn hiện, xếp dọc và cuộn được.
(function () {
  const KEY = 'settings-tab';
  const nav = document.getElementById('setNav');
  const main = document.getElementById('setMain');
  // Nhóm bị ẩn hẳn (style="display:none", vd. Giọng nói) thì không có nút.
  const groups = [...main.querySelectorAll(':scope > .set-group[data-tab]')].filter((g) => g.style.display !== 'none');
  const buttons = new Map();

  function select(id, focus) {
    for (const g of groups) {
      const on = g.dataset.tab === id;
      const b = buttons.get(g.dataset.tab);
      g.hidden = !on;
      b.setAttribute('aria-selected', String(on));
      b.tabIndex = on ? 0 : -1;
      if (on && focus) b.focus();
      if (on) b.scrollIntoView({ block: 'nearest' });
    }
    main.scrollTop = 0;
    try { localStorage.setItem(KEY, id); } catch (_) { /* không nhớ được thì thôi */ }
  }

  // "⏰ Nhắc nhở" → biểu tượng + tên.
  function label() {
    for (const g of groups) {
      const title = g.querySelector('h3').textContent.trim();
      const cut = title.indexOf(' ');
      const b = buttons.get(g.dataset.tab);
      b.querySelector('.ico').textContent = title.slice(0, cut);
      b.querySelector('.txt').textContent = title.slice(cut + 1);
      b.title = title.slice(cut + 1);
      b.setAttribute('aria-label', b.title);
    }
  }

  for (const g of groups) {
    const id = g.dataset.tab;
    const b = document.createElement('button');
    b.type = 'button';
    b.id = 'tab-' + id;
    b.setAttribute('role', 'tab');
    b.setAttribute('aria-controls', 'group-' + id);
    b.classList.toggle('sep', 'sep' in g.dataset);
    for (const c of ['ico', 'txt']) {
      const s = document.createElement('span');
      s.className = c;
      b.appendChild(s);
    }
    b.addEventListener('click', () => select(id));
    g.id = 'group-' + id;
    g.setAttribute('role', 'tabpanel');
    g.setAttribute('aria-labelledby', b.id);
    buttons.set(id, b);
    nav.appendChild(b);
  }

  nav.addEventListener('keydown', (e) => {
    const i = groups.findIndex((g) => !g.hidden);
    const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: groups.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    select(groups[(to + groups.length) % groups.length].dataset.tab, true);
  });

  label();
  window.I18n.onChange(label);
  let last = null;
  try { last = localStorage.getItem(KEY); } catch (_) { /* mặc định */ }
  select(buttons.has(last) ? last : groups[0].dataset.tab);
})();
