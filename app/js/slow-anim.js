// Chạy hoạt cảnh CSS trang trí ở nhịp thấp thật sự (trang trí widget, tuyết / hạt nền của
// giao diện). Nạp TRƯỚC widget-deco.js / theme-apply.js.
//
// Vì sao: hoạt cảnh CSS luôn chạy theo tần số quét màn hình (120 Hz trên laptop), kể cả khi
// dùng steps(); steps() chỉ bớt số lần hình đổi. Đo 2026-12-25: hoa rơi ~20%, tuyết nền ~70%
// một nhân CPU. Nên dừng hoạt cảnh ngay khi nó bắt đầu rồi tự đẩy thời gian của nó.
(function () {
  /**
   * Hạ nhịp mọi hoạt cảnh bắt đầu trong `root` mà `pick(animation)` nhận, còn `fps` lần/giây.
   * `active()` trả false (cửa sổ đang ẩn…) thì đứng yên tại chỗ.
   */
  function watch(root, { fps, pick = () => true, active = () => true }) {
    const running = new Set();
    let timer = 0;
    let last = 0;

    function tick() {
      const now = performance.now();
      const dt = now - last;
      last = now;
      if (document.hidden || !active()) return; // trước mọi thứ khác: đọc playState bắt tính lại style
      for (const a of running) {
        // Đổi kiểu trang trí / đóng tab: hoạt cảnh bị huỷ, bỏ khỏi danh sách.
        if (a.playState === 'idle' || !a.effect.target.isConnected) running.delete(a);
        else a.currentTime += dt;
      }
      if (!running.size) {
        clearInterval(timer);
        timer = 0;
      }
    }

    root.addEventListener('animationstart', (e) => {
      for (const a of e.target.getAnimations({ subtree: true })) {
        if (running.has(a) || !pick(a)) continue;
        a.pause();
        running.add(a);
      }
      if (running.size && !timer) {
        last = performance.now();
        timer = setInterval(tick, 1000 / fps);
      }
    });
  }

  window.SlowAnim = { watch };
})();
