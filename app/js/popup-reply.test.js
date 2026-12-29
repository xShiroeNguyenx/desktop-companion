// node --test app/js/  (npm test)
// 💬 Gợi ý câu trả lời: phần thuần của popup-reply.js, và các chỗ mà trang, lớp phủ chụp màn hình
// và Rust phải nói cùng một bộ lệnh / mã lỗi (lệch một chữ thì nút im lặng, không báo gì).
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const R = require('./popup-reply.js');
const strings = require('./strings/translate.js');
const misc = require('./strings/misc.js');

const read = (...p) => fs.readFileSync(path.join(__dirname, '..', '..', ...p), 'utf8').replace(/\r\n/g, '\n');

test('nhận ra câu trả lời còn chỗ trống phải tự điền', () => {
  assert.ok(R.needsFill('The deadline is ___.'));
  assert.ok(R.needsFill('締め切りは__です'));
  assert.ok(!R.needsFill('Please check user_id and see you!'));
});

test('✏️ đưa nghĩa tiếng Việt vào ô để sửa; không có nghĩa thì đưa chính câu trả lời', () => {
  assert.equal(R.editText({ reply: 'Sure!', meaning: 'Được chứ!' }), 'Được chứ!');
  assert.equal(R.editText({ reply: 'Được chứ!', meaning: '' }), 'Được chứ!');
});

test('mọi mã lỗi của Rust đều có câu ở mọi ngôn ngữ; lỗi của nhà cung cấp thì giữ nguyên văn', () => {
  const commands = read('src-tauri', 'src', 'commands.rs');
  const body = commands.slice(commands.indexOf('pub async fn reply_suggest('), commands.indexOf('// ── Tasks ──'));
  const parse = read('src-tauri', 'src', 'reply.rs').split('#[cfg(test)]')[0];
  const codes = [...(body + parse).matchAll(/(?:Err\(|\|\| )"(\w+)"/g)].map((m) => m[1]);
  assert.deepEqual([...new Set(codes)].sort(), [...R.ERR_CODES].sort());
  for (const lang of ['vi', 'ja', 'en']) {
    for (const c of R.ERR_CODES) assert.ok(strings[lang][R.errorKey(c)], `${lang} ${c}`);
    assert.ok(misc[lang]['shot.reply'], lang);
  }
  assert.equal(R.errorKey('API 429: rate limit'), null);
});

test('trang dùng khoá chữ nào thì mọi ngôn ngữ đều có khoá đó', () => {
  const pages = [['popup.html'], ['quick.html'], ['js', 'popup.js'], ['js', 'quick.js'], ['js', 'popup-reply.js']];
  const used = pages.flatMap((p) => [...read('app', ...p).matchAll(/['"]((?:popup|quick)\.[\w.]*\w)['"]/g)].map((m) => m[1]))
    .filter((k) => !/\.(html|js)$/.test(k));
  for (const lang of ['vi', 'ja', 'en']) {
    for (const k of new Set(used)) assert.ok(strings[lang][k], `${lang} thiếu ${k}`);
  }
});

test('nút trên lớp phủ chụp màn hình và 💬 của bông hoa cùng dẫn tới bảng tự gợi ý', () => {
  const shot = read('app', 'js', 'shot.js');
  assert.ok(read('app', 'shot.html').includes('id="replyBtn"'));
  assert.ok(shot.includes("$('replyBtn').addEventListener('click', () => finish('reply'))"));
  assert.ok(fs.existsSync(path.join(__dirname, '..', 'media', 'shot', 'reply.png')));
  const main = read('src-tauri', 'src', 'main.rs');
  for (const c of ['reply_suggest', 'shot_reply']) assert.ok(main.includes(`commands::${c},`), c);
  assert.ok(read('src-tauri', 'src', 'windows.rs').includes('"reply" => open_reply(app, x, y)'));
  assert.match(read('app', 'js', 'popup.js'), /payload === 'reply'\) window\.ReplyPanel\.suggest\(\)/);
});

test('hai trang có phần gợi ý trả lời đều đủ ô mà popup-reply.js cần', () => {
  const ids = [...read('app', 'js', 'popup-reply.js').matchAll(/\$\((?:kind === 'own' \? )?'(rp\w+)'(?: : '(rp\w+)')?\)/g)].flatMap((m) => [m[1], m[2]]).filter(Boolean);
  assert.ok(new Set(ids).size >= 8, [...new Set(ids)].join());
  for (const page of ['popup.html', 'quick.html']) {
    const html = read('app', page);
    for (const id of ids) assert.ok(html.includes(`id="${id}"`), `${page} thiếu ${id}`);
    assert.ok(html.includes('href="reply.css"') && html.includes('js/popup-reply.js'), page);
  }
  // Cửa sổ dịch nhanh tự kéo dài thì phải nhờ Rust giữ nó trong màn hình.
  assert.ok(read('app', 'js', 'quick.js').includes("invoke('keep_on_screen')"));
  assert.ok(read('src-tauri', 'src', 'main.rs').includes('commands::keep_on_screen,'));
});
