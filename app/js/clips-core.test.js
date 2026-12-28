const test = require('node:test');
const assert = require('node:assert/strict');
const C = require('./clips-core.js');
const { vi } = require('./strings/clips.js');

test('ago: đúng mốc, giờ máy lùi không ra số âm', () => {
  const now = 1e12;
  const at = (min) => C.ago(now - min * 60000, now);
  assert.deepEqual(at(0.9), { key: 'clips.now', n: 0 });
  assert.deepEqual(at(59), { key: 'clips.minAgo', n: 59 });
  assert.deepEqual(at(60), { key: 'clips.hourAgo', n: 1 });
  assert.deepEqual(at(1440 * 2 + 5), { key: 'clips.dayAgo', n: 2 });
  assert.equal(at(-10).key, 'clips.now');
});

test('move dừng ở hai đầu', () => {
  assert.equal(C.move(0, -1, 3), 0);
  assert.equal(C.move(1, 10, 3), 2);
  assert.equal(C.move(5, 1, 0), 0);
});

test('phím: Delete chỉ xoá mục khi ô tìm trống, Enter giữ lâu không dán lặp', () => {
  const k = (key, o = {}, q = '') => C.keyAction({ key, ...o }, q);
  assert.equal(k('Enter'), 'paste');
  assert.equal(k('Enter', { ctrlKey: true }), 'copy');
  assert.equal(k('Enter', { repeat: true }), 'none');
  assert.equal(k('Enter', { isComposing: true }), null);
  assert.equal(k('Delete'), 'delete');
  assert.equal(k('Delete', {}, 'abc'), null);
  assert.equal(k('p', { ctrlKey: true }), 'keep');
  assert.equal(k('p'), null);
});

test('mọi mã kết quả / lỗi / nút đều có chữ', () => {
  const all = new Set([...C.actions({ kind: 'image' }), ...C.actions({ kind: 'text' }), ...C.actions({ kind: 'text', link: true })]);
  for (const a of all) assert.ok(vi['clips.act.' + a], a);
  // clips.rs use_clip, selection.rs paste_clipboard
  for (const c of ['copied', 'notarget', 'gone', 'terminal', 'admin', 'focus']) assert.ok(vi['clips.done.' + c], c);
  // commands.rs clips_*, shot.rs copy / pin
  for (const c of ['missing', 'clipboard', 'image', 'pins', 'keepFull', 'write', 'link', 'fail']) assert.ok(vi['clips.err.' + c], c);
  for (const c of ['encrypt', 'write', 'reset', 'deaf']) assert.ok(vi['clips.warn.' + c], c);
});
