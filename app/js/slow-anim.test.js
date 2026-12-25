// node --test app/js/  (npm test)
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const app = path.join(__dirname, '..');

test('trang nào nạp widget-deco.js / theme-apply.js cũng nạp slow-anim.js trước đó', () => {
  let seen = 0;
  for (const f of fs.readdirSync(app).filter((x) => x.endsWith('.html'))) {
    const html = fs.readFileSync(path.join(app, f), 'utf8');
    const users = ['js/widget-deco.js', 'js/theme-apply.js'].map((s) => html.indexOf(s + '"')).filter((i) => i >= 0);
    if (!users.length) continue;
    seen++;
    const at = html.indexOf('js/slow-anim.js"');
    assert.ok(at >= 0 && at < Math.min(...users), f);
  }
  assert.ok(seen >= 8, `chỉ thấy ${seen} trang`);
});
