// Phần thuần của cửa sổ lịch sử clipboard (clips.js): không DOM, không Tauri. Có test.
(function (root) {
  /** "Vừa xong / 5 phút trước / 3 giờ trước / 2 ngày trước" → khoá chữ + số. */
  function ago(at, now) {
    const min = Math.floor(Math.max(0, now - at) / 60000);
    if (min < 1) return { key: 'clips.now', n: 0 };
    if (min < 60) return { key: 'clips.minAgo', n: min };
    if (min < 1440) return { key: 'clips.hourAgo', n: Math.floor(min / 60) };
    return { key: 'clips.dayAgo', n: Math.floor(min / 1440) };
  }

  /** Dời lựa chọn, dừng ở hai đầu (danh sách dài, quay vòng dễ lạc). */
  function move(sel, step, count) {
    return count ? Math.min(Math.max(sel + step, 0), count - 1) : 0;
  }

  /** Phím → việc cần làm; null = để ô tìm tự xử lý. */
  function keyAction(e, query) {
    if (e.isComposing) return null; // đang gõ dở bằng bộ gõ (tiếng Nhật…)
    switch (e.key) {
      case 'ArrowDown': return 'down';
      case 'ArrowUp': return 'up';
      case 'PageDown': return 'pageDown';
      case 'PageUp': return 'pageUp';
      case 'Enter': return e.repeat ? 'none' : e.ctrlKey ? 'copy' : 'paste';
      case 'Escape': return 'close';
      case 'Delete': return query ? null : 'delete';
      case 'p': case 'P': return e.ctrlKey ? 'keep' : null;
      default: return null;
    }
  }

  /** Các nút của một mục. */
  function actions(item) {
    if (item.kind === 'image') return ['keep', 'copy', 'pin', 'delete'];
    return ['keep', 'copy', ...(item.link ? ['link'] : ['translate']), 'task', 'delete'];
  }

  const api = { ago, move, keyAction, actions };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.ClipsCore = api;
})(typeof window !== 'undefined' ? window : globalThis);
