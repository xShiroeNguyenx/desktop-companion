// node --test app/js/  (npm test)
// 📦 Thả file vào pet: thẻ (app/media/webview/file-drop.js) và phía Rust (file_drop.rs) phải
// nói cùng một bộ lệnh. Lệch một chữ thì nút bấm im lặng, không báo lỗi gì.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const webview = path.join(__dirname, '..', 'media', 'webview');
const read = (...p) => fs.readFileSync(path.join(__dirname, '..', '..', ...p), 'utf8');
const rust = read('src-tauri', 'src', 'file_drop.rs').split('#[cfg(test)]')[0];

async function load() {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-filedrop-'));
  fs.writeFileSync(path.join(tmp, 'package.json'), '{"type":"module"}');
  fs.writeFileSync(path.join(tmp, 'core.js'), 'export const vscode = { postMessage() {} };\n');
  fs.copyFileSync(path.join(webview, 'file-drop.js'), path.join(tmp, 'file-drop.js'));
  try {
    return await import(pathToFileURL(path.join(tmp, 'file-drop.js')).href);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

const CARDS = [
  { state: 'ask', kind: 'pack' },
  { state: 'ask', kind: 'unpack' },
  { state: 'ask', kind: 'foreign' },
  { state: 'run' },
  { state: 'done' },
  { state: 'error' },
  { state: 'stopped' },
];

test('mọi ngôn ngữ có đủ chữ trên nút', async () => {
  const { LABELS, buttonsFor } = await load();
  const keys = Object.keys(LABELS.vi).sort();
  for (const lang of ['vi', 'ja', 'en']) {
    assert.deepEqual(Object.keys(LABELS[lang]).sort(), keys, lang);
    for (const c of CARDS) {
      const list = buttonsFor(c, LABELS[lang]);
      assert.ok(list.length > 0, `${lang} ${c.state}`);
      for (const [label] of list) assert.ok(label && label.trim(), `${lang} ${c.state}`);
    }
  }
});

test('đang chạy thì chỉ có nút Dừng; các thẻ khác luôn có đường thoát', async () => {
  const { LABELS, buttonsFor } = await load();
  for (const c of CARDS) {
    const commands = buttonsFor(c, LABELS.vi).map((b) => b[1]);
    if (c.state === 'run') assert.deepEqual(commands, ['filedrop:cancel']);
    else assert.ok(commands.includes('filedrop:close'), `${c.state} ${c.kind || ''}`);
  }
});

test('mọi lệnh và action của nút đều có chỗ nhận ở Rust', async () => {
  const { LABELS, buttonsFor } = await load();
  for (const [, command, action] of CARDS.flatMap((c) => buttonsFor(c, LABELS.vi))) {
    assert.ok(rust.includes(`"${command}" =>`), command);
    if (action) assert.match(rust, new RegExp(`\\(Some\\(Pending::[^\\n]*"${action}"`), action);
  }
  for (const c of ['filedrop:sync', 'filedrop:rect']) assert.ok(rust.includes(`cmd == "${c}"`), c);
  assert.ok(read('src-tauri', 'src', 'main.rs').includes('starts_with("filedrop:") => file_drop::handle'));
});

test('mọi thẻ Rust gửi đều được trang nhận', async () => {
  const { handleFileDropMessage } = await load();
  const main = fs.readFileSync(path.join(webview, 'main.js'), 'utf8');
  const sent = new Set([...rust.matchAll(/"command"(?:: |\] = json!\()"(filedrop:\w+)"/g)].map((m) => m[1]));
  assert.deepEqual([...sent].sort(), ['filedrop:card', 'filedrop:eat', 'filedrop:hover']);
  for (const c of sent) assert.ok(main.includes(`case '${c}':`), c);
  assert.equal(handleFileDropMessage({ command: 'naming:done' }), false);
  const states = new Set([...rust.matchAll(/"state"(?:: |\] = json!\()"(\w+)"/g)].map((m) => m[1]));
  for (const s of states) assert.ok(CARDS.some((c) => c.state === s), s);
  assert.match(rust, /"stopped" \} else \{ "error"/);
});

test('thẻ hỏi chuyện khác không đè lên thẻ file đang mở', () => {
  for (const f of ['naming.js', 'tour.js']) {
    assert.match(fs.readFileSync(path.join(webview, f), 'utf8'), /querySelector\('[^']*\.fd-card'\)/, f);
  }
});
