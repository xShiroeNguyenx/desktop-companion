# PLAN — Desktop Companion (Live2D Pet standalone + Translate / Quick Reply / Task)

> Phạm vi tài liệu này: **chỉ lên plan**. Việc code bắt đầu sau, từ Phase 0.

---

## 1. Bối cảnh (Context)

Hiện tại tính năng "desktop pet" nằm trong extension VS Code `anime-companion-vscode`. Phần
`desktop-pet/` chỉ là **một vỏ cửa sổ Tauri mỏng (thin sidecar)**: nó KHÔNG tự chứa gì cả — toàn
bộ model Live2D, audio, `main.js`, chat AI và state khởi tạo đều do **extension phục vụ qua
HTTP + WebSocket** (`ModelFileServer` + `DesktopPetBridge` trong extension). Cửa sổ Tauri chỉ làm:
trong suốt, luôn-trên-cùng, click-through, tray menu, kéo-thả, và nối WS về extension
(xem `desktop-pet/src/main.rs`, `desktop-pet/web/index.html`).

Mục tiêu: tách thành **một app desktop độc lập (standalone)** — khởi động cùng Windows, không cần
mở VS Code — và bổ sung các tính năng làm việc với văn bản bôi đen ở **bất kỳ ứng dụng nào**
(Teams, trình duyệt, Word...):

- **Dịch (Translate):** bôi đen một đoạn văn bản → hiện **biểu tượng bông hoa** cạnh con trỏ →
  click vào bông hoa → popup hiển thị bản dịch (kèm tuỳ chọn **thêm ngữ cảnh**).
- **Trả lời nhanh (Quick Reply):** bôi đen đoạn văn bản → chọn "Trả lời" → gõ **tiếng Việt** →
  tự động dịch sang **tiếng Anh hoặc tiếng Nhật** (theo ngôn ngữ của đoạn được chọn) để copy/gửi.
- **Lưu task (TODO):** bôi đen đoạn văn bản → lưu thành một việc cần làm (danh sách TODO cục bộ).
- **Right-click menu** giữ lại 3 chức năng: **Diện mạo** (đổi model Live2D), **Âm thanh**, **Chat AI**.
- **Pet nhìn theo con trỏ (look-at cursor):** mắt/đầu model dõi theo vị trí chuột trên **toàn màn hình**;
  bật/tắt được.

**Quyết định đã chốt với người dùng:**
- Framework: **Tauri 2** (giống source tham khảo, binary nhỏ, khởi động nhanh — phù hợp auto-start).
- Bắt selection: **cả hai** — tự động hiện bông hoa khi bôi đen (global mouse hook) **+** phím tắt dự phòng.

---

## 2. Nguyên tắc kiến trúc (chốt trước khi làm)

1. **Tái dùng FRONTEND, xây lại BACKEND.** Tài sản tái dùng được là phần *render Live2D* và *UI*
   (chạy trong webview): `media/webview/*.js`, `media/lib/*`, `media/live2d/*`, `media/audio/*`,
   `media/companion.css`. Phần *backend* mà extension từng cung cấp (server asset, state init,
   gọi LLM) **phải tự viết lại trong app**.

2. **Bỏ hẳn cầu nối WebSocket — KHÔNG port lại.** WS server + token + `ModelFileServer` trong
   reference tồn tại CHỈ để vượt ranh giới tiến trình *VS Code host ↔ sidecar*. App standalone
   không có ranh giới đó, nên:
   - Phục vụ asset bằng **localhost static server** (Rust, qua `tauri-plugin-localhost` hoặc một
     HTTP server nhỏ) để `main.js` fetch `/media/...` và `index.html` chạy gần như nguyên vẹn.
   - Thay `window.__VS_CODE_BRIDGE__.postMessage` + vòng WS bằng **Tauri `invoke`/`emit`**.
     Bộ "lệnh" mà shim phải hỗ trợ (`setModel`, chat, audio, `runCommand`...) chính là hợp đồng
     đang nằm trong `interaction.js`.
   - Gọi LLM/dịch **từ trong webview** (port code TS provider), đi ra ngoài qua **`tauri-plugin-http`**
     để né CORS — KHÔNG cần viết lại provider bằng Rust.

3. **Selection-capture là điểm sống-còn → spike trước, build UI sau.** (Chi tiết Phase 0.)

4. **Đa cửa sổ, không cướp focus.** Bông hoa và các popup là cửa sổ riêng, always-on-top, phải
   xuất hiện **mà không activate** (no-focus-steal) để không ngắt việc người dùng đang gõ ở app gốc.

---

## 3. Kiến trúc tổng thể

```
┌──────────────────────────────────────────────────────────────────────┐
│  Tauri App (1 tiến trình Rust + nhiều webview window)                  │
│                                                                        │
│  Rust core (main.rs + modules)                                         │
│   ├─ Local asset server (localhost:PORT) → phục vụ media/* , web/*     │
│   ├─ Global mouse hook (WH_MOUSE_LL)  → phát hiện kết thúc bôi đen     │
│   ├─ Global shortcut (hotkey)         → fallback bắt selection         │
│   ├─ Selection reader: lưu clipboard → gửi Ctrl+C → đọc → khôi phục    │
│   ├─ Window manager: pet / flower / popup / tasks / settings          │
│   ├─ Store: settings.json, tasks.json (tauri-plugin-store)            │
│   └─ Autostart (tauri-plugin-autostart)                               │
│                                                                        │
│  Webview windows (HTML/JS, tái dùng frontend)                          │
│   ├─ pet     : Live2D companion (main.js, interaction.js, ...)         │
│   ├─ flower  : nút bông hoa nổi cạnh con trỏ                           │
│   ├─ popup   : kết quả dịch / trả lời nhanh / lưu task                 │
│   ├─ tasks   : danh sách TODO                                          │
│   └─ settings: API key, model, ngôn ngữ, autostart...                  │
│                                                                        │
│  Ra ngoài: tauri-plugin-http → api.anthropic.com (dịch/chat/reply)     │
└──────────────────────────────────────────────────────────────────────┘
```

Luồng tính năng selection (cốt lõi):

```
Người dùng bôi đen text ở app khác
        │  (mouse-up sau drag, hoặc double-click, hoặc hotkey)
        ▼
Rust mouse hook phát hiện → lấy toạ độ con trỏ
        ▼
Selection reader: lưu clipboard cũ → SendInput Ctrl+C → đọc clipboard → khôi phục
        ▼
Nếu có text → show window `flower` tại (x,y), no-activate
        ▼
Click bông hoa → window `popup` mở: [Dịch] [Trả lời] [Lưu task]
        ▼
Dịch/Reply: webview popup gọi LLM qua tauri-plugin-http → render kết quả
Lưu task : ghi vào tasks.json (store)
```

---

## 4. Cấu trúc thư mục dự kiến (`desktop-companion/`)

```
desktop-companion/
├─ PLAN.md                         # file này
├─ package.json                    # scripts build/dev (npm run tauri ...)
├─ tsconfig.json
├─ src/                            # frontend TS/JS (build ra dist/)
│  ├─ providers/                   # PORT từ extension src/chat/*
│  │  ├─ anthropic.ts
│  │  ├─ llm-provider.ts
│  │  ├─ sse-parser.ts
│  │  └─ persona.ts
│  ├─ features/
│  │  ├─ translate.ts              # prompt dịch + ngữ cảnh
│  │  ├─ quick-reply.ts            # VI → EN/JP
│  │  └─ tasks.ts                  # CRUD TODO qua store
│  ├─ bridge.ts                    # shim thay __VS_CODE_BRIDGE__ bằng invoke/emit
│  └─ windows/                     # entry cho từng webview (flower/popup/tasks/settings)
├─ web/                            # HTML cho các webview
│  ├─ pet.html                     # phỏng theo desktop-pet/web/index.html (bỏ WS)
│  ├─ flower.html
│  ├─ popup.html
│  ├─ tasks.html
│  └─ settings.html
├─ media/                          # COPY từ anime-companion-vscode/media
│  ├─ webview/  (main.js, interaction.js, ui.js, audio.js, expression.js, rotation.js, core.js)
│  ├─ lib/      (live2dcubismcore.min.js, pixi.min.js, cubism4.min.js)
│  ├─ live2d/   (Hiyori bundled; Haru/Mao/Miara tải khi cần)
│  ├─ audio/    (ja/vi/en, sfx)
│  └─ companion.css, icon.png, character.png
└─ src-tauri/
   ├─ Cargo.toml                   # phỏng theo desktop-pet/Cargo.toml + plugin mới
   ├─ tauri.conf.json
   ├─ build.rs
   └─ src/
      ├─ main.rs                   # tạo window pet, tray, autostart, asset server
      ├─ windows.rs                # quản lý flower/popup/tasks/settings windows
      ├─ selection.rs              # mouse hook + đọc selection + khôi phục clipboard
      ├─ hotkey.rs                 # global shortcut fallback
      └─ assets.rs                 # localhost static server
```

---

## 5. Kế hoạch theo phase

### Phase 0 — Spike "bắt selection" (LÀM ĐẦU TIÊN, độc lập)
Đây là rủi ro lớn nhất; prototype riêng trước khi dựng UI lên trên.
- **Phát hiện kết thúc bôi đen:** cài `WH_MOUSE_LL` (windows-rs/`windows-sys`). Heuristic:
  *mouse-up sau khi giữ-kéo qua một ngưỡng khoảng cách* → ứng viên; *double-click* → ứng viên;
  *click đơn* → bỏ qua. (Không hoàn hảo — chấp nhận.)
- **Đọc text:** lưu clipboard hiện tại → `SendInput` Ctrl+C → đọc clipboard → **khôi phục clipboard cũ**.
  Ghi rõ nhược điểm: tạm ghi đè clipboard; vài app chặn copy. (UI Automation `TextPattern` né được
  clipboard nhưng KHÔNG ổn định đúng ở Teams/Electron/browser — để v2 cân nhắc, không dùng v1.)
- **Toạ độ bông hoa:** dùng toạ độ con trỏ lúc mouse-up (đường clipboard không cho bounding-box của
  vùng chọn — đặt bông hoa ngay cạnh con trỏ, đúng như ảnh tham khảo).
- **Fallback hotkey:** `tauri-plugin-global-shortcut` (vd `Ctrl+Shift+Space`) → chạy cùng selection reader.
- **Tiêu chí PASS:** lấy đúng text đã bôi đen ở Teams + Chrome + Notepad ≥ ~80% lần; clipboard được
  khôi phục; không cướp focus.

### Phase 1 — Khung app Tauri standalone
- Dựng project Tauri 2 mới; phỏng theo `desktop-pet/Cargo.toml` (đã có `windows-sys`,
  profile release tối ưu kích thước) và `desktop-pet/src/main.rs`.
- **Cửa sổ pet:** tái dùng nguyên cấu hình từ `main.rs`: `transparent(true)`, `decorations(false)`,
  `always_on_top(true)`, `skip_taskbar(true)`, `shadow(false)`; hàm `apply_click_through` (WS_EX_TRANSPARENT
  + `SetWindowPos` SWP_FRAMECHANGED) và lưu/khôi phục vị trí cửa sổ (`desktop-pet-window-position.json`).
  Bỏ phần `build_window_url()` đọc env `ANIME_PET_PORT/TOKEN` — thay bằng URL `http://127.0.0.1:{PORT}/pet.html`
  của asset server cục bộ.
- **Asset server cục bộ** (`assets.rs`): `tauri-plugin-localhost` hoặc HTTP server nhỏ phục vụ `media/` + `web/`.
- **Autostart:** `tauri-plugin-autostart` (đăng ký chạy cùng Windows; bật/tắt được trong Settings).
- **Bundle:** bật `bundle.active` (reference đang `false`) để xuất installer/exe độc lập.

### Phase 2 — Render Live2D (tái dùng frontend, thay bridge)
- Copy `media/webview/*`, `media/lib/*`, `media/live2d/*`, `media/companion.css` sang app.
- `web/pet.html`: phỏng theo `desktop-pet/web/index.html` nhưng **bỏ toàn bộ khối WebSocket/token**.
  Thay vào đó set trực tiếp các `window.__*__` (modelUrl, modelId, audioBaseUrl, voiceLanguage,
  messageLanguage, muted, visibleModels, webviewStrings...) từ store cục bộ, rồi `loadLive2DRuntime()`
  như cũ → nạp `media/webview/main.js` **không sửa**.
- **`bridge.ts` (shim):** cung cấp `window.__VS_CODE_BRIDGE__ = { postMessage(msg) {...} }` chuyển
  `msg` thành `invoke('handle_command', { msg })`; chiều ngược lại Rust `emit` → dispatch `MessageEvent`
  cho runtime (giống `ws.onmessage` cũ). Đối chiếu danh sách lệnh trong `interaction.js`/`main.js`
  (`setModel`, `runCommand`, audio, motion...) để shim phủ đủ.

### Phase 2B — Pet nhìn theo con trỏ (look-at cursor)
Tái dùng phần nhìn-theo-con-trỏ có sẵn trong frontend (`media/webview/rotation.js` + cờ `__FOCUS_FOLLOW__`),
**nhưng đổi nguồn toạ độ chuột** cho phù hợp app standalone.
- **Vấn đề riêng của standalone:** cửa sổ pet nhỏ, con trỏ thường nằm **ngoài** cửa sổ → webview KHÔNG
  nhận `mousemove`; và khi bật **click-through** thì webview càng không nhận sự kiện chuột nào. Reference
  trước đây theo con trỏ *trong* editor/webview, không dùng được nguyên.
- **Giải pháp:** dùng lại **global mouse hook ở Phase 0** để lấy toạ độ chuột toàn màn hình. Rust `emit`
  toạ độ `(x, y)` (throttle ~30–60fps) → `bridge.ts` chuyển thành `MessageEvent` cho `rotation.js`.
- **Quy đổi toạ độ:** `rotation.js` quy đổi điểm chuột màn hình sang góc nhìn **tương đối với tâm cửa sổ pet**
  (dùng vị trí + kích thước cửa sổ pet đang lưu) → điều khiển hướng mắt/đầu (và xoay nhẹ thân nếu model hỗ trợ).
- **Bật/tắt:** cờ `__FOCUS_FOLLOW__` từ store; toggle trong right-click menu (nhóm **Diện mạo**) và Settings.
  Vẫn theo dõi được cả khi click-through đang bật (vì nguồn là global hook, không phụ thuộc focus).

### Phase 3 — Right-click menu (Diện mạo / Âm thanh / Chat AI)
- Menu context đã có sẵn trong `media/webview/interaction.js` với nhiều nhóm. **Rút gọn còn 3 nhóm**:
  - **Diện mạo:** mở model panel (`showModelPanel()` đã có) → đổi Live2D model. Nguồn model lấy từ
    `window.__VISIBLE_MODELS__` (set từ store thay vì extension). Kèm toggle **Nhìn theo con trỏ** (Phase 2B).
  - **Âm thanh:** chọn ngôn ngữ giọng (ja/vi/en), ambient, mute — tái dùng `media/webview/audio.js`.
  - **Chat AI:** mở khung chat → gọi LLM (Phase tiếp). Bỏ các nhóm Git/Workflow/Agent/Desktop-mode.
- Đổi `vscode.postMessage(...)` thành shim `__VS_CODE_BRIDGE__.postMessage(...)` (đã có ở Phase 2).

### Phase 4 — Bông hoa selection + popup khung
- **Window `flower`** (`web/flower.html`): cửa sổ nhỏ, trong suốt, always-on-top, **no-activate**
  (`WS_EX_NOACTIVATE`), không skip nhận click. Rust hiện nó tại toạ độ con trỏ khi Phase 0 báo có
  selection; ẩn khi click ra ngoài / Esc / hết thời gian.
- Click bông hoa → mở **window `popup`** với 3 nút: **Dịch**, **Trả lời**, **Lưu task**, kèm sẵn
  đoạn text đã chọn (truyền qua state Rust hoặc query param).

### Phase 5 — Dịch (Translate) + ngữ cảnh
- **`features/translate.ts`** dựng prompt dịch, gọi `providers/anthropic.ts` (port từ
  `src/chat/providers/anthropic.ts` + `sse-parser.ts`) qua `tauri-plugin-http`.
- Tự nhận diện ngôn ngữ nguồn; mặc định dịch sang **tiếng Việt** (đổi được trong Settings).
- **Ngữ cảnh:** popup có ô "Ngữ cảnh" (vd: "đây là chat công việc về tính toán lương") → chèn vào
  system/prompt để dịch sát nghĩa hơn. Stream kết quả vào popup; nút **Copy**.
- Model mặc định: `claude-haiku-4-5-20251001` (nhanh/rẻ, đúng default reference) — đổi được trong Settings.

### Phase 6 — Trả lời nhanh (Quick Reply: VI → EN/JP)
- **`features/quick-reply.ts`:** nhận đoạn gốc đã chọn + câu trả lời tiếng Việt người dùng gõ →
  prompt LLM: "người dùng đang trả lời tin nhắn [gốc], hãy dịch câu trả lời tiếng Việt sang
  [ngôn ngữ của đoạn gốc: EN hoặc JP], giữ giọng điệu phù hợp công việc."
- Ngôn ngữ đích = **ngôn ngữ phát hiện của đoạn được chọn** (gốc tiếng Nhật → trả lời tiếng Nhật;
  gốc tiếng Anh → tiếng Anh). Có thể override EN/JP thủ công.
- Kết quả: nút **Copy** (và tuỳ chọn auto-paste ở v2).

### Phase 7 — Lưu task (TODO)
- **`features/tasks.ts`:** model đơn giản (KHÔNG dùng event-sourcing như task-mind — quá nặng cho nhu cầu này):
  ```ts
  interface Task { id: string; text: string; sourceApp?: string; note?: string;
                   done: boolean; createdAt: string; }
  ```
- Lưu vào `tasks.json` qua **`tauri-plugin-store`**.
- **Window `tasks`:** danh sách TODO — thêm/sửa/đánh dấu xong/xoá; mở từ right-click menu hoặc tray.
- Từ popup selection: nút "Lưu task" tạo task với `text` = đoạn đã chọn (+ ô ghi chú tuỳ chọn).

### Phase 8 — Settings & API key
- **Window `settings`:** nhập **API key** (lưu an toàn — `tauri-plugin-stronghold` hoặc tối thiểu là
  file trong app_config_dir, ghi rõ đánh đổi bảo mật), chọn **model**, **ngôn ngữ dịch đích**,
  bật/tắt **autostart**, bật/tắt **auto-flower**, đổi **hotkey**, **mute** mặc định.
- Tray menu (phỏng `main.rs`): Show/Hide pet, Mở Tasks, Mở Settings, Toggle click-through, Quit.

---

## 6. Bản đồ tái dùng (Reuse map)

| Cần | Lấy từ | Ghi chú |
|-----|--------|---------|
| Render Live2D | `media/webview/main.js`, `core.js`, `expression.js`, `rotation.js` | dùng gần như nguyên |
| Nhìn theo con trỏ | `media/webview/rotation.js`, cờ `__FOCUS_FOLLOW__` | tái dùng; đổi nguồn toạ độ = global hook |
| Context menu + model panel | `media/webview/interaction.js` | rút gọn còn 3 nhóm |
| Audio/ambient | `media/webview/audio.js`, `media/audio/*` | dùng nguyên |
| Bubble + panels | `media/webview/ui.js`, `media/companion.css` | dùng nguyên |
| Lib Live2D | `media/lib/{live2dcubismcore,pixi,cubism4}.min.js` | copy |
| Model assets | `media/live2d/{Hiyori,Haru,Mao,Miara}` | Hiyori bundle, còn lại tải sau |
| Window/tray/click-through Rust | `desktop-pet/src/main.rs` | dùng `apply_click_through`, lưu vị trí; bỏ env WS |
| Bootstrap HTML | `desktop-pet/web/index.html` | bỏ WS, set `__*__` trực tiếp |
| LLM provider | `src/chat/providers/anthropic.ts`, `llm-provider.ts`, `sse-parser.ts`, `persona.ts` | port sang webview, gọi qua tauri-plugin-http |

(Đường dẫn trên tính từ gốc `anime-companion-vscode/`.)

---

## 7. Tech stack & phụ thuộc

- **Tauri 2.1** (Rust + webview), `serde`, `serde_json`, `url`, `windows-sys` (đã dùng trong reference).
- **Plugin Tauri:** `tauri-plugin-autostart`, `tauri-plugin-http`, `tauri-plugin-store`,
  `tauri-plugin-global-shortcut`, `tauri-plugin-clipboard-manager`, và `tauri-plugin-localhost`
  (hoặc HTTP server tự viết). Cân nhắc `tauri-plugin-stronghold` cho API key.
- **Rust native (windows):** `WH_MOUSE_LL` hook, `SendInput`, `WS_EX_TRANSPARENT`/`WS_EX_NOACTIVATE`,
  `SetWindowPos` — qua `windows-sys`/`windows` crate.
- **Frontend:** PIXI.js + Live2D Cubism 4 (đã bundle trong `media/lib`).
- **LLM:** Anthropic Claude (mặc định `claude-haiku-4-5-20251001`).
- **Build prereq:** Rust stable + MSVC C++ Build Tools (như `desktop-pet/README.md` mô tả).

---

## 8. Rủi ro & cách giảm thiểu

1. **Bắt selection không ổn định** (rủi ro #1): heuristic mouse-up dễ false-positive; vài app chặn
   Ctrl+C. → Spike Phase 0 trước; luôn có **hotkey fallback**; cho tắt auto-flower trong Settings.
2. **Ghi đè clipboard:** save/restore clipboard quanh mỗi lần đọc; cảnh báo người dùng trong Settings.
3. **Cướp focus:** mọi cửa sổ overlay đặt `WS_EX_NOACTIVATE` + không `set_focus()` khi hiện.
4. **CORS khi gọi LLM từ webview:** đi qua `tauri-plugin-http` (request từ Rust) thay vì `fetch` trình duyệt.
5. **Bảo mật API key:** ưu tiên stronghold; nếu dùng file thì để trong `app_config_dir`, nêu rõ đánh đổi.
6. **Frontend phụ thuộc protocol cũ:** phải đối chiếu kỹ tập lệnh trong `interaction.js`/`main.js` khi
   viết `bridge.ts` shim — rủi ro thiếu lệnh làm vỡ tính năng.
7. **Nhìn theo con trỏ tốn CPU / giật:** stream toạ độ chuột liên tục có thể nặng. → **throttle** (~30–60fps),
   chỉ gửi khi toạ độ đổi đủ ngưỡng; tạm dừng feed khi pet đang ẩn.

---

## 9. Kiểm thử (Verification)

- **Phase 0:** chạy thử bắt selection ở Teams / Chrome / Notepad → in ra text bắt được; xác nhận
  clipboard khôi phục và không cướp focus.
- **Pet:** `npm run tauri dev` → pet hiện, trong suốt, luôn-trên-cùng, kéo-thả, đổi model (Diện mạo),
  âm thanh/mute hoạt động, chat AI trả lời.
- **Nhìn theo con trỏ:** bật toggle → di chuột khắp màn hình (cả ngoài cửa sổ pet, cả khi click-through bật)
  → mắt/đầu model dõi theo đúng hướng; tắt toggle → model về idle; kiểm tra CPU không tăng bất thường.
- **Dịch:** bôi đen đoạn tiếng Nhật ở Teams → bông hoa hiện → click → popup ra bản dịch tiếng Việt;
  thêm ngữ cảnh → dịch lại sát hơn.
- **Quick reply:** bôi đen tin nhắn tiếng Nhật → "Trả lời" → gõ tiếng Việt → ra tiếng Nhật → Copy.
- **Task:** bôi đen đoạn bất kỳ → "Lưu task" → xuất hiện trong window Tasks → đánh dấu done/xoá; còn
  sau khi khởi động lại app.
- **Autostart:** bật trong Settings → khởi động lại Windows → app tự chạy.
- **Build:** `npm run tauri build` → ra installer/exe độc lập chạy không cần VS Code.

---

## 10. Lộ trình thực thi (gợi ý thứ tự)

1. **Phase 0** — spike bắt selection (rủi ro cao nhất, làm trước, độc lập).
2. **Phase 1 + 2 + 2B** — dựng khung Tauri standalone + render được Live2D (pet hiển thị) + nhìn theo con trỏ.
3. **Phase 3** — right-click menu 3 nhóm (Diện mạo / Âm thanh / Chat AI).
4. **Phase 4** — nối Phase 0 vào UI: bông hoa + popup khung.
5. **Phase 5 → 7** — Dịch → Trả lời nhanh → Lưu task.
6. **Phase 8** — Settings, API key, autostart, đóng gói (`tauri build`).

---

## 11. Việc để sau (Backlog)

### 11.1 Giọng nói khớp nhân vật (nhân bản giọng)

**Hiện trạng.** Các engine giọng nói vẫn **tắt và ẩn** (`TTS_ENABLED = false` trong
`src-tauri/src/tts.rs`, nhóm "🔊 Giọng nói" trong `app/settings.html` có
`style="display:none"`): chưa có hướng phù hợp cho máy người dùng. Thứ đang chạy là clip
thu sẵn (đoạn dưới). Code có sẵn ba engine: giọng Windows (WinRT), Edge Neural và
**server giọng nói tự chạy** (engine `server`: gửi từng câu tới `POST /v1/audio/speech`
kiểu OpenAI, nhận WAV). Engine `server` là đường cho giọng nhân bản: đã thử OmniVoice
(model trong repo VoiceStudio) nhân bản từ `app/media/audio/vi/help.mp3`, chạy được trên
GPU 4 GB, khoảng 3 giây mỗi câu. App không nhúng model và không tự bật server.
Việc còn lại bên dưới (quyền dùng giọng, cách phát hành server cho người dùng phổ thông)
vẫn mở.

**Clip thu sẵn cho câu mẫu.** Người dùng phổ thông không chạy nổi server (cần GPU, ~7 GB
đĩa), nên câu mẫu tiếng Việt không có biến lúc chạy được đọc sẵn bằng giọng nhân bản và
đóng gói ở `app/media/audio/vi/lines/<mã>.mp3` (120 trên 121 câu của cặp xưng hô em / anh, ~3,4 MB; câu `WeatherFog` "Trời sương thế
này…" bị model chèn lời clip mẫu vào đầu ở mọi seed đã thử nên không có clip).
`tts::say` tra clip theo mã băm của câu đã dựng (`tts::clip_file`); engine giọng nói đang
bật thì engine đọc thay. Webview chỉ phát khi đang chọn giọng tiếng Việt. Khi sửa hay thêm
câu mẫu trong `lines.rs`: chạy test `dump_fixed_vi_lines` (xuất danh sách câu), cho server
giọng đọc các câu chưa có clip, xoá clip cũ (test `every_bundled_clip_belongs_to_a_current_line`
đỏ nếu còn sót). Câu bubble phía JS (`pet.bubbles.*`) có 11 clip đặt tên theo khoá:
`app/media/audio/vi/bubble-<key>.mp3`, phát bằng `sayBubble(key)` trong `interaction.js`
(`playVoiceClip` của `tts-player.js`, chung hàng đợi mấp máy miệng). Chưa làm: các cặp
xưng hô khác, tiếng Nhật / tiếng Anh.

**Hai giọng tiếng Việt.** Menu Giọng nói có hai mục tiếng Việt, mỗi mục một thư mục cùng
tên file: `vi` (OmniVoice, bản nhân bản, weights CC BY-NC nên chỉ phi thương mại) và
`vi-el` (ElevenLabs, giọng gốc "Linh" do tác giả tự thiết kế; đủ 121 câu mẫu + 11 bubble,
đã nén lại 24 kHz). Rust chỉ gửi tên file (`pet:tts:clip`), webview lấy thư mục theo giọng
đang chọn. Sáu clip gốc (headpat, poke…) giống nhau ở cả hai thư mục.

**Để giọng mới được nghe thấy (code 2026-11-13, cần thử GUI).** Giọng mặc định cũ là `ja`
nên clip tiếng Việt chỉ phát khi người dùng tự đổi giọng. `app/js/voice-core.js` (hàm thuần,
có test): bản cài mới (`__INIT_FRESH__` = chưa xem hướng dẫn, Rust tiêm) lấy giọng theo ngôn
ngữ chữ (vi → `vi-el`, en → `en`) và ghi lại ngay; người dùng cũ chưa chọn giọng giữ `ja` và
được mời MỘT lần đổi sang giọng Việt (thẻ `openVoiceOffer` trong `tour.js`, dùng chung khung
thẻ hướng dẫn nên bấm được lúc click-through; cờ `voiceOffered` trong localStorage; hiện là
tính đã hỏi). Tour thêm bước 🔊 (thành 6 bước). Nếu app chuyển sang
thương mại: gỡ thư mục clip của `vi` (hoặc thay bằng bản ElevenLabs) trước khi bật thu tiền.

**Hướng làm.** Thêm một engine thứ ba gọi tới server nhân bản giọng (model quá nặng để
nhúng vào app, app chỉ gọi HTTP):

| | Server chạy trên máy (GPT-SoVITS, CosyVoice, F5-TTS…) | Dịch vụ trực tuyến (ElevenLabs, Fish Audio…) |
|---|---|---|
| Chi phí | Miễn phí | Trả theo lượng ký tự |
| Phần cứng | Nên có GPU NVIDIA; CPU thì chậm | Không cần |
| Cài đặt | Python + PyTorch, vài GB, tự chạy server | Chỉ cần API key |
| Riêng tư | Không gửi gì ra ngoài | Gửi giọng mẫu + câu nói lên máy chủ |

**Cần quyết trước khi làm:**
1. **Quyền dùng giọng.** Kiểm nguồn gốc các file trong `app/media/audio/{ja,vi,en}`. Nếu là
   giọng diễn viên thật, nhân bản rồi phát hành trong app public là rủi ro pháp lý và đạo đức.
   Giấy phép model mẫu Live2D không bao gồm quyền nhân bản giọng. Chỉ dùng cá nhân thì nhẹ hơn;
   muốn phát hành thì dùng giọng có giấy phép rõ hoặc giọng của người đồng ý.
2. **Tiếng Việt.** GPT-SoVITS, XTTS mạnh ja/zh/en/ko nhưng không có tiếng Việt chính thức;
   F5-TTS có bản cộng đồng cho tiếng Việt; dịch vụ trả phí như ElevenLabs hỗ trợ tiếng Việt.
   (Kiểm lại lúc làm — các model này thay đổi nhanh.) Giọng mẫu tiếng Nhật mà nói tiếng Việt
   là trường hợp khó đoán chất lượng nhất.
3. **Audio mẫu.** Cần ít nhất vài giây giọng sạch: không nhạc nền, không hiệu ứng, tốt nhất có
   lời thoại chép lại. Các clip SFX hiện có có thể quá ngắn hoặc lẫn tiếng cười/hiệu ứng.
4. **Máy có GPU NVIDIA không**, quyết định chạy server tại máy hay dùng dịch vụ.

**Các bước:**
1. Kiểm các file audio sẵn có: độ dài, độ sạch, nguồn gốc.
2. Chốt phương án (server trên máy / dịch vụ) theo mục "Cần quyết" ở trên.
3. Nếu chạy trên máy: viết hướng dẫn dựng server từng bước cho Windows; người dùng tự chạy và
   tự nghe đánh giá giọng.
4. Thêm engine vào `tts.rs` + Cài đặt: địa chỉ server (hoặc API key), file giọng mẫu, nút
   Nghe thử. Báo lỗi rõ khi server không chạy (đừng im lặng).
5. Bật lại `TTS_ENABLED`, hiện lại nhóm Giọng nói, thêm mục CHANGELOG.

**Việc liên quan nên làm cùng:** tự chọn giọng theo ngôn ngữ của câu trả lời (hiện một giọng
đọc mọi ngôn ngữ, nghe rất lạ); tinh chỉnh `MOUTH_GAIN` trong `tts-player.js` khi đã nghe thật;
câu pet tự bắt chuyện ngay sau khởi động có thể bị chặn autoplay nếu chưa bấm vào pet lần nào.

### 11.2 Việc nhỏ còn tồn

Đã làm xong (2026-10-13): nút ⏹ huỷ trả lời, "Hỏi em" khi bật Click-through, key Gemini
chuyển sang header, chat tạo task bằng thẻ `[task: ...]`.
Đã làm xong (2026-10-14): bộ đếm 30 giây "Không nhận được phản hồi" huỷ luôn request phía Rust.

Còn mở:
- Chat mới **tạo** được task; chưa đánh dấu xong / xoá task qua chat. (Gộp vào Phase 10, mục 12.5.)

---

## 12. Companion features: nhắc việc, nhận biết máy tính, thân thiết, mini game

> Lập kế hoạch ngày 2026-10-15, tính từ v0.4.1. Chưa code.

### 12.1 Đánh giá: tính năng nào làm được, nền sẵn có tới đâu

| # | Tính năng đề xuất | Nền đã có trong code | Còn thiếu | Độ khó | Ưu tiên |
|---|---|---|---|---|---|
| 5 | **Task & Reminder** | Danh sách task (`store.rs` `Task`, `app/tasks.html`); chat tạo task bằng thẻ `[task: …]`; pet tự bắt chuyện, có nhắc nghỉ mắt nhưng **do LLM tự chọn** (`chat.rs` `start_proactive_loop`) | Hạn chót cho task; nhắc sức khoẻ **theo giờ cố định, không cần API key**; khen thưởng khi xong việc; chat đánh dấu xong/xoá task | Vừa | **1** |
| 7 | **Desktop Awareness** | Biểu cảm `sleepy`, `focus` đã có trong `EMOTIONS`; vòng Pomodoro ring + lệnh `pomodoroStart/Break/Stop/Tick` còn trong `main.js`/`ui.js` (thừa hưởng từ extension, phía Rust chưa có); `windows-sys` đã bật `Win32_System_SystemInformation`, `Win32_System_Threading`, `Win32_UI_Input_KeyboardAndMouse` | Đo thời gian idle; chào khi quay lại; phiên Focus phía Rust; im khi đang trình chiếu / toàn màn hình; cảnh báo CPU/RAM (tuỳ chọn) | Vừa | **2** |
| 6 | **Daily Life & Relationship** | Pet biết giờ địa phương (`local_time`) và việc chưa xong (`context_block`); lịch sử chat lưu trên máy | Trạng thái thân thiết (điểm, cấp, chuỗi ngày); chào buổi sáng; sinh nhật, ngày kỷ niệm quen nhau | Vừa | **3** |
| 8 | **Mini Games** | Vuốt đầu (`headpat`), chọc (`poke`), bấm liên tục (`spamClick`) đã có phản ứng + âm thanh; radial menu dễ thêm mục | Oẳn tù tì (kéo-búa-bao), đoán số | Thấp | **4** |

Ghi chú: "oẳn tù tì" và "kéo-búa-bao" là **cùng một trò**, chỉ làm một. "Vuốt ve để nhận phản ứng"
đã có sẵn, chỉ cần nối nó vào điểm thân thiết (mục 12.7).

**Kết luận:** cả 4 nhóm đều thêm được. Thứ tự hợp lý là 5 → 7 → 6 → 8, vì:
- 5 cho giá trị dùng hằng ngày rõ nhất, và tái dùng nhiều nhất cái đã có.
- 7 cần cùng một hạ tầng với 5 (đo idle, biết khi nào được phép lên tiếng). Làm 5 trước thì 7
  chủ yếu là thêm nguồn sự kiện.
- 6 cộng điểm từ hành động của 5, 7, 8 (xong việc, xong phiên Focus, chơi game, vuốt đầu), nên
  làm sau khi đã có các nguồn đó.
- 8 độc lập, rẻ, làm lúc nào cũng được. Có thể kéo lên trước nếu muốn một bản phát hành nhỏ nhanh.

### 12.2 Nguyên tắc chung (chốt trước khi làm)

1. **Không cần API key vẫn chạy.** Nhắc nghỉ, nhắc hạn, khen thưởng, chào hỏi, mini game đều có
   **câu mẫu cục bộ** (`lines.rs`). Có API key thì LLM chỉ làm câu nói **tự nhiên hơn** (tuỳ chọn
   trong Settings), không phải điều kiện để tính năng hoạt động. Lý do: người chưa nhập key vẫn
   thấy app có ích ngay lần đầu. Câu mẫu có đủ **vi / ja / en** và dùng tên pet + xưng hô do
   người dùng chọn (12.4b), không viết cứng "anh/em".
2. **Một "trọng tài lời nói" duy nhất.** Mọi câu pet tự nói (nhắc nghỉ, hạn chót, chào lại, cảnh
   báo CPU, tự bắt chuyện) đi qua **một hàng đợi có ưu tiên + khoảng nghỉ tối thiểu**. Không có
   module nào tự gọi `showMessage` riêng. Nếu không, 4 tính năng cùng lúc sẽ biến pet thành máy
   spam.
3. **Quyền riêng tư của Desktop Awareness:** chỉ đọc **số liệu trạng thái** (số giây idle, máy
   có đang toàn màn hình hay không, % CPU/RAM). **Không** đọc tên cửa sổ, tên tiến trình, nội
   dung màn hình, phím gõ. Mọi thứ có công tắc trong Settings; CPU/RAM **mặc định tắt**.
4. **Không biến thành game nặng.** Không tiền ảo, không cửa hàng, không phạt khi bỏ lỡ ngày (không
   trừ điểm, không câu trách móc). Điểm thân thiết chỉ tăng, có trần mỗi ngày để không "cày" được.
5. **Logic quyết định là hàm thuần có test** (khi nào nhắc, mốc hạn chót, cộng điểm, phân xử ưu
   tiên). Vòng lặp nền và UI chỉ gọi các hàm đó. Test viết cạnh code theo kiểu `#[cfg(test)] mod
   tests` như `chat.rs`, `tts.rs` đang làm.
6. **Dữ liệu cũ đọc được.** Trường mới thêm vào `Task`/`Settings` đều có `#[serde(default)]`;
   file mới (`bond.json`) thiếu hoặc hỏng thì dùng mặc định, không làm hỏng app.

### 12.3 Kiến trúc

```
src-tauri/src/
├─ companion.rs   (MỚI) vòng tick 30s duy nhất + trọng tài lời nói
│                       thay cho start_proactive_loop hiện tại trong chat.rs
├─ awareness.rs   (MỚI) idle (GetLastInputInfo), toàn màn hình
│                       (SHQueryUserNotificationState), CPU/RAM (GetSystemTimes,
│                       GlobalMemoryStatusEx); chỉ trả số liệu, không lưu gì
├─ reminders.rs   (MỚI) hàm thuần: nhắc sức khoẻ tới hạn chưa, task đang ở mốc hạn nào
├─ focus.rs       (MỚI) phiên Focus/Pomodoro: trạng thái + chuyển pha (hàm thuần)
├─ bond.rs        (MỚI) điểm thân thiết, chuỗi ngày, cột mốc; đọc/ghi bond.json
├─ lines.rs       (MỚI) kho câu mẫu vi/ja/en theo loại sự kiện, có biến {me} {you}
│                       {name}…, chọn không lặp lại (12.4b)
├─ persona.rs     (MỚI) dựng prompt hệ thống + "Address" (tên pet, xưng hô, ngôn ngữ)
│                       từ Settings, thay chuỗi "em/anh" viết cứng trong chat.rs
├─ notify.rs      (MỚI) toast Windows cho hạn chót (tauri-plugin-notification)
├─ chat.rs        (SỬA) proactive_due/proactive_prompt giữ lại, gọi từ companion.rs;
│                       thêm thẻ [done: …] và hạn chót trong [task: …]
└─ store.rs       (SỬA) Task.due_at, Task.reminded; Settings thêm các công tắc mới

app/
├─ js/tasks.js        (SỬA) chọn hạn chót, hiện "còn 2 giờ" / "quá hạn"
├─ js/settings.js     (SỬA) nhóm "Nhắc nhở", "Nhận biết máy tính", "Thân thiết"
├─ media/webview/main.js, ui.js   (SỬA nhẹ) dùng lại Pomodoro ring + hiệu ứng achievement
└─ media/webview/games.js         (MỚI) oẳn tù tì, đoán số
```

**Luồng của `companion.rs` (mỗi 30 giây):**

```
đọc Settings + số liệu awareness (idle, fullscreen, cpu/ram)
        ▼
mỗi nguồn trả về 0..n "ý muốn nói" { loại, ưu tiên, câu, biểu cảm, motion? }
  reminders (sức khoẻ, hạn chót) · awareness (chào lại, buồn ngủ, CPU)
  focus (hết pha) · bond (chào sáng, cột mốc) · chat (tự bắt chuyện)
        ▼
trọng tài (hàm thuần, có test):
  - im lặng nếu: pet ẩn / đang nằm trong bảng / đang trả lời chat /
    "Đừng làm phiền" / đang toàn màn hình hoặc trình chiếu
  - trong phiên Focus chỉ cho qua: hết pha Focus, hạn chót tới giờ
  - cách câu tự nói trước ≥ N phút (mặc định 10), trừ ưu tiên cao nhất
  - chọn 1 câu ưu tiên cao nhất; câu bị hoãn thì giữ lại tick sau,
    câu hết hạn ý nghĩa (vd "chào lại" sau 5 phút) thì bỏ
        ▼
send setExpression / playMotion / showMessage (+ TTS nếu bật) như hiện nay
```

Thứ tự ưu tiên: hạn chót tới giờ > hết pha Focus > chào lại / chào sáng > nhắc sức khoẻ >
cột mốc thân thiết > cảnh báo CPU/RAM > tự bắt chuyện.

**"Đừng làm phiền":** mục mới trong tray và radial menu, tắt mọi câu tự nói trong 1 giờ (hoặc
tới khi bật lại). Lệnh người dùng chủ động (chat, game) vẫn chạy.

### 12.4 Phase 9: Nền tảng (trọng tài + idle)

Làm trước vì 3 phase sau đều cần.
- `awareness.rs`: `idle_secs()` bằng `GetLastInputInfo` + `GetTickCount` (đã có feature).
  `is_fullscreen_busy()` bằng `SHQueryUserNotificationState` (cần thêm feature
  `Win32_UI_Shell`): trả true khi đang trình chiếu / game toàn màn hình / chế độ yên lặng.
- `companion.rs`: vòng tick + hàm thuần `arbitrate(candidates, ctx) -> Option<Utterance>`.
- Chuyển `start_proactive_loop` thành một nguồn của trọng tài. Thêm điều kiện: **không tự bắt
  chuyện khi người dùng đang idle** (họ không ngồi đó thì nói cho ai nghe). Hiện tại pet vẫn nói
  khi máy bỏ trống.
- "Đừng làm phiền" trong tray + radial menu.
- **Test:** bảng tình huống cho `arbitrate` (ẩn, docked, đang trả lời, fullscreen, khoảng nghỉ,
  hai ứng viên cùng lúc, câu hết hạn ý nghĩa); `proactive_due` có idle.
- Không có thay đổi người dùng nhìn thấy ngoài "Đừng làm phiền" và việc pet thôi nói khi máy bỏ
  trống. Có thể gộp phát hành với Phase 10.

**Đã code (2026-10-15, chưa phát hành):**
- `awareness.rs` (`snapshot()`: idle, fullscreen, màn hình khoá), `companion.rs` (`arbitrate`,
  `blocked`, `prune`, vòng 30s, DND). `chat::start_proactive_loop` đã bỏ; phần hỏi model còn lại là
  `chat::proactive_line`.
- Khác plan: khoảng nghỉ giữa hai câu là hằng `QUIET_GAP_SECS` = 10 phút, chưa có trong Settings
  (thêm ô chỉnh ở nhóm ⏰ Nhắc nhở của Phase 10). `Kind` đã khai đủ các loại của Phase 10–12 để test
  thứ tự ưu tiên, các loại chưa có nguồn đánh dấu `#[allow(dead_code)]`.
- Khác hành vi cũ: tự bắt chuyện bị chặn (ẩn, rời máy, toàn màn hình, DND…) thì **chờ**, không bỏ
  lượt rồi đợi thêm cả chu kỳ như trước. Rời máy 2 tiếng quay lại thì pet có thể nói ngay; Phase 11
  thay bằng câu chào lại (ưu tiên cao hơn, và khoảng nghỉ sẽ chặn câu tự bắt chuyện ngay sau đó).
- DND: tray "🔕 Đừng làm phiền (1 giờ)" / "🔔 Bật lại lời nhắc", và một mục trên vòng menu tròn
  của pet. Chỉ giữ trong RAM: thoát app là mất.

### 12.4b Phase 9B: Tên pet, xưng hô, ngôn ngữ câu nói

Làm ngay sau Phase 9, **trước khi viết bất kỳ câu mẫu nào**, vì mọi câu mẫu đều phụ thuộc vào nó.

**Hiện trạng cần sửa:**
- Prompt hệ thống trong `chat.rs` viết cứng `Xưng "em", gọi người dùng là "anh"`, và các chuỗi
  `context_block`, `proactive_prompt`, `with_selection` cũng viết cứng "anh".
- "Ngôn ngữ chữ" (menu Âm thanh → 💬) chỉ đổi `window.__MESSAGE_LANGUAGE__` trong webview:
  không lưu lại (`pet-config.js` luôn đặt `'vi'`) và Rust không biết. Khởi động lại là mất.

**Settings mới:**

| Trường | Ý nghĩa | Mặc định |
|---|---|---|
| `pet_name` | Tên người dùng đặt cho pet; rỗng = chưa đặt | rỗng |
| `user_name` | Pet gọi người dùng bằng tên gì (tuỳ chọn) | rỗng |
| `vi_self` / `vi_user` | Cặp xưng hô tiếng Việt: pet tự xưng / gọi người dùng | `em` / `anh` |
| `ja_honorific` | Hậu tố khi gọi tên bằng tiếng Nhật: `さん` / `くん` / `ちゃん` / `様` / không | `さん` |
| `message_language` | `vi` / `ja` / `en`, nguồn duy nhất cho câu mẫu + ngôn ngữ trả lời chat | `vi` |

- Cặp xưng hô tiếng Việt chọn từ danh sách: em–anh, em–chị, mình–bạn, tớ–cậu, em–sếp, và ô "tự
  nhập" (cả hai phía, tối đa 12 ký tự). Tiếng Anh chỉ dùng tên (`user_name` hoặc bỏ trống). Tiếng
  Nhật dùng `user_name` + `ja_honorific`; pet xưng `わたし`.
- Tên pet là **một tên chung**, không theo từng model Live2D: người dùng đặt tên cho "bạn đồng
  hành", đổi ngoại hình vẫn là cô ấy. (Đổi được trong Settings.)
- Tên và xưng hô chỉ nằm trong `settings.json` trên máy, giống lịch sử chat.

**Luồng đặt tên:**
1. Chưa có `pet_name`: sau lần chào đầu tiên (hoặc lần đầu mở chat), pet nói một lần
   "Bạn chưa đặt tên cho em nè… đặt cho em một cái tên nha?" kèm nút **✏️ Đặt tên** trên bubble.
   Từ chối hoặc đóng thì không hỏi lại trong 7 ngày, tối đa 3 lần, sau đó chỉ còn trong Settings.
2. Bấm nút → ô nhập nhỏ ngay trên bubble (không mở cửa sổ mới). Tên được làm sạch: cắt khoảng trắng,
   1–20 ký tự, bỏ ký tự điều khiển và `[` `]` (để không lẫn với thẻ cảm xúc/task).
3. Lưu xong → biểu cảm `love`/`shy`, câu cảm ơn có tên mới ("Mây… em thích tên này lắm, cảm ơn anh
   nha~"), cộng điểm thân thiết khi Phase 12 đã có. Đây là cột mốc "được đặt tên", nói đúng một lần.
4. **Đặt tên qua chat:** "từ giờ em tên là Mây nhé" → model trả thẻ `[name: Mây]`, Rust kiểm như
   bước 2 rồi mới lưu. Bubble chỉ báo "đã nhận tên" **sau khi lưu thật**, lỗi thì nói lý do (đúng
   cách thẻ `[task: …]` đang làm).
5. Đổi tên lần sau (Settings hoặc chat) → câu "Từ giờ em là Mây nha", không lặp lại câu cảm ơn
   lần đầu.
6. Xưng hô chọn ở Settings, cũng hỏi nhẹ một lần ngay sau khi đặt tên: "Em nên gọi bạn là gì nè?"
   với các nút cặp xưng hô phổ biến.

**Kho câu mẫu đa ngôn ngữ (`lines.rs`):**
- Khoá theo loại sự kiện, mỗi loại có danh sách câu cho `vi`, `ja`, `en`. Mỗi câu là mẫu có biến:
  `{me}` (pet tự xưng), `{you}` (gọi người dùng), `{name}` (tên pet), `{task}`, `{when}`…
- Hàm thuần `render(template, &Address) -> String`. Tiếng Việt viết hoa chữ đầu câu khi `{you}`/
  `{me}` đứng đầu câu ("Anh ơi…" / "Chị ơi…"). Tên pet rỗng thì câu dùng biến thể không có tên.
- Câu tiếng Nhật và tiếng Anh viết riêng cho tự nhiên, **không dịch máy từng câu tiếng Việt**.
  Mỗi loại sự kiện tối thiểu 6 câu mỗi ngôn ngữ.
- Test bắt buộc: **mọi khoá có đủ 3 ngôn ngữ**, không câu nào còn sót `{` chưa thay, không mẫu nào
  dùng biến lạ. Test này chặn được việc thêm câu tiếng Việt rồi quên ja/en.

**Prompt hệ thống:** dựng từ Settings thay cho chuỗi cứng: tên pet, cặp xưng hô, ngôn ngữ trả lời.
`message_language` = `ja`/`en` thì yêu cầu model trả lời bằng ngôn ngữ đó. Các chuỗi
`context_block`/`proactive_prompt` gửi model vẫn viết bằng tiếng Việt cũng được (model hiểu), chỉ
phần **người dùng nhìn thấy** mới phải theo ngôn ngữ đã chọn. Sửa luôn các test hiện có đang chứa
"anh".

**Ngôn ngữ chữ được lưu:** menu 💬 gửi `setMessageLanguage` → Rust lưu vào `Settings`; lúc tạo cửa
sổ pet, Rust tiêm giá trị đã lưu (như đang làm với `__INIT_MODEL__`) thay cho `'vi'` cứng.

**Test:** làm sạch tên (rỗng, quá dài, ký tự điều khiển, dấu `[` `]`, emoji, chữ Nhật), parse thẻ
`[name: …]`, `render` cho cả 3 ngôn ngữ và các cặp xưng hô, kiểm đủ khoá 3 ngôn ngữ, dựng prompt
theo Settings.

**Đã code (2026-10-15, chưa phát hành):**
- `persona.rs` (Lang, Address, render, sanitize_name, name_ask_due, system_prompt), `lines.rs`
  (13 loại câu × vi/ja/en), `naming.rs` (luồng đặt tên + xưng hô), `app/media/webview/naming.js`
  (thẻ trên pet). Câu khen tờ note ghim và câu "Đừng làm phiền" đã chuyển sang `lines.rs`.
- Xin tên là một nguồn của trọng tài (`Kind::AskName`, ưu tiên sau Welcome). Không hỏi khi
  click-through đang bật (thẻ không bấm được) và không tính là một lần hỏi.
- Đặt tên từ Cài đặt khi pet đang nằm trong bảng: không mở thẻ hỏi xưng hô (pet bị khoá click,
  ô xưng hô có ngay trong bảng), đánh dấu là đã hỏi.
- **Chưa làm:** chữ trên giao diện (menu, bảng Cài đặt, bảng Công việc, tờ note) vẫn chỉ tiếng
  Việt; "Ngôn ngữ chữ" mới đổi câu pet nói + câu trả lời chat. Muốn dịch giao diện là một việc
  riêng (i18n toàn app).

### 12.4c Ghim task lên desktop (đã code 2026-10-15, chưa phát hành)

Yêu cầu thêm của người dùng: bấm 📌 ở một task → task thành **tờ note dán trên màn hình desktop**,
có **cây ghim** ở trên, đầu ghim là **mặt nhân vật**.

- `src-tauri/src/pins.rs`: mỗi task ghim là một cửa sổ trong suốt `pin-<id>` (`app/pin.html`,
  `app/js/pin.js`). Không luôn-nổi theo mặc định (nằm như widget, cửa sổ khác che được); nút 📍
  bật luôn-nổi cho từng tờ. Ẩn khỏi taskbar + Alt+Tab (`WS_EX_TOOLWINDOW`).
- `Task` thêm `pinned`, `pin_pos`, `pin_top` (`serde(default)`). Mở app thì các tờ đang ghim hiện
  lại đúng chỗ; màn hình phụ đã rút thì tờ note tự về màn hình chính.
- Kéo tờ note ở bất cứ đâu; vị trí ghi vào `tasks.json` sau khi đứng yên 400ms.
- ✓ Xong trên tờ note: đóng dấu "XONG!", tờ rơi xuống, task chuyển sang Đã làm, pet khen một câu.
  ✕ gỡ ghim (task vẫn còn). Nhấp đúp mở bảng Công việc. Alt+F4 = gỡ ghim.
- Đầu ghim: pet cắt phần đầu nhân vật từ canvas Live2D (128px) sau khi nạp model, chỉ lưu khi chưa
  có ảnh hoặc đổi model (`pin_avatar.png` + `.model` trong config dir). Chưa có ảnh thì dùng
  `media/character.png`.
- Tối đa 8 tờ. `tasks.json` giờ được đọc-sửa-ghi trong một khoá (`store::update_tasks`) vì
  nhiều cửa sổ cùng ghi.
- **Còn lại / giới hạn:** câu khen trong `pins.rs` (`PRAISES`) còn viết cứng "anh/em", chuyển
  sang `lines.rs` ở Phase 9B. Win+D (Show desktop) che cả tờ note (muốn tờ note nằm hẳn trong lớp
  desktop phải gắn vào cửa sổ `WorkerW` của Explorer, để sau). Khi có hạn chót (Phase 10), tờ
  note hiện thêm "còn 2 giờ" / "quá hạn".

### 12.5 Phase 10: Task & Reminder Companion

**a) Hạn chót cho task**
- `Task` thêm `due_at: String` (millis, rỗng = không có hạn) và `reminded: String` (mốc nhắc gần
  nhất đã nói, để không nhắc lặp). Cả hai `#[serde(default)]`.
- Lệnh mới `tasks_set_due(id, due_at)`. Bảng Tasks: nút 📅 mở ô chọn ngày + giờ (giờ tuỳ chọn,
  bỏ trống = cuối ngày 23:59). Dòng task hiện "còn 2 giờ", "hôm nay", "quá hạn 1 ngày" (màu nhạt
  dần theo mức gấp). Danh sách "Chưa xong" xếp theo hạn gần nhất trước, task không hạn xuống dưới.
- Hàm thuần `due_stage(now, due_at) -> None | DayBefore | HourBefore | Due | Overdue(days)`.
  Mỗi mốc chỉ nhắc **một lần** (so với `reminded`); quá hạn nhắc tối đa một lần mỗi ngày, ngừng
  sau 3 ngày để không thành cằn nhằn.
- Chat: thẻ `[task: gửi báo cáo | due: 2026-10-16 17:00]`. Prompt hệ thống đã có giờ hiện tại nên
  model quy đổi được "mai 5 giờ chiều". Ngày giờ không parse được thì vẫn lưu task, báo "📝 Đã lưu
  task (chưa hiểu hạn chót)" chứ không im lặng bỏ hạn.
- `context_block` gửi kèm hạn của từng task, để "hôm nay còn gì gấp không em?" trả lời đúng.

**b) Nhắc nghỉ mắt, uống nước, vận động**
- Settings nhóm "⏰ Nhắc nhở": 3 công tắc + chu kỳ (phút).
  Mặc định (đã chốt, 12.10): nghỉ mắt **bật, 45'** · uống nước **bật, 60'** · đứng dậy **bật, 60'**.
- Cả 3 cùng bật nên dễ rơi trùng lúc: hai loại tới hạn cách nhau < 10 phút thì **gộp thành một
  câu** ("uống ngụm nước rồi đứng dậy vươn vai chút nha"), có câu mẫu riêng cho các cặp gộp. Hàm
  thuần `merge_health(due_list)`.
- Hàm thuần `health_due(now, last_fired, last_return_from_idle, interval)`. Điểm quan trọng: đồng
  hồ **đếm thời gian ngồi máy liên tục**, không đếm giờ đồng hồ. Người dùng idle ≥ 5 phút được
  tính là đã nghỉ, đặt lại bộ đếm nghỉ mắt + đứng dậy. Không nhắc khi đang idle.
- Câu mẫu trong `lines.rs` (mỗi loại ~8 câu, chọn không lặp câu vừa nói). Kèm biểu cảm/motion.
- Nhắc nghỉ mắt kèm gợi ý 20-20-20 (nhìn xa 6 mét trong 20 giây).

**c) Hoàn thành việc → khen thưởng**
- Khi `tasks_set_done(id, true)` (từ bảng Tasks hoặc từ chat): pet đổi biểu cảm `happy`, chạy một
  motion vui, nói một câu khen từ `lines.rs`. Không cần LLM, phản hồi ngay lập tức.
- Thưởng lớn hơn khi: xong **việc cuối cùng** trong danh sách ("hết sạch việc rồi!"), xong việc
  **trước hạn**, xong việc thứ 3/5/10 trong ngày. Dùng lại `showAchievementUnlockEffect` (đã có
  trong `interaction.js`) cho mốc lớn.
- "Mở khoá": mỗi cấp thân thiết (Phase 12) mở thêm một bộ câu khen và motion. Trước Phase 12 thì
  chỉ có bộ câu cơ bản.
- Khen thưởng **không** đi qua khoảng nghỉ tối thiểu của trọng tài (người dùng vừa thao tác, đây
  là phản hồi chứ không phải câu tự nói), nhưng vẫn im khi "Đừng làm phiền" bật.

**d) Chat đánh dấu xong / xoá task** (việc tồn ở 11.2)
- Thẻ `[done: <id hoặc đoạn đầu tên task>]`, `[delete: …]`. `context_block` gửi kèm id ngắn của
  task. Khớp không chắc chắn (nhiều task gần giống) thì **không làm gì**, bubble hỏi lại. Xoá qua
  chat thì báo rõ "🗑 Đã xoá task: …".

**e) Thông báo Windows (toast) cho hạn chót** (đã chốt, 12.10)
- Thêm `tauri-plugin-notification` (khai trong `src-tauri/Cargo.toml`, đăng ký trong `main.rs`,
  thêm quyền vào `capabilities/default.json`).
- **Khi nào gửi toast:** mốc hạn chót (`HourBefore`, `Due`, `Overdue`) tới lúc mà pet **không nói
  được**: pet đang ẩn, hoặc đang trình chiếu / toàn màn hình. Pet đang hiện thì chỉ nói bằng
  bubble, không gửi toast trùng. Nhắc sức khoẻ, chào hỏi **không** gửi toast (không đáng làm phiền
  ở mức hệ điều hành).
- Nội dung toast theo `message_language` + tên pet làm tiêu đề ("Mây 🌸: còn 1 giờ nữa là tới hạn
  'gửi báo cáo'"). Không chứa ghi chú của task, chỉ tên task (toast có thể hiện trên màn hình khoá).
- Bấm toast → hiện pet và mở bảng Tasks, cuộn tới task đó.
- Mốc đã báo bằng toast được ghi vào `reminded` như bubble, nên lúc pet hiện lại **không nhắc lần
  nữa**.
- Settings: công tắc "Thông báo Windows khi tới hạn" (mặc định **bật**), nằm trong nhóm ⏰.
- **API im lặng:** Windows có thể chặn thông báo (Focus Assist, tắt thông báo cho app) mà plugin
  vẫn báo thành công. Settings có nút **Gửi thử** + dòng hướng dẫn "không thấy thông báo? kiểm tra
  Cài đặt Windows → Thông báo". Lỗi gửi toast thì ghi log và rơi về bubble khi pet hiện lại (không
  đánh dấu `reminded`).
- Bản dev (`tauri dev`) có thể không hiện toast vì chưa cài app (thiếu AppUserModelID). Phải thử
  bằng bản build đã cài.

**Test:** `due_stage` (biên giờ, đổi ngày, task không hạn, đồng hồ lùi), parse `due:` trong thẻ,
`health_due` (idle đặt lại bộ đếm, không nhắc lúc idle), `merge_health`, chọn câu không lặp, khớp
`[done: …]`, hàm chọn kênh `deliver_channel(pet_visible, fullscreen, kind) -> Bubble|Toast|Hold`.

**Đã code (2026-10-15, chưa phát hành):**
- `reminders.rs` (lịch, mốc hạn chót, `parse_due`, `HealthClock`, `reward_kind`), `taskref.rs`
  (mã ngắn `#4821`, khớp thẻ done/delete), `rewards.rs` (đánh dấu xong + khen, dùng chung cho bảng
  Công việc / tờ note / chat), `notify.rs` (toast). `companion.rs` thêm nguồn Deadline + Health và
  đường toast. `app/js/due.js` + `due.test.js` (test JS đầu tiên, `npm test`). CI chạy thêm
  `cargo test` + `npm test` (trước đây chỉ `cargo check`).
- **Khác plan:** mốc "trước 1 ngày" đổi thành **"hôm nay tới hạn" lúc 7:00 sáng** ngày đó (task
  chỉ có ngày lưu hạn 23:59, nên "trước 24 giờ" rơi vào gần nửa đêm hôm trước). Mốc còn lại:
  còn < 1 giờ, tới giờ, quá hạn 1/2/3 ngày. Mốc bắt đầu trước lúc tạo task thì bỏ qua.
- **Khác plan:** `Task.reminded` là số (rank của mốc), không phải chuỗi.
- **Chưa làm:** bấm vào toast để mở bảng Công việc (plugin thông báo trên Windows chưa cho bắt sự
  kiện bấm một cách đơn giản). DND giờ chặn bubble nhưng hạn chót vẫn đi bằng toast (Windows có chế
  độ Không làm phiền riêng nếu muốn chặn cả toast).
- **Chưa làm:** hiệu ứng `showAchievementUnlockEffect` cho mốc lớn (dữ liệu nó cần là định dạng của
  extension). Mốc lớn hiện chỉ đổi biểu cảm `love` + câu khen riêng.

### 12.6 Phase 11: Desktop Awareness

- **Buồn ngủ:** idle ≥ 10 phút (chỉnh được) → biểu cảm `sleepy`, chậm motion idle. **Không
  nói** (không ai ở đó để nghe), chỉ đổi dáng.
- **Chào khi quay lại:** idle ≥ 10 phút rồi có input → một câu chào lại, ưu tiên cao. Câu khác
  nhau theo thời gian vắng (10 phút / >1 giờ / qua đêm) và theo giờ trong ngày. Lần đầu trong
  ngày thì để Phase 12 thay bằng **chào buổi sáng**.
- **Phiên Focus (Pomodoro):** `focus.rs` giữ trạng thái `{ phase: Focus|Break, started, length }`.
  - Mở từ radial menu "🍅 Tập trung" và tray. Mặc định 25' Focus / 5' nghỉ, chỉnh trong Settings.
  - Dùng lại `pomodoroStart/Tick/Break/Stop` + vòng ring đã có trong `main.js`/`ui.js`, chỉ
    viết phía Rust phát các lệnh này. Tick mỗi giây chỉ gửi khi pet đang hiện.
  - Trong Focus: biểu cảm `focus`, trọng tài chặn mọi câu tự nói trừ hạn chót tới giờ.
  - Hết Focus → khen + gợi ý nghỉ (thay luôn cho nhắc nghỉ mắt của chu kỳ đó). Nghỉ mà idle thì
    tính là nghỉ thật.
- **Im khi toàn màn hình / trình chiếu:** `is_fullscreen_busy()`; câu bị hoãn tới khi thoát.
  Đây là điều kiện chặn, không phải sự kiện.
- **CPU / RAM cao (mặc định TẮT):** lấy mẫu mỗi 30s bằng `GetSystemTimes` + `GlobalMemoryStatusEx`.
  Nhắc khi **liên tục ≥ 2 phút** vượt ngưỡng (CPU 90%, RAM 90%, chỉnh được), mỗi loại tối đa một
  lần / 30 phút. Câu nhắc nhẹ ("máy đang thở dốc đó anh"), **không** kể tên tiến trình (chính sách
  12.2.3). Không lấy mẫu khi công tắc tắt.
- Settings nhóm "🖥️ Nhận biết máy tính": buồn ngủ khi idle, chào khi quay lại, im khi toàn màn
  hình, cảnh báo CPU/RAM. Có một dòng nói rõ app **đọc gì và không đọc gì**.

**Test:** chuyển trạng thái idle → về (ngưỡng, nhiều lần liên tiếp), máy trạng thái Focus (hết
pha, dừng giữa chừng, máy ngủ rồi thức dậy làm nhảy giờ), cửa sổ "liên tục ≥ 2 phút" của CPU,
phép tính % CPU từ hai mẫu `GetSystemTimes`.

**Đã code (2026-10-15, chưa phát hành, dự kiến v0.6.0):**
- `awareness.rs` thêm `Presence` (sự kiện Sleepy / Wake / Back{away_secs}), `cpu_percent` +
  `cpu_times` (GetSystemTimes), `ram_percent` (GlobalMemoryStatusEx), `Sustain` (vượt ngưỡng liên
  tục ≥ 2 phút, nguội 30 phút). `focus.rs` (Session Focus → Break → Idle; máy ngủ qua cả phiên thì
  về Idle im lặng). `companion.rs`: vòng 1 giây cho phiên Tập trung (vẽ vòng đếm bằng lệnh
  `pomodoroTick` có sẵn trong `ui.js`), `awareness_candidates` (chào lại, cảnh báo máy),
  `welcome_key`, `kick` (chạy trọng tài ngay khi hết pha). Ctx.focus chặn mọi câu trừ hạn chót.
- Không dùng 3 lệnh cũ `pomodoroStart/Break/Stop` trong `main.js` (câu viết cứng "Onii-chan");
  câu nói đi qua `lines.rs`, nét mặt giữ bằng `setExpression` không thời hạn.
- Phiên Tập trung chỉ giữ trong RAM (thoát app là mất phiên).
- **Khác plan:** hết giờ nghỉ thì phiên kết thúc, không tự chạy phiên mới (người dùng tự bấm 🍅).
- **Còn hạn chế:** câu trả lời chat có biểu cảm tạm (8 giây) sẽ đưa nét mặt về neutral sau đó, làm
  mất nét "focus" / "sleepy" đang giữ cho tới lần đổi pha kế tiếp.

### 12.7 Phase 12: Daily Life & Relationship

- **`bond.json`** (trong `app_config_dir`, cạnh `tasks.json`):
  ```json
  { "first_seen": "2026-10-15", "points": 0, "active_days": 0,
    "last_active_day": "", "streak": 0, "today": { "day": "", "earned": {} },
    "milestones_shown": [], "last_greeting_day": "" }
  ```
- **Cộng điểm** (hàm thuần `award(state, event, today) -> state`), mỗi loại có trần/ngày:
  có mặt trong ngày +5 · xong task +2 (trần 10) · xong phiên Focus +3 (trần 9) · chat +1 (trần 5)
  · vuốt đầu +1 (trần 3) · chơi game +1 (trần 3). Không bao giờ trừ điểm.
- **Cấp:** Mới quen (0) → Quen biết (50) → Thân thiết (200) → Tri kỷ (500) → Không thể thiếu
  (1000). Khoảng 1 tháng dùng đều đặn lên cấp 3 (con số cụ thể chỉnh sau khi dùng thật). Cấp ảnh
  hưởng tới: câu mẫu được mở, độ thân mật trong prompt hệ thống (một dòng "mức thân thiết hiện
  tại: …"), motion khen thưởng.
- **Chào buổi sáng:** input đầu tiên trong ngày (sau 5:00) → chào kèm tóm tắt: số việc hạn hôm
  nay, việc quá hạn, chuỗi ngày. Có key thì LLM viết câu chào theo ngữ cảnh, không có thì câu mẫu.
- **Cột mốc:** 7 / 30 / 100 / 365 ngày kể từ `first_seen`, mỗi lần lên cấp, chuỗi 7 ngày. Mỗi
  cột mốc nói **đúng một lần** (`milestones_shown`), dùng hiệu ứng achievement.
- **Sinh nhật:** ô "Ngày sinh của bạn" (chỉ ngày/tháng, không năm, tuỳ chọn) trong Settings. Ngày
  đó: câu chúc riêng + motion. Ngày kỷ niệm quen nhau = `first_seen` hằng năm.
- **Hội thoại theo ngày:** `context_block` gửi thêm thứ trong tuần, cấp thân thiết, chuỗi ngày.
  Câu mẫu có biến thể thứ Hai / thứ Sáu / cuối tuần.
- Bảng nhỏ "💗 Thân thiết" (mở từ radial menu): cấp, thanh tiến độ, số ngày quen nhau, chuỗi ngày,
  các cột mốc đã đạt. Không có bảng xếp hạng, không có nhiệm vụ hằng ngày.

**Test:** `award` (trần/ngày, qua ngày mới, chuỗi đứt rồi nối lại, đồng hồ lùi), tính cấp, chọn
cột mốc chưa nói, đọc `bond.json` hỏng → mặc định.

**Đã code (2026-10-15, chưa phát hành, dự kiến cùng v0.6.0 với Phase 11):**
- `bond.rs` (thuần): `Bond`, `award` (trần/ngày, chuỗi ngày, không trừ điểm), `level` / `progress`
  / `level_name` (vi/ja/en), `milestones_due`, `daily_greeting_due`, `parse_birthday`.
  `store.rs`: `load_bond` / `update_bond` (khoá; chỉ ghi file khi dữ liệu đổi).
- Nguồn điểm đã nối: có mặt (lượt 30 giây của trọng tài, khi không vắng), xong việc
  (`rewards::complete`), xong phiên Tập trung, mỗi câu hỏi chat, vuốt đầu (lệnh `headpat` pet đã
  gửi sẵn), được đặt tên lần đầu. `Event::Game` chờ Phase 13.
- `companion.rs`: `bond_sync` (chào đầu ngày `Kind::Welcome` tag "daily" thay cho câu chào lại
  cùng lúc, cột mốc `Kind::Milestone` tag "ms:<tag>"), `show_bond_card`, `bond_context` (một dòng
  gửi model: cấp, số ngày quen nhau, chuỗi ngày — prompt dặn cấp càng cao nói càng thân mật).
- Bảng 💗 trên pet: `app/media/webview/bond.js`. Sinh nhật: hai ô ngày / tháng trong Cài đặt →
  *Bạn đồng hành*, lưu "MM-DD", `settings_set` kiểm hợp lệ.
- **Khác plan:** câu chào đầu ngày không đổi giọng theo cấp, và chưa có bộ câu khen "mở khoá" theo
  cấp (mục 12.5c) — cấp mới chỉ ảnh hưởng prompt chat và câu chúc mừng lên cấp. Thêm sau nếu cần.
- **Cần xem:** vòng menu chuột phải giờ có 8 mục ở vòng đầu (2 nhóm + Chat, Công việc, Tập trung,
  Thân thiết, Đừng làm phiền, Cài đặt); nếu chật quá thì gom bớt vào một nhóm.

### 12.8 Phase 13: Mini Games

- Radial menu thêm mục **🎮 Chơi**, mở một panel nhỏ cạnh pet (cùng kiểu panel chat).
- **Oẳn tù tì:** 3 nút ✊✌️✋, pet ra tay ngẫu nhiên (`crypto.getRandomValues`), biểu cảm thắng/
  thua/hoà, đếm tỉ số trong phiên. Chơi tới 3 thắng thì kết thúc ván.
- **Đoán số:** pet nghĩ số 1–100, tối đa 7 lượt, trả lời "cao hơn / thấp hơn", biểu cảm đổi dần
  khi người dùng gần đúng.
- Một ván ≤ 1–2 phút, đóng panel lúc nào cũng được, không lưu ván dở.
- Kết quả ván gửi về Rust (`pet:game:result`) chỉ để cộng điểm thân thiết.
- Logic (luật thắng thua, so số) tách thành hàm thuần trong `app/media/webview/games-core.js`, test
  bằng `node --test` (có sẵn trong Node, không thêm dependency). Thêm script `"test"` vào
  `package.json`. Đây sẽ là test JS đầu tiên của repo.
- Để sau (không làm bây giờ): trò "bắt chuột" cần cửa sổ phủ màn hình, trò dùng LLM (đố chữ).

**Đã code (2026-10-15, chưa phát hành, dự kiến cùng v0.6.0):**
- `app/js/games-core.js` (thuần, `window.GamesCore`): `randInt`, `rpsPick` / `rpsRound` /
  `rpsScore` (ai đủ 3 trận thắng trước), `guessNew` / `guess` (1–100, 7 lượt, nhập sai không mất
  lượt), `warmth`. Test: `games-core.test.js` (`npm test`).
- `app/media/webview/games.js`: bảng chơi trên pet, chữ vi/ja/en, nét mặt pet đổi theo từng lượt,
  ngẫu nhiên bằng `crypto.getRandomValues`. Hết ván → `game:result` → `bond::Event::Game`.
- Vòng menu: 🍅 Tập trung, 💗 Thân thiết, 🎮 Chơi gom vào nhóm **💞 Đồng hành** (vòng đầu còn 7 mục).
- **Chưa làm:** câu pet nói trong game là chữ trên bảng (không qua bubble / kho câu Rust), nên chưa
  theo cặp xưng hô tiếng Việt — dùng tên pet (hoặc "Em") và "Bạn". Trò "bắt chuột" và trò dùng AI
  vẫn để sau như plan.

**Làm lại ở v0.7.0 (2026-10-16):** bảng chơi trên pet (`games.js`) bị bỏ, thay bằng cửa sổ riêng:
- **Trang Mini Games** `arcade.html` + `js/arcade.js` (cửa sổ `arcade`, 726×475): 3 thẻ game
  (ảnh ở `media/arcade/`), game của ngày (`GamesCore.dailyPick`), thành tích đọc từ
  localStorage (`rpsStats`, `guessStats`, `minesStats`), điểm thân thiết qua `game_info`.
  "Chơi ngay" → lệnh `open_mini_game(kind)` ẩn trang và mở cửa sổ game.
- **Oẳn tù tì** `game.html` + `js/game-rps.js`, **Đoán số** `guess.html` + `js/game-guess.js`
  (648×404), **Gỡ bom** `mines.html` + `js/game-mines.js` (728×448, luật thuần ở
  `js/mines-core.js`, có test). Hết ván → lệnh `game_result` → `bond::Event::Game`.
- Ảnh biểu cảm Miu dùng chung ở `media/game/` (wink / think / cheer / pout / draw).
- Câu pet nói trong game đã theo cặp xưng hô (`game_info` trả `you` / `me`).
- **Chưa làm:** Gỡ bom dùng lại 5 ảnh của oẳn tù tì (nhân vật trong ảnh thiết kế không tách nền
  sạch được); CSS chung giữa các cửa sổ game chưa gom thành một file.

**Thêm ở v0.11.9 (2026-11-04): Ghép Miu** `merge.html` + `js/game-merge.js` (cửa sổ `merge`,
cùng khổ 648×404 với Oẳn tù tì), luật thuần ở `js/merge-core.js` (có test). Kiểu 2048, bàn 4×4,
13 bậc: Miu tím → tuyết → hồng (mỗi màu 2 bậc: ngái ngủ → cổ vũ), 4 model (Lolita → Kawaii →
Pastel → Aristocrat, dòng Gothic / Snow do người chơi chọn), rồi Angel tím → tuyết → hồng.
**Thắng ở Angel tím (bậc 11 = mốc 2048)**, sau đó chơi tiếp lấy điểm. Ván dở / thành tích ở
localStorage (`mergeGame4`, `mergeStats4`). `quests::GAMES` thêm `merge` (vòng "game của ngày" đổi
từ 3 thành 4 trò). Trang Mini Games 4 thẻ (thẻ Ghép Miu chưa có ảnh vẽ sẵn, đang ghép ảnh Angel +
mặt Miu). **v0.12.3:** thêm dòng model Pink (có `pink-lolita`). **Chưa làm:** đưa sang Anna App, thưởng kẹo riêng.

### 12.9 Settings mới (tổng hợp)

| Nhóm | Trường (`Settings`) | Mặc định |
|---|---|---|
| 🌸 Bạn đồng hành | `pet_name`, `user_name`, `vi_self`, `vi_user`, `ja_honorific`, `message_language` (chi tiết 12.4b) | rỗng / rỗng / em / anh / さん / vi |
| ⏰ Nhắc nhở | `remind_eyes_min`, `remind_water_min`, `remind_stand_min` (0 = tắt) | 45 / 60 / 60 |
| | `due_toast` (thông báo Windows khi tới hạn mà pet ẩn) | bật |
| | `quiet_gap_min` (khoảng nghỉ giữa hai câu tự nói) | 10 |
| | `llm_lines` (dùng LLM viết câu nhắc khi có key) | tắt |
| 🍅 Tập trung | `focus_min`, `break_min` | 25 / 5 |
| 🖥️ Nhận biết | `sleepy_idle_min` (0 = tắt), `welcome_back`, `quiet_fullscreen` | 10 / bật / bật |
| | `sysmon_enabled`, `cpu_warn_pct`, `ram_warn_pct` | **tắt** / 90 / 90 |
| 💗 Thân thiết | `birthday` (`MM-DD`, rỗng = không có) | rỗng |

Tất cả `#[serde(default = …)]`. "Đừng làm phiền" là trạng thái tạm (trong RAM), không lưu vào
Settings.

### 12.10 Quyết định đã chốt (2026-10-15)

1. **Nhắc nhở bật cả 3 loại theo mặc định:** nghỉ mắt 45', uống nước 60', đứng dậy 60'. Mỗi loại
   tắt riêng được. (Chu kỳ 60' của uống nước / đứng dậy là đề xuất, đổi được trong Settings.)
2. **Có dùng thông báo Windows (toast)** cho hạn chót khi pet đang ẩn (chi tiết 12.5e).
3. **Có Đặt tên + Xưng hô.** Pet xin người dùng đặt tên, cảm ơn khi được đặt tên. Làm **trước**
   kho câu mẫu, ở Phase 9B (12.4b). Mọi câu mẫu và prompt dùng biến, không viết cứng "anh/em".
4. **Câu mẫu đủ 3 thứ tiếng vi / ja / en**, chọn theo "Ngôn ngữ chữ" (Phase 9B lưu lựa chọn này
   lại và gửi sang Rust).

### 12.11 Lộ trình phát hành đề xuất

| Bản | Nội dung | Người dùng thấy gì |
|---|---|---|
| **v0.5.0** ✅ (phát hành 2026-10-15) | Ghim task (12.4c) + Phase 9 + 9B + Phase 10, cộng các việc phát sinh: link bấm được trong task, Bunny Lounge (nhân vật bám mép bảng Cài đặt / Công việc / Trợ lý văn bản, mặc định tắt), giao diện Trợ lý văn bản theo phong cách Cài đặt, sửa lỗi thu nhỏ bảng để pet nằm trơ | Xem CHANGELOG [0.5.0] |
| **v0.6.0** ✅ (phát hành 2026-10-15) | Phase 11 + 12 + 13 gộp một bản, cộng: "🗂️ Mở đầy đủ" trên menu chuột phải (trợ lý văn bản ở chế độ tự gõ), biểu tượng game trên đầu pet, nhóm menu 💞 Đồng hành | Xem CHANGELOG [0.6.0] |
| **v0.7.0** ✅ (phát hành 2026-10-16) | Trang Mini Games, oẳn tù tì và đoán số thành cửa sổ riêng, game mới Gỡ bom, ⚙ Cài đặt xuống ô dưới cùng của menu tròn | Xem CHANGELOG [0.7.0] |
| **v0.8.0** ✅ (phát hành 2026-10-16) | Mục 13 (Phase 14 + 15 + 16): hiệu ứng thời tiết toàn màn hình, theo mùa & giờ, thời tiết thật (Open-Meteo), thẻ dự báo, widget ghim, pet nói về thời tiết + bản tin sáng; nhóm ☁️ Thời tiết trên menu tròn; Bunny Lounge thêm thẻ thời tiết + trang Mini Games | Xem CHANGELOG [0.8.0] |
| **v0.9.0** ✅ (phát hành 2026-10-16) | Lịch tháng ghim trên desktop: âm lịch Việt Nam (múi +7), ngày lễ, chấm hạn chót task, thêm việc theo ngày, Miu mini; mở từ khay, 💞 → 📅, Cài đặt. Sửa pet nằm ngoài màn hình khi rút màn hình phụ, autostart trỏ nhầm bản dev; ảnh mới cho nhân vật thẻ thời tiết + Mini Games | Xem CHANGELOG [0.9.0] |
| **v0.9.1** ✅ (phát hành 2026-10-16) | Pet nói về lịch (ngày lễ, Rằm, mùng 1, nhắc tối hôm trước; lunar.rs, calendar_talk.json); sinh nhật 🎂 trên lịch; đồng hồ ghim có giờ thế giới (tối đa 2 múi) + hàng 🍅 Tập trung; khung widget chung pin_widget.rs; nhóm 🧩 Widget trong Cài đặt + Xếp gọn; 4 biểu cảm Miu mới; test dịch thử mọi file JS | Xem CHANGELOG [0.9.1] |
| **v0.9.2** ✅ (phát hành 2026-10-19) | Mục 14 Phase 17: 🍬 kẹo (collection.json, cộng song song điểm thân thiết), cửa sổ Bộ sưu tập, 5 skin widget, 3 hiệu ứng (pháo hoa, mưa hoa anh đào, pháo giấy), đổi bộ nhân vật + bộ mặt Miu lúc chạy. Nội dung Phase 18: Bunny Lounge còn 2 cô thỏ; bộ nhân vật 🐱 Neko Lounge, 🦊 Hồ ly, ❄️ Xứ Tuyết; bộ Miu ❄️ tuyết, 🦇 Gothic (miu_sets.rs); giao diện ❄️ băng tuyết / 🦇 Gothic Lolita áp cho mọi khung (theme-apply.js, theme-snow/gothic/pages.css); nhân vật bám mép cả Bộ sưu tập; Miu trong game theo bộ đã chọn | Xem CHANGELOG [0.9.2] |
| **v0.9.3** (chuẩn bị phát hành 2026-10-19) | Mục 14 Phase 19: 🎰 Candy Capsule (gacha.rs, collection_pull, js/gacha-fx.js: máy SVG, hoạt cảnh theo hạng), bảng giá v2 (giá ×10, kẹo ×10, `migrate` nhân kẹo cũ), 3 chế độ cửa sổ (Capsule · Cửa hàng · Lịch sử). Thêm món chỉ-code: 4 skin, 3 hiệu ứng (mưa tim, bong bóng, sao băng), nhóm 💬 Bong bóng thoại + 🌸 Bông hoa (deco-apply.js). Giao diện 🦊 đền hồ ly (theme-fox.css) | Xem CHANGELOG [0.9.3] |

Toàn bộ mục 12 (Phase 9 → 13) đã xong ở v0.5.0 + v0.6.0. Việc còn treo nằm ở ghi chú "Chưa làm"
/ "Còn hạn chế" của từng phase, và mục 11 (giọng nói nhân bản, việc nhỏ còn tồn).

Mỗi bản: `cargo test` + `npm test` + `cargo build` xanh (CI chạy `cargo check`, `cargo test`,
`npm test`), thêm mục CHANGELOG ở đúng version sẽ ship, bump version ở `package.json`,
`package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`.

### 12.12 Kiểm thử bằng tay (ngoài unit test)

- Chỉnh chu kỳ nhắc về 1 phút để thử nhanh: nhắc đúng lúc; bỏ máy 5 phút → quay lại thì được chào
  và bộ đếm nghỉ mắt đã đặt lại; không có hai câu tự nói cách nhau dưới `quiet_gap_min`.
- Task hạn sau 2 phút → nhắc đúng một lần ở mốc "tới giờ", khởi động lại app không nhắc lại.
- Mở PowerPoint trình chiếu / video toàn màn hình → pet im; thoát ra → câu bị hoãn mới nói.
- Phiên Focus: ring chạy, không có câu nhắc chen ngang, hết pha thì khen + gợi ý nghỉ.
- Tắt cảnh báo CPU → xác nhận không còn lấy mẫu (CPU của app không đổi).
- Xoá `bond.json` / sửa nó thành JSON hỏng → app vẫn chạy, bắt đầu lại từ cấp 0.
- Không nhập API key: mọi tính năng ở mục 12 vẫn chạy bằng câu mẫu.
- Cài mới (xoá `settings.json`): pet xin đặt tên đúng một lần; đặt tên → câu cảm ơn có tên; đóng
  không đặt → 7 ngày sau mới hỏi lại. Đặt tên qua chat "từ giờ em tên là …" → Settings cập nhật.
- Đổi cặp xưng hô sang "mình–bạn" → câu nhắc, câu khen, câu chat đều đổi theo, không còn "anh".
- Đổi "Ngôn ngữ chữ" sang ja rồi en → câu nhắc + chat trả lời đúng ngôn ngữ; khởi động lại app
  vẫn giữ lựa chọn.
- Bản build đã cài: ẩn pet, đặt task hạn sau 2 phút → toast hiện, bấm toast mở pet + bảng Tasks;
  hiện pet lại thì không nhắc lặp. Tắt thông báo của app trong Windows → nút Gửi thử báo được
  hướng dẫn kiểm tra.

## 13. Thời tiết: hiệu ứng toàn màn hình + dự báo

> Lập kế hoạch ngày 2026-10-16, tính từ v0.7.0. Phase 14 → 16 đã code, phát hành chung ở **v0.8.0**.

### 13.1 Mục tiêu

- **Hiệu ứng thời tiết phủ toàn màn hình:** mưa, tuyết, gió (lá / cánh hoa anh đào), sương mù,
  nắng, sao đêm, sấm chớp. Hiệu ứng nằm **trên desktop và các app khác nhưng dưới pet và các bảng
  của app**, và **không bao giờ chặn chuột / bàn phím**.
- **Pet sống cùng thời tiết:** đổi nét mặt, nói câu hợp thời tiết ("Mưa rồi, {you} nhớ mang ô
  nha~"), có câu báo thời tiết buổi sáng.
- **Thẻ dự báo là một cửa sổ riêng** (đã chốt 2026-10-16), giống thẻ Widgets của Windows: nhiệt
  độ hiện tại, cao / thấp, dự báo 5–7 ngày, biểu đồ nhiệt độ theo giờ kèm khả năng mưa (%), đổi
  °C / °F, "cập nhật lúc …".
- **Ghim thời tiết lên desktop** (đã chốt 2026-10-16), giống ghim task: một widget nhỏ nằm trên
  màn hình, kéo đi được, nhớ vị trí, tự cập nhật (13.7b).

### 13.2 Nguồn dữ liệu: Open-Meteo

| Lựa chọn | Kết luận |
|---|---|
| MSN Weather (thẻ Widgets của Windows) | **Không dùng.** Không có API công khai; các endpoint ẩn `api.msn.com/weather/...` dùng key nhúng của Microsoft, không tài liệu, có thể bị chặn, vi phạm điều khoản. |
| Azure Maps Weather | Chính thức nhưng cần subscription key. Key không giấu được trong app desktop phát hành → mỗi người phải tự tạo key hoặc phải có server trung gian. Không đáng. |
| **Open-Meteo** | **Chọn.** Miễn phí, **không cần key**, có hiện tại + theo giờ + theo ngày, khả năng mưa, gió, mã thời tiết WMO, kèm API tìm toạ độ theo tên thành phố. |

- Dự báo: `https://api.open-meteo.com/v1/forecast` với `current`, `hourly`
  (`temperature_2m`, `precipitation_probability`, `weather_code`), `daily`
  (`temperature_2m_max/min`, `weather_code`), `timezone=auto`.
- Tìm thành phố: `https://geocoding-api.open-meteo.com/v1/search?name=…&language=vi|ja|en`.
- **Ghi công bắt buộc** (dữ liệu CC BY 4.0): dòng nhỏ "Dữ liệu thời tiết: Open-Meteo.com" trên thẻ
  dự báo + trong README.
- Gói free dành cho dùng phi thương mại, có giới hạn lượt gọi mỗi ngày. App hỏi **30 phút / lần**
  (chỉ khi tính năng bật) nên dư sức. Nếu sau này thương mại hoá thì xem lại gói trả phí.
- Gọi HTTP từ **Rust** (`reqwest` đã có trong `Cargo.toml`), không gọi từ WebView: một chỗ cache,
  một chỗ xử lý lỗi, các cửa sổ chỉ nhận kết quả.

### 13.3 Nguyên tắc (chốt trước khi làm)

1. **Mặc định TẮT**, giống Bunny Lounge. Bật trong Cài đặt → *Thời tiết* hoặc tray.
2. **Riêng tư:** **không tự dò vị trí theo IP / GPS.** Người dùng tự gõ tên thành phố, chọn từ
   danh sách gợi ý; chỉ lưu tên + toạ độ trong `settings.json` trên máy. Thứ duy nhất gửi đi là
   toạ độ thành phố tới Open-Meteo. Như mọi dữ liệu người dùng: không đưa thành phố thật vào repo /
   test / ví dụ (test dùng toạ độ giả).
3. **Không chặn máy:** lớp phủ luôn xuyên chuột, không nhận focus, không hiện trên taskbar. Luôn
   có **lối thoát khẩn**: phím tắt toàn cục bật / tắt hiệu ứng + mục tray.
4. **Nhẹ:** giới hạn số hạt, ~30 khung hình/giây, **tự dừng** khi có app toàn màn hình
   (`awareness.rs` đã có), khoá máy / rời máy lâu, chạy pin (tuỳ chọn), cửa sổ phủ bị ẩn.
5. **Không cần mạng vẫn chạy:** chế độ chọn tay và theo mùa không gọi mạng. Mất mạng ở chế độ
   thời tiết thật → giữ cache tối đa 3 giờ, quá hạn thì tắt hiệu ứng và thẻ ghi "chưa cập nhật
   được", không báo lỗi ồn ào.
6. **An toàn ánh sáng:** sấm chớp có công tắc riêng, **mặc định tắt**; khi bật thì tối đa một lần
   chớp mỗi 8 giây, độ sáng thấp, không nhấp nháy liên tục. Tôn trọng `prefers-reduced-motion`
   (giảm hạt, bỏ chớp).
7. **Logic quyết định là hàm thuần có test:** mã WMO → loại hiệu ứng + cường độ, hiệu ứng theo
   mùa / giờ, khi nào hỏi lại API, khi nào pet được nói câu thời tiết, tham số hạt theo cường độ.

### 13.4 Ba chế độ

| Chế độ | Nguồn | Mạng |
|---|---|---|
| **Chọn tay** | Người dùng chọn: mưa / tuyết / gió / hoa anh đào / sương / nắng / sao / tắt | Không |
| **Theo mùa & giờ** | Tháng + giờ địa phương: xuân hoa anh đào, hè nắng, thu lá bay, đông tuyết; đêm có sao | Không |
| **Thời tiết thật** | Open-Meteo theo thành phố đã chọn, hỏi lại mỗi 30 phút | Có |

Đổi mã WMO (rút gọn): 0–1 quang (đêm: sao) · 2–3 mây · 45, 48 sương mù · 51–57 mưa phùn (mưa nhẹ)
· 61–67, 80–82 mưa (nhẹ / vừa / to theo mã) · 71–77, 85–86 tuyết · 95–99 dông (mưa to + chớp nếu
bật). Gió ≥ 30 km/h: thêm lá bay, mưa / tuyết rơi xiên.

### 13.5 Kiến trúc

```
src-tauri/src/
  weather.rs      (mới, thuần + test) mã WMO → WeatherKind + Intensity; chế độ mùa/giờ;
                  parse JSON Open-Meteo → Forecast; cache + khi nào hỏi lại; khi nào pet được nói
  weather_net.rs  (mới) gọi Open-Meteo bằng reqwest (timeout 10 s), vòng nền 30 phút, geocoding
  power.rs        (mới, nhỏ) đang cắm sạc hay chạy pin (GetSystemPowerStatus)
  windows.rs      cửa sổ phủ "fx-<n>" mỗi màn hình + cửa sổ thẻ dự báo "weather"
  pins.rs         thêm widget ghim thời tiết "pin-weather" (dùng chung cách tạo / kéo / nhớ vị trí
                  với tờ note task; khớp sẵn glob "pin-*" trong capabilities)
  lines.rs        câu thời tiết vi/ja/en (biến xưng hô như mọi câu khác)
  companion.rs    nối WeatherKind vào trọng tài lời nói + nét mặt pet
app/
  fx.html + js/fx.js            canvas hạt, nhận "fx-set {kind, intensity, wind, lightning}"
  js/fx-core.js (+ test)        tham số hạt thuần: số hạt, tốc độ, góc rơi theo gió, chu kỳ chớp
  weather.html + js/weather.js  thẻ dự báo
  weather-pin.html + js/weather-pin.js  widget ghim thời tiết
```

**Cửa sổ phủ (`fx-<n>`):**
- **Mỗi màn hình một cửa sổ** (không trải qua cả màn hình ảo: hai màn khác DPI sẽ lệch toạ độ).
  Theo dõi cắm / rút màn phụ để dựng lại, không để cửa sổ mồ côi.
- Trong suốt, không viền, không bóng, `always_on_top`, `skip_taskbar`, không focus được,
  **`set_ignore_cursor_events(true)`** ngay khi tạo và **kiểm lại tường minh** sau khi hiện (API
  thất bại im lặng → không đặt được thì không hiện lớp phủ, log lý do, báo trong Cài đặt).
- Phủ cả màn hình (kể cả taskbar); "mặt đất" cho tuyết đọng / mưa bắn tóe lấy theo work area.
- **Thứ tự lớp:** pet, menu tròn, bảng Cài đặt / Công việc / game phải nằm **trên** lớp phủ. Trên
  Windows các cửa sổ topmost xếp theo lần kích hoạt cuối → sau khi hiện lớp phủ thì nâng lại pet và
  các bảng đang mở. **Đây là spike đầu tiên của Phase 14**, làm trước khi viết hiệu ứng.
- Canvas 2D, `requestAnimationFrame` khoá ~30 fps; ẩn cửa sổ là dừng hẳn vòng vẽ.

**Hiệu ứng (`fx.js`):**
- Mưa: vệt mảnh xiên theo gió, bắn tóe nhỏ ở mặt đất; mưa to thêm một lớp mưa xa mờ hơn.
- Tuyết: bông to nhỏ lắc lư, đọng thành dải mỏng ở mặt đất rồi tan dần (giới hạn chiều cao).
- Thu / gió: lá bay ngang có xoay. Xuân: cánh hoa anh đào.
- Sương mù: vài lớp gradient trôi chậm, độ mờ thấp.
- Nắng: tia sáng nhẹ ở một góc. Đêm quang: vài ngôi sao lấp lánh ở mép trên.
- Dông: mưa to + chớp (nếu bật) + tiếng sấm nhỏ (theo công tắc âm thanh).
- Cường độ Nhẹ / Vừa / Dày nhân số hạt (ví dụ mưa 80 / 160 / 280 hạt trên màn 1080p).

### 13.6 Pet phản ứng theo thời tiết

- Kind mới `Weather` trong trọng tài (ưu tiên thấp, dưới nhắc hạn chót / sức khoẻ), tuân
  `quiet_gap_min`, Đừng làm phiền, toàn màn hình, phiên Focus như mọi câu tự nói.
- Nói khi **thời tiết đổi loại** (quang → mưa, mưa → tạnh), tối đa một câu mỗi 2 giờ cho cùng
  loại. Chế độ chọn tay: một câu ngay khi người dùng bật hiệu ứng.
- **Bản tin buổi sáng** (chế độ thời tiết thật): gộp vào câu chào đầu ngày đã có — "Hôm nay
  {min}–{max}°, chiều mưa {p}%, {you} nhớ mang ô nha~". Một lần mỗi ngày.
- Nét mặt: mưa → `sad` ngắn, tuyết → `surprised`, nắng đẹp → `happy`.
- Không cần API key: câu mẫu `lines.rs` vi/ja/en (test kiểm đủ ngôn ngữ như các nhóm khác). Có key
  + bật `llm_lines` thì LLM viết lại cho tự nhiên.
- Để sau: pet cầm ô / mặc áo ấm (cần thêm motion / parts trong model Live2D).

### 13.7 Thẻ dự báo (`weather.html`)

- Mở từ menu tròn 💞 Đồng hành → ☁️ Thời tiết và từ tray. Cửa sổ nhỏ cùng phong cách các cửa sổ
  game (vẽ khổ lớn rồi `zoom`).
- Nội dung (bám theo thẻ Widgets): tên thành phố + giờ địa phương, "cập nhật … phút trước",
  °F / °C, icon + nhiệt độ hiện tại + mô tả + cao / thấp, dải 5–7 ngày (icon + cao / thấp), biểu
  đồ nhiệt độ 24 giờ tới với khả năng mưa (%) dưới mỗi mốc, dòng ghi công Open-Meteo.
- Phần riêng của app: Miu nhỏ ở góc nói một câu theo thời tiết; nút "Bật hiệu ứng như ngoài trời"
  nếu hiệu ứng đang tắt.
- Chưa chọn thành phố → thẻ hiện ô tìm thành phố (gợi ý từ geocoding, chọn một là lưu).
- Biểu đồ vẽ bằng SVG tự viết, không thêm thư viện biểu đồ.

### 13.7b Ghim thời tiết lên desktop (`pin-weather`)

Làm theo đúng cách ghim task (12.4c) để người dùng thấy quen và tái dùng code `pins.rs`:
- **Ghim từ đâu:** nút 📌 trên thẻ dự báo, mục tray "📌 Ghim thời tiết", và menu chuột phải của
  widget để gỡ. Chưa chọn thành phố thì nút ghim mờ, kèm gợi ý "Chọn thành phố trước nha~".
- **Cửa sổ:** trong suốt, không viền, ẩn khỏi taskbar + Alt+Tab (`WS_EX_TOOLWINDOW`), **không
  luôn-nổi theo mặc định** (nằm như widget, cửa sổ khác che được); nút 📍 bật luôn-nổi. Kéo ở bất
  cứ đâu; vị trí lưu sau khi đứng yên 400 ms. Mở app thì widget hiện lại đúng chỗ; màn hình phụ đã
  rút thì về màn hình chính.
- ~~Đầu ghim là mặt nhân vật~~ — đổi theo người dùng (2026-10-16): không có đầu ghim, Miu
  (`media/game/rps-wink.png`, cùng hình trên thẻ dự báo) đứng ở góc phải hàng nhiệt độ.
- **Hai cỡ** (đổi bằng nhấp vào góc widget):
  - *Nhỏ:* icon + nhiệt độ hiện tại + cao / thấp + khả năng mưa giờ tới.
  - *Lớn:* thêm tên thành phố, "cập nhật … phút trước", 3 mốc giờ tới hoặc 3 ngày tới.
- **Bấm đúp** mở thẻ dự báo đầy đủ. ✕ gỡ ghim.
- **Cập nhật:** Rust `emit_to("pin-weather", "weather-data", …)` mỗi lần có dữ liệu mới; widget
  không tự gọi mạng. Mất mạng → hiện số liệu cũ, mờ đi, kèm "chưa cập nhật được".
- Một widget thời tiết (một thành phố), **không tính** vào giới hạn 8 tờ note task.
- Màu nền đổi nhẹ theo thời tiết (nắng ấm, mưa xanh xám, đêm tím) nhưng vẫn cùng phong cách hồng
  của app; chữ đủ tương phản trên nền desktop sáng lẫn tối.
- **Vòng hỏi Open-Meteo chạy khi:** chế độ `live`, **hoặc** widget đang ghim, **hoặc** thẻ dự báo
  đang mở. Nghĩa là ghim widget không bắt buộc bật hiệu ứng toàn màn hình.
- Giới hạn như tờ note task: Win+D (Show desktop) che cả widget.
- Lưu ý khi code: nhãn `pin-weather` khớp glob `pin-*` (capability dùng chung được), còn
  `pins::id_from_label` chỉ nhận id toàn chữ số nên không nhầm nó là task (thêm test cho
  `"pin-weather"`).

### 13.8 Settings mới (nhóm ☁️ Thời tiết)

| Trường (`Settings`) | Giá trị | Mặc định |
|---|---|---|
| `weather_mode` | `off` / `manual` / `season` / `live` | `off` |
| `weather_manual` | `rain` / `snow` / `wind` / `sakura` / `fog` / `sun` / `stars` | `rain` |
| `weather_intensity` | `light` / `medium` / `heavy` | `medium` |
| `weather_city`, `weather_lat`, `weather_lon` | tên + toạ độ người dùng chọn | rỗng |
| `weather_units` | `c` / `f` | `c` |
| `weather_lightning` | sấm chớp | **tắt** |
| `weather_pause_battery` | dừng hiệu ứng khi chạy pin | bật |
| `weather_talk` | pet nói câu thời tiết + bản tin sáng | bật |
| `weather_pin`, `weather_pin_pos`, `weather_pin_top`, `weather_pin_size` | widget ghim: đang ghim, vị trí, luôn-nổi, cỡ `small` / `large` | tắt / rỗng / tắt / `small` |
| `weather_shortcut` | phím tắt bật / tắt nhanh hiệu ứng | `Ctrl+Alt+W` (đăng ký thất bại / trùng thì báo trong Cài đặt) |

Tất cả `#[serde(default = …)]`. Nhãn mới có đủ vi / ja / en.

### 13.9 Các phase

| Phase | Nội dung | Ước lượng |
|---|---|---|
| **14 — Lớp phủ + hiệu ứng chọn tay** | Spike thứ tự lớp + xuyên chuột trên 1 và 2 màn hình; cửa sổ `fx-<n>`; `fx.js` mưa / tuyết / gió / hoa; cường độ; tự dừng khi toàn màn hình / khoá máy / rời máy / chạy pin; phím tắt + tray; nhóm Cài đặt *Thời tiết* (tắt / chọn tay) | ~2 ngày |
| **15 — Pet phản ứng + theo mùa** | `weather.rs` phần mùa / giờ (thuần + test); sương / nắng / sao; Kind `Weather` trong trọng tài; câu `lines.rs` 3 thứ tiếng; nét mặt | ~1 ngày |
| **16 — Thời tiết thật + thẻ dự báo + ghim** | `weather_net.rs` + geocoding; parse + cache + đổi mã WMO (thuần + test); chế độ `live` + dông; bản tin sáng; cửa sổ riêng `weather.html` (dự báo ngày, biểu đồ giờ, °C / °F, ghi công); widget ghim `pin-weather` (13.7b) | ~3 ngày |

**Phase 14 — đã code (2026-10-16, chưa phát hành):**
- `src-tauri/src/fx.rs`: phần thuần có test (`pause_reason`, `overlay_rect` thấp hơn màn 1px,
  `ground` theo vùng làm việc, `holes` theo từng màn + DPI, `wants_hole`, làm sạch giá trị cài
  đặt) + vòng nền 500 ms: dựng / gỡ `fx-<n>` theo danh sách màn hình, kiểm cờ
  `WS_EX_TRANSPARENT` sau `set_ignore_cursor_events` (không có thì không hiện, báo trong Cài
  đặt, thôi thử lại tới lần đổi cài đặt kế tiếp), hiện bằng `SW_SHOWNOACTIVATE`, nâng pet lên trên
  lớp phủ bằng `SetWindowPos(HWND_TOPMOST)` mỗi nhịp, dừng theo toàn màn hình / rời máy / pin
  (`GetSystemPowerStatus`, feature `Win32_System_Power`).
- Phím tắt `weather_shortcut` (mặc định Ctrl+Alt+W) đăng ký lại sau mỗi lần `unregister_all` của
  phím chụp chữ; tray "🌦 Bật / Tắt hiệu ứng thời tiết"; menu tròn 💞 → 🌦.
- `app/fx.html` + `js/fx.js` (canvas, ~30 fps, dừng hẳn khi không active, khoét lỗ bằng
  `clearRect`), `js/fx-core.js` + test (số hạt theo diện tích / cường độ có trần, sinh hạt, bước
  rơi, tuyết đọng, lỗ). Mưa bắn tóe + tuyết đọng ở mép trên taskbar.
- Cài đặt: `weather_mode` (`off` / `manual`), `weather_manual`, `weather_intensity`,
  `weather_pause_battery`, `weather_shortcut`; nhóm 🌦 Thời tiết áp dụng ngay khi đổi.
- **Chưa kiểm trên máy thật:** thứ tự lớp (pet / menu tròn / bảng có thật sự trên lớp phủ),
  xuyên chuột, hai màn hình khác DPI, mức CPU / GPU. Nếu menu tròn hoặc bông hoa (topmost, hiện
  sau lớp phủ) bị lớp phủ đè thì chúng vẫn được khoét lỗ nên không bị mưa vẽ lên.

**Phase 15 — đã code (2026-10-16, chưa phát hành):**
- `src-tauri/src/weather.rs` (thuần + test): `KINDS` (7 loại, đồng bộ `FxCore.KINDS`),
  `season_kind(tháng, giờ)` (xuân hoa anh đào, hè nắng, thu lá, đông tuyết cả đêm, đêm 19:00–6:00
  có sao), `expression` (chỉ nét có trong `expression.js`, không có "sad" nên mưa dùng `shy`),
  `Talk::observe` (nói khi đổi loại hoặc vừa bật; cùng loại cách ≥ 2 giờ; lần quan sát đầu sau
  khi mở app chỉ ghi nhận, không nói).
- `fx.rs`: `Mode::Season`, `current_kind()` cho trọng tài, phím tắt / tray bật lại đúng chế độ
  trước lúc tắt (`weather_last_mode`).
- Trọng tài: Kind `Weather` (dưới `SysWarn`, trên `Chatter`), ttl 10 phút, câu
  `Key::Weather*` 3 thứ tiếng × 3 biến thể; công tắc `weather_talk`.
- `fx-core.js` / `fx.js`: sương mù (mảng gradient trôi ngang), nắng (quầng sáng + 7 tia ở góc
  trên phải), sao (lấp lánh ở nửa trên màn hình).
- Cài đặt: ô chế độ Tắt / Chọn hiệu ứng / Theo mùa & giờ; ô hiệu ứng chỉ bật khi chọn tay.
- **Chưa làm (để Phase 16):** dông + chớp (cần thời tiết thật), bản tin buổi sáng.

**Phase 16 — đã code (2026-10-16, chưa phát hành):**
- `weather.rs` thêm phần thuần có test: `wmo_effect` (mã WMO → loại / cường độ / dông; trời nhiều
  mây không vẽ; gió ≥ 30 km/h mà trời khô thì lá bay), `parse_forecast` / `parse_places` (bỏ giờ /
  ngày thiếu số, từ chối toạ độ sai), `forecast_url` / `geocode_url` / `url_encode`,
  `fetch_due` (30 phút; lỗi thì 5 phút sau thử lại), `is_stale` (> 3 giờ), `brief_due`,
  `brief_rainy`, `fmt_temp`. Đã thử URL thật với toạ độ giả: đúng cấu trúc JSON.
- `weather_net.rs`: cache `weather.json` trong thư mục cấu hình; vòng nền 2 giây chỉ gọi mạng khi
  có thành phố VÀ (chế độ live hoặc widget đang ghim hoặc thẻ dự báo đang mở); `live_effect` cho
  fx.rs (dữ liệu quá cũ → None, tắt hiệu ứng); đổi thành phố thì bỏ cache cũ ngay; `take_brief`
  cho trọng tài; widget ghim `pin-weather` (dựng / vị trí / luôn nổi / cỡ / Alt+F4 = gỡ ghim).
- `fx.rs`: `Mode::Live`, `Show { kind, intensity, lightning, thunder }`; cường độ live theo trời
  thật; chớp chỉ khi dông VÀ bật `weather_lightning`. `fx.js`: chớp nhẹ (đỉnh 0.18, tắt dần
  0.35 s, cách ≥ 8 s, bỏ khi reduced-motion).
- Trọng tài: câu "dông" (`storm`), bản tin sáng `WeatherBrief` / `WeatherBriefRain` (biến
  {min} {max} {rain}, ttl 30 phút, một lần / ngày 6–11 giờ, chỉ khi dữ liệu còn mới).
- Thẻ dự báo `weather.html` + `js/weather.js` (cửa sổ dựng sẵn "weather", 475×396), chữ / icon /
  biểu đồ thuần trong `js/weather-core.js` + test. Widget `weather-pin.html` + `js/weather-pin.js`.
- Mở thẻ: tray "☁️ Dự báo thời tiết", menu tròn 💞 → ☁️, nút trong Cài đặt. Cài đặt thêm chế độ
  "Theo thời tiết thật", công tắc chớp; mỗi chế độ có một dòng giải thích ngắn.
- Sửa sau khi người dùng thử (2026-10-16): các lệnh thời tiết đụng cửa sổ chuyển sang async (lệnh
  đồng bộ dựng / gỡ widget làm treo WebView2); kéo thẻ ở bất cứ đâu bằng JS `startDragging`; nút
  × ẩn bằng lệnh Rust `weather_close`; widget mới hiện ngay cạnh thẻ (`weather_net::beside`);
  widget bỏ đầu ghim, có Miu ở góc; ô tìm thành phố nằm ngay trong thẻ (không phủ cả thẻ); cô cáo
  steampunk `media/side/weather-girl.png` bám mép trái thẻ (sidegirl `side_weather`, theo công
  tắc Bunny Lounge); menu tròn: nhóm ☁️ Thời tiết (Dự báo / Hiệu ứng / Ghim) thay ô 🔕, 🔕 vào
  nhóm 💞 — vòng vẫn 8 ô nên ⚙ vẫn ở đáy. Lệnh `weather:pin` từ pet chạy ở luồng riêng.
- **Chưa làm / giới hạn:** tiếng sấm (chưa có file âm thanh); mưa / tuyết xiên theo gió (chỉ có lá
  bay khi gió mạnh); Win+D che cả widget như tờ note task.

### 13.10 Rủi ro

| Rủi ro | Cách giảm |
|---|---|
| Lớp phủ trong suốt toàn màn hình tốn GPU / CPU (Windows phải ghép hình liên tục) | Giới hạn hạt + 30 fps; dừng hẳn vòng vẽ khi ẩn; tự dừng theo pin / toàn màn hình / rời máy; đo trong Task Manager ở 3 mức cường độ trước khi phát hành |
| Xuyên chuột hỏng → cả màn hình "đơ" | Kiểm tường minh sau khi đặt; không đặt được thì không hiện; phím tắt toàn cục + tray để tắt ngay |
| Lớp phủ đè lên pet / bảng của app | Spike ở đầu Phase 14; nâng lại cửa sổ của app sau khi hiện lớp phủ |
| Nhiều màn hình, DPI khác nhau, cắm / rút màn | Mỗi màn một cửa sổ; dựng lại khi danh sách màn hình đổi |
| Không phủ được game chạy fullscreen độc quyền | Chấp nhận: lúc đó vốn phải tắt hiệu ứng |
| Sấm chớp gây khó chịu | Mặc định tắt, giới hạn tần suất + độ sáng, tôn trọng reduced-motion |
| Open-Meteo đổi API / giới hạn lượt | Gói lời gọi trong `weather_net.rs`; cache; lỗi thì tắt êm chế độ `live`, các chế độ khác vẫn chạy |

### 13.11 Kiểm thử bằng tay

- Bật mưa mức Dày: click, kéo cửa sổ, gõ phím, cuộn ở app bên dưới đều bình thường; pet, menu tròn,
  bảng Cài đặt vẫn nằm **trên** lớp mưa và bấm được.
- Hai màn hình khác DPI: phủ đúng cả hai, không lệch, không hở; rút màn phụ → không còn cửa sổ
  phủ mồ côi.
- Video / trình chiếu toàn màn hình → hiệu ứng dừng, thoát ra thì chạy lại. Rút sạc (khi bật dừng
  theo pin) → dừng.
- Phím tắt bật / tắt hiệu ứng chạy cả khi app khác đang focus.
- Chế độ `live`: chọn thành phố → thẻ dự báo khớp số liệu Open-Meteo; ngắt mạng → thẻ ghi chưa cập
  nhật được, không báo lỗi liên tục; có mạng lại → tự cập nhật.
- Ghim thời tiết: widget hiện đúng số liệu như thẻ dự báo; kéo đi, thoát app, mở lại → đúng chỗ
  cũ; rút màn phụ → widget về màn chính; 📍 bật luôn-nổi hoạt động; đổi cỡ nhỏ / lớn được lưu; ghim
  khi chế độ hiệu ứng đang tắt vẫn tự cập nhật mỗi 30 phút; gỡ ghim + đóng thẻ dự báo + chế độ khác
  `live` → không còn gọi mạng.
- Thời tiết đổi (giả lập bằng dữ liệu test) → pet nói đúng một câu, không lặp trong 2 giờ; bản
  tin sáng một lần mỗi ngày; Đừng làm phiền / Focus → pet im.

### 13.12 Câu hỏi cần chốt trước khi code

1. ~~Phase 14 làm hiệu ứng nào trước?~~ **Đã chốt:** mưa, tuyết, hoa anh đào, lá bay; sương / nắng /
   sao ở Phase 15, dông ở Phase 16.
2. ~~Phím tắt khẩn?~~ **Đã chốt:** `Ctrl+Alt+W` (đổi được trong Cài đặt).
3. ~~Thẻ dự báo: cửa sổ riêng hay tab trong bảng Công việc?~~ **Đã chốt (2026-10-16): cửa sổ
   riêng, kèm ghim thời tiết lên desktop** (13.7b).
4. ~~Chia bản phát hành?~~ **Đã chốt:** gộp cả ba phase vào **v0.8.0**.

---

## 14. 🍬 Kẹo · Bộ sưu tập · Gacha (Phase 17–19)

> Kế hoạch duyệt ngày 2026-10-17. **Phase 17 đã code (2026-10-18), phát hành ở v0.9.2**, kèm 2 món đầu của Phase 18 (bộ nhân vật ❄️ Xứ Tuyết, 🐱 Neko Lounge (kèm giao diện Cài đặt Gothic Lolita) và 🦊 Hồ ly tách từ Bunny Lounge, bộ ❄️ Miu tuyết, bộ 🦇 Miu Gothic). **Phase 19 (gacha) đã code (2026-10-19), phát hành ở v0.9.3**, cùng bảng giá v2 (mục 14.2) và các món chỉ-code (skin, hiệu ứng, Bong bóng thoại, Bông hoa). Thêm bộ Miu mới: xem hướng dẫn đầu file `src-tauri/src/miu_sets.rs`.

### 14.1 Mục tiêu & nguyên tắc

App đã có vòng lặp thưởng: **điểm thân thiết** (`bond.rs`) cộng khi có mặt, xong việc, xong phiên
Tập trung, chat, vuốt đầu, thắng game, đặt tên; có trần mỗi ngày; lên cấp 50/200/500/1000. Nhưng
điểm này **không tiêu được**. Đồng thời đồ trang trí đã có (Bunny Lounge, 9 biểu cảm Miu, 3 widget
cùng màu tím) mà **chưa chọn được**: ảnh nhân vật bám mép nằm cứng trong `sidegirl::SPECS`, màu
widget nằm cứng trong CSS.

Mục tiêu: lớp "làm việc → được thưởng → mở đồ mới" đặt lên trên những gì đã có. Ba nguyên tắc:

1. **Chỉ mở khoá đồ trang trí.** Lịch, đồng hồ, nhắc hạn, dịch… luôn miễn phí. Gacha chỉ vui khi
   thứ quay ra là thứ *thích có*, không phải thứ *cần có*.
2. **Kẹo đi song song điểm thân thiết**, cùng nguồn, cùng trần mỗi ngày. Không có nguồn kẹo mới
   tạo động cơ cày.
3. **Không bao giờ bán bằng tiền thật.** Gacha trả tiền vướng luật nhiều nước (Bỉ, Hà Lan cấm loot
   box; Nhật cấm kompu gacha). Miễn phí hoàn toàn thì không vướng.

Thứ tự: **Phase 17** kẹo + bộ sưu tập (đổi thẳng) + hạ tầng chọn bộ → **Phase 18** nội dung (ảnh
mới) → **Phase 19** gacha. Gacha đặt cuối vì chỉ vui khi có ≥ 15–20 món.

### 14.2 Kinh tế kẹo

**Nguồn.** `companion::bond_award` hiện gọi `bond::award` rồi vứt số điểm thực cộng. Sửa để lấy
`gain` và cộng kẹo `gain × candy_mult(ev)` (bảng hệ số, mặc định ×1). Trần kế thừa từ bond. Chỉ
đụng file khi `gain > 0` (sự kiện Có mặt bắn mỗi 30 giây).

| `bond::Event` | Điểm/lần · trần/ngày | Kẹo tối đa/ngày |
|---|---|---|
| Present | 5 · 5 | 5 |
| TaskDone | 2 · 10 | 10 |
| FocusDone | 3 · 9 | 9 |
| Chat | 1 · 5 | 5 |
| Headpat | 1 · 3 | 3 |
| Game (thắng) | 1 · 3 | 3 |
| Named (một lần) | 10 · 10 | 10 |
| **Tổng ngày thường** | | **35** (thực tế 15–25) |

Thưởng thêm chỉ bằng kẹo: mỗi **cột mốc** (`bond::Milestone`) **+20 🍬**, móc ở
`companion::milestone_line`. Không thưởng chuỗi ngày riêng (tránh áp lực mở app mỗi ngày).

**Giá** (người dùng ~20 🍬/ngày): Thường **60** (~3 ngày, skin) · Hiếm **150** (~1 tuần, hiệu ứng,
bộ mặt Miu, bộ câu) · Sử thi **300** (~2 tuần, bộ nhân vật 5 ảnh). 20 món đầu ≈ 3000 🍬 ≈ 5 tháng.
Test chặn giá vô lý: `price ≤ 30 × max_daily_candy()`.

**Bảng giá v2 (v0.9.3, khi thêm gacha):** mọi con số trên **×10**: hệ số kẹo ×10 (tối đa 350/ngày),
cột mốc **+200**, giá **600 / 1500 / 3000**. Nhịp mở đồ khi đổi thẳng giữ nguyên; gacha 100 🍬/lượt
thành đường rẻ. File cũ có `econ = 0` → `collection::migrate` nhân kẹo (cùng `earned_total`,
`spent_total`) ×10 đúng một lần lúc đọc, để kẹo đang có giữ nguyên sức mua.

**Không làm:** bán kẹo, quảng cáo, nhiệm vụ "mở app N lần", trừ kẹo khi bỏ bê, khoá chức năng.

### 14.3 Danh mục món (catalog tĩnh trong `collection.rs`)

Mỗi món: `id`, `cat` (Skin · SideSet · MiuSet · Effect · LinePack), `rarity` (Common · Rare ·
Epic), `price`, tên `[vi, ja, en]`, `asset`. Test: id không trùng; mỗi nhóm Skin/SideSet/MiuSet có
**đúng một** món giá 0; giá khớp hạng; mọi skin có khối `[data-skin="…"]` trong `app/skins.css`;
mọi bộ Miu có đủ 9 file.

**Phase 17 — không cần ảnh mới (7 món mua được + 3 mặc định):**

| id | Nhóm | Hạng · giá | Ghi chú |
|---|---|---|---|
| `skin.lavender` | Skin | mặc định | tím hiện tại |
| `skin.sakura` · `skin.night` · `skin.mint` · `skin.sunset` · `skin.ocean` | Skin | Thường 60 | hồng đào · chàm/tím than · bạc hà · hoàng hôn · biển |
| `fx.fireworks` | Effect | Hiếm 150 | pháo hoa khi xong hết việc trong ngày (`Reward::AllDone`) |
| `fx.confetti` | Effect | Hiếm 150 | pháo giấy khi xong phiên Tập trung |
| `side.bunny` | SideSet | mặc định | Bunny Lounge, 5 ảnh đang có |
| `miu.classic` | MiuSet | mặc định | 9 biểu cảm đang có (`media/game/`) |

Skin áp cho **cả 3 widget** một lúc. Hiệu ứng mở rồi bật/tắt được từng cái.

**Phase 18 — cần ảnh / nội dung:** `side.<tên>` (Sử thi 300, 5 ảnh; gợi ý Neko Café ☕, Fox Shrine
⛩️, Winter Lodge ❄️, Beach Day 🏖️; bộ thiếu ảnh bảng nào thì bảng đó dùng tạm ảnh Bunny) ·
`miu.<tên>` (Hiếm 150, 9 ảnh; gợi ý áo dài, yukata, pyjama) · `lines.praise` (Hiếm 150, +3 biến
thể vi/ja/en cho `TaskDone`/`FocusDone`/`DailyGreeting`, cần cờ cho `lines::line` nên để Phase 18).
Gacha cần ≥ 15 món: tối thiểu 2 bộ nhân vật + 2 bộ mặt + 1 bộ câu, thiếu thì thêm skin.

**Dung lượng:** `media/side` 2,7 MB, `media/game` 4,3 MB hiện tại. Mỗi bộ nhân vật ≈ 2,5–3 MB; bộ
mặt Miu ≈ 1,5 MB (300px) / 4,5 MB (520px). **Trần đóng gói: 2 bộ nhân vật + 2 bộ mặt** (≈ +8 MB);
vượt thì tải khi mở khoá (GitHub Release assets + checksum), chỉ làm khi cần.

### 14.4 Khuôn ảnh (Phase 18, người dùng tự tạo)

**Bộ nhân vật bám mép** — 5 ảnh, `media/side/<set-id>/{settings,tasks,popup,weather,arcade}.png`:
- **1024 × 1536** PNG, nền trong suốt, không bóng đổ xuống sàn; ≤ 650 KB/ảnh.
- Từ hông trở lên hoặc toàn thân; **đỉnh đầu ở 8–15% chiều cao** (y ≈ 120–230); chân/vạt áo chạm đáy.
- **Một tay vươn hẳn sang một bên** như tựa mép bảng; ghi rõ từng ảnh tay vươn trái hay phải →
  `hand_right`. Thân nằm trong **35–65% chiều ngang**; mép bảng cắt ở ~60% (`edge_frac`).
- Anime pastel, viền mềm, cùng tông bộ hiện có; mỗi bảng một nhân vật/trang phục cùng chủ đề.
- Ảnh tạo riêng cho app; repo có thể public nên **không** dùng nhân vật từ game/anime.
- Prompt gợi ý: *anime girl, pastel soft shading, [theme outfit], upper body, leaning to the right
  with one arm stretched out resting on an invisible ledge, looking at viewer, smiling, transparent
  background, no ground shadow, full character visible, 2:3 portrait*.
- Có ảnh rồi: chạy script đo cột pixel đặc để tính `edge_frac` thật, chỉnh lại bằng ảnh chụp.

**Bộ mặt Miu mini** — 9 ảnh, `media/miu/<set-id>/rps-<face>.png`:
- Cao **520 px** (game hiện tới ~360 px; màn 150% cần ~540), rộng 440–620, PNG trong suốt, ≤ 600 KB.
- Chibi từ ngực trở lên, mặt ≈ 45% chiều cao. Cùng trang phục, tóc, phụ kiện cả 9 ảnh.
- Đúng 9 tên: `wink` nháy mắt · `cheer` reo · `think` chống cằm · `draw` bối rối · `pout` phụng
  phịu · `sleepy` ngáp · `surprised` giật mình · `shy` ngại · `fight` nắm tay cố lên.
- Một sheet 3×3 nền trong suốt cũng được, cắt tự động như lần cắt 4 biểu cảm.

### 14.5 Kiến trúc

**Lưu trữ: `collection.json` riêng, KHÔNG nằm trong Settings.** `commands::settings_set` chép lại
các trường "không có trên form" từ bản cũ; thêm trường mà quên là mất đồ đã mở. File riêng theo đúng
khuôn `store::update_bond`: `COLLECTION_LOCK`, hỏng → mặc định, không đổi thì không ghi (`PartialEq`).

```rust
pub struct Collection {          // mọi trường #[serde(default)]
    pub candy: u32, pub earned_total: u32, pub spent_total: u32,
    pub owned: Vec<String>,      // id đã mua; món giá 0 KHÔNG lưu
    pub skin: String,            // default "skin.lavender"
    pub side_set: String,        // default "side.bunny"
    pub miu_set: String,         // default "miu.classic"
    pub effects_on: Vec<String>,
    pub pity: u32, pub epic_pity: u32, pub pulls: u32,   // Phase 19 (gacha.rs)
    pub history: Vec<HistEntry>, pub econ: u32,           // lịch sử quay, phiên bản bảng giá
}
```

Hàm thuần có test: `candy_mult`, `earn`, `item`, `owns`, `can_afford`,
`buy → Result<&Item, BuyError{NotFound|AlreadyOwned|NotEnough{need}}>`,
`select(cat, id) → Result<(), SelectError{NotFound|WrongCategory|NotOwned}>`, `set_effect`,
`effective_skin / effective_miu_dir / effective_side_set` (id lạ hoặc chưa sở hữu → mặc định;
**không bao giờ** đẩy chuỗi từ file JSON thẳng ra webview, chỉ `&'static str` từ catalog),
`max_daily_candy()`. `Settings.side_girls` vẫn là công tắc bật/tắt; *chọn bộ nào* ở `collection.json`.

**Luồng kẹo & lời pet.** `bond_award` → `gain > 0` → `collection::earn_from` →
`collection::changed` (phát `collection-changed` toàn app). Pet **không nói** khi được kẹo. Nói khi
**mở khoá**: `Key::ItemUnlocked` (biến `{item}`, 3 ngôn ngữ, ≥ 2 biến thể), gửi thẳng `showMessage`
vì do người dùng bấm (như `say_now`). `show_bond_card` và `game_info` thêm `"candy"`; `bond.js` thêm
ô 🍬; ô 🎁 trên trang Mini Games hiện "🍬 N".

**Nhân vật bám mép đổi được lúc chạy (`sidegirl.rs`).** Hiện ảnh nạp một lần qua
`initialization_script("window.__SIDE_IMG__ = …")`. Tách `SPECS` thành `HOSTS: [Host{label, host}; 5]`
(cửa sổ) và `SETS: &[Set{id, girls: &[Girl{host, img, edge_frac, hand_right}]}]` (ảnh; `SETS[0]` =
bunny); `SET_IDX: AtomicUsize` như `ENABLED`; `girl_for(host)` lấy từ bộ đang chọn, thiếu thì rơi về
bunny. `sync` phát `side-layout {flip, edge, img}`; `side.html` đổi `img.src` khi khác (trước khi
thêm `.ready`). Test `every_panel_has_one_girl` viết lại: `SETS[0]` đủ 5 host; mọi girl trỏ host có
thật; `edge_frac` ∈ 0..=1; fallback bunny.

**Skin widget: biến CSS dùng chung, trời vẫn hiện.** File mới `app/skins.css` nạp sau style của 3
trang ghim. Màu cứng (`#ff73ab`, `#ffd27a`, `#c9b6d6`, `rgba(255,255,255,.08)`, gradient nền) đổi
thành biến `--w-bg-a/--w-bg-b/--w-ink/--w-ink-soft/--w-accent/--w-gold/--w-chip/--w-line/--w-sky`
khai trên `.card`; `body[data-skin="…"] .card` ghi đè. Widget thời tiết: `.sky-*` **không đặt
`background`** nữa, chỉ đặt `--w-sky` làm lớp tint xếp lên gradient skin
(`background: linear-gradient(var(--w-sky), var(--w-sky)), linear-gradient(160deg, var(--w-bg-a), var(--w-bg-b))`).
Không làm vậy thì `body[data-skin] .card` (0,2,1) luôn thắng `.card.sky-rain` (0,2,0). Rust:
`calendar_pin::view`, `clock_pin::view`, `weather_net::view` thêm `"skin"` và `"miuDir"`; trang đặt
`document.body.dataset.skin` trong `receive()`.

**Bộ mặt Miu.** Ba chỗ chọn ảnh (`calendar-pin.js`, `clock-pin.js`, `weather-pin.js` `setFace`) thành
`${data.miuDir || 'media/game'}/rps-${face}.png`. Tên mặt giữ nguyên nên test hiện có vẫn xanh. Game
(`<img>` tĩnh) ngoài phạm vi Phase 17.

**Hiệu ứng trên pet.** Pet đã có `createSparkle` (ui.js). Thêm `app/media/webview/fx-pet.js`:
`playFx('confetti' | 'fireworks')`, tự xoá, tôn trọng `prefers-reduced-motion`; CSS trong
`companion.css`; `main.js` thêm `case 'fx'`. Rust `collection::fx(app, kind)`: đã mua **và** đang bật
**và** pet đang hiện → `emit_to("main","pet-message",{command:"fx",kind})`. Kích hoạt:
`rewards::react` khi `Reward::AllDone`; `focus_loop` nhánh `FocusDone`. `collection_preview_fx`
(không kiểm sở hữu) cho nút "Xem thử".

**Cửa sổ "🍬 Bộ sưu tập".** `windows.rs`: `COLLECTION_W/H` 726×475 + `html{zoom:.66}` như arcade;
`precreate("collection")`; `open_collection` chép từ `open_arcade`. `capabilities/default.json` thêm
`"collection"`. Lệnh (`commands.rs`, async khi đụng cửa sổ): `collection_get`, `collection_buy{id}`,
`collection_select{category,id}`, `collection_toggle_effect{id,on}`, `collection_preview_fx{kind}`,
`open_collection`, `collection_close`. `collection::changed`: `app.emit("collection-changed")` + áp
dụng ngay (skin/miu → `calendar_pin/clock_pin/weather_net::broadcast`; side_set →
`sidegirl::set_side_set`). Lối vào: menu tròn 💞 `{🍬 Bộ sưu tập, 'show-shop'}` → `shop:show` →
`pet_command` → `windows::open_collection`; ô 🎁 `#tileReward` trên Mini Games (đang trống); nút
trong Cài đặt → 🎨 Diện mạo. Front-end: `app/collection.html` (bảng màu arcade; tab Skin · Nhân vật ·
Miu · Hiệu ứng; đầu trang 🍬 số dư + hôm nay + cách kiếm), `app/js/collection.js`,
`app/js/collection-core.js` thuần (`T` vi/ja/en, `groupByCategory`, `isOwned`, `canAfford`,
`priceLabel`, `rarityClass`, `sortItems`) + test.

### 14.6 Gacha (Phase 19) — `gacha.rs` thuần, `rand` truyền vào

> **Bản đã làm (v0.9.3) khác kế hoạch dưới đây:** 1 lượt **100 🍬**, 10 lượt **1000 🍬** (theo bảng
> giá v2); tỉ lệ **65 / 25 / 10**; trùng **hoàn 10% giá bằng kẹo** (60 / 150 / 300), không có mảnh
> và `craft`; thêm bảo hiểm Sử thi ở lượt **50**; lịch sử 50 lượt (`HistEntry`). Nguồn ngẫu nhiên
> `gacha::rng()` (SplitMix64, không thêm crate). Hoạt cảnh ở `app/js/gacha-fx.js`: máy capsule thỏ
> vẽ SVG; capsule bung theo hạng cao nhất (Thường lóe hồng · Hiếm tia tím + sao · Sử thi chớp trắng,
> tia vàng, confetti, chữ "SỬ THI!"), món trúng bật ra; bấm để bỏ qua; tôn trọng
> prefers-reduced-motion. Miu đứng cạnh máy dùng ảnh tĩnh, chưa đổi biểu cảm theo kết quả.

Kế hoạch gốc:


- 1 lượt **30 🍬** (rẻ hơn đổi thẳng 2–10 lần, đổi lại may rủi). Đổi thẳng vẫn luôn có.
- Tỉ lệ Thường 70 · Hiếm 25 · Sử thi 5; quay trong toàn bộ catalog trừ món giá 0.
- Trùng → **mảnh** 5 / 15 / 30 theo hạng; **100 mảnh = chọn bất kỳ món** (`craft`). Không bao giờ
  nhận trùng vào `owned`.
- Bảo hiểm: **10 lượt** không ra Hiếm+ → lượt kế chắc chắn Hiếm+; `pity` về 0 khi ra Hiếm+.
- Quay 10 lượt trừ `10 × 30` một lần, tất cả hoặc không.
- API: `pull(&mut c, &rules, rand) -> Result<Pull{item, dup, fragments, pity_hit}, BuyError>`,
  `pull_many`, `craft`. Test với `rand` cố định như `games-core.js`: ngưỡng tích luỹ đơn điệu;
  `rand=0.0` luôn ra món đầu nhóm thấp nhất; bảo hiểm nổ đúng lượt 10 rồi reset; trùng → mảnh;
  `NotEnough` không đổi `candy/pity`.
- Hoạt cảnh: máy capsule, Miu cạnh máy `think → surprised → cheer`, trùng → `pout`. Tỉ lệ hiện
  công khai ngay trên máy. Chỉ bật khi catalog ≥ 15 (hằng số có test).

### 14.7 Các phase & thứ tự Phase 17

| Phase | Nội dung | Bản (đề xuất) | Cỡ |
|---|---|---|---|
| **17** | Kẹo, `collection.json`, catalog 7 món + 3 mặc định, cửa sổ Bộ sưu tập (đổi thẳng), hạ tầng chọn bộ nhân vật / bộ mặt, skin 3 widget, 2 hiệu ứng, kẹo trên thẻ 💗, câu "mở khoá" | v0.10.0 | ≈ bản lịch ghim |
| **18** | 2 bộ nhân vật + 2 bộ mặt Miu theo khuôn 14.4, đo `edge_frac`; bộ câu hiếm; (tuỳ) tải bộ khi mở khoá | v0.10.x | phần lớn là làm ảnh |
| **19** | Máy kẹo "Candy Capsule": quay 1 / 10 lượt, mảnh, bảo hiểm, hoạt cảnh | v0.11.0 | nhỏ–vừa |

**Điều kiện hoàn thành** (khi nào một phase được coi là xong):

- **Phase 17:** người dùng kiếm được kẹo, tiêu được, và món đã mua **được áp dụng ổn định** (skin
  đổi màu widget, hiệu ứng chạy đúng lúc); kẹo + đồ đã mua **giữ nguyên qua lần khởi động lại** và
  qua lần Lưu Cài đặt; trần kẹo mỗi ngày đúng bảng 14.2. Chưa cần gacha. Về bộ nhân vật / bộ mặt
  Miu: chỉ có bộ mặc định để chọn, nên điều kiện là **hạ tầng chọn chạy được** (đổi bộ không cần
  khởi động lại), nội dung để Phase 18.
- **Phase 18:** catalog đủ ≥ 15 món; **mọi món mua được và trang bị đúng** (mỗi bộ nhân vật đủ 5
  bảng hoặc rơi về Bunny đúng chỗ, mỗi bộ mặt đủ 9 file, test catalog xanh); dung lượng bộ cài trong
  trần 14.3 hoặc đã có tải khi mở khoá.
- **Phase 19:** tỉ lệ đúng và hiện công khai; **không trừ kẹo sai** (quay 10 lượt là tất cả hoặc
  không); **không nhận trùng** vào `owned`, trùng luôn thành mảnh; bảo hiểm nổ đúng lượt; trạng
  thái `pity`/`fragments` **khôi phục đúng sau khi khởi động lại** và sau lỗi ghi file.

Thứ tự Phase 17 (mỗi bước `cargo test` + `npm test` xanh):

1. `collection.rs` (kiểu, catalog, hàm thuần, test) + `mod collection;` +
   `store::load_collection/update_collection`; `app/skins.css` khung với `[data-skin]` cho mọi skin.
2. Móc kẹo vào `companion::bond_award`; +20 ở `milestone_line`; `"candy"` trong
   `show_bond_card`/`game_info`; `bond.js` ô 🍬; `arcade.js` ô 🎁 hiện kẹo.
3. `lines.rs` `Key::ItemUnlocked` (enum, `ALL`, `vars`, 3 ngôn ngữ).
4. Widget: `skin` + `miuDir` trong 3 `view()`; màu cứng → biến CSS; `sky-*` → `--w-sky`; trang đặt
   `data-skin` và ghép đường dẫn Miu (mặc định → không đổi hình thức).
5. `sidegirl.rs` `HOSTS/SETS/SET_IDX`, `side-layout.img`, `side.html` đổi ảnh, viết lại test.
6. Hiệu ứng: `fx-pet.js`, `companion.css`, `main.js` `case 'fx'`; Rust `collection::fx` + kích hoạt.
7. Cửa sổ + lệnh: `windows.rs`; `capabilities`; 7 lệnh + `invoke_handler`; `pet_command`
   `shop:show`; `collection.html/.js/-core.js(+test)`.
8. Lối vào: menu tròn, ô 🎁 arcade + `listen('collection-changed')`, nút trong Cài đặt.
9. Tài liệu: CHANGELOG, bump version, cập nhật bảng bản phát hành ở mục 12.

**Nơi phải đăng ký thứ mới:** `mod collection;` · `invoke_handler` (+7) · `pet_command "shop:show"` ·
`capabilities/default.json` windows · `windows::precreate` + `open_collection` · `main.js case 'fx'` ·
menu tròn. **`settings_set` không đụng** (thêm chú thích: trạng thái mở khoá cố ý không nằm trong
Settings).

**Bẫy:** `Present` mỗi 30 giây → chặn `gain > 0` trước khi đụng file; mọi chuỗi ra webview qua
`effective_*`; lệnh show/hide cửa sổ phải `async` (WebView2 treo); `app.emit` trên `AppHandle` khi
phát toàn app; `precreate` đọc collection.json **trước** `sidegirl::precreate` để `__SIDE_IMG__` khớp
`SET_IDX`; skin thời tiết phải đổi `sky-*` thành tint; chữ trợ giúp `rewardHelp` trên arcade (giờ có
kẹo) đủ 3 ngôn ngữ.

### 14.8 Rủi ro

| Rủi ro | Giảm bằng |
|---|---|
| Hết đồ sớm, gacha nhàm | Gacha chỉ bật khi catalog ≥ 15 món (test) |
| Bộ cài phình | Trần 2+2 bộ đóng gói; vượt thì tải khi mở khoá |
| Mất đồ đã mở khi lưu Cài đặt | File riêng có khoá, không nằm trong Settings |
| Cảm giác bị "dụ" | Không tiền thật, đổi thẳng luôn có, giá và tỉ lệ công khai |
| Ảnh lệch mép | Đo tự động + chỉnh bằng ảnh chụp như Bunny Lounge |
| Câu thoại thiếu ngôn ngữ | `every_key_has_all_languages` bắt |
| Bộ Miu thiếu ảnh | Test catalog kiểm đủ 9 file theo `CARGO_MANIFEST_DIR` |

### 14.9 Kiểm thử

- `cargo test`: catalog hợp lệ; `earn` theo hệ số và `gain=0`; `buy` → `owned` → `AlreadyOwned`;
  `NotEnough` không đổi gì; `select` từ chối sai nhóm / chưa có; `effective_*` rơi về mặc định với
  dữ liệu rác; sidegirl fallback; (19) phân phối + bảo hiểm với rand cố định.
- `npm test`: `collection-core.js`; test cú pháp bắt trang mới; test "mọi biểu cảm có file" mở rộng
  theo `miuDir`.
- Bằng tay (`npm run dev`): tick xong một việc → thẻ 💗 tăng 🍬; đổi skin → 3 widget đổi màu ngay,
  widget thời tiết lúc mưa vẫn ám xanh; chọn bộ nhân vật → mở Cài đặt thấy nhân vật mới không cần
  khởi động lại; bật pháo hoa → tick việc cuối ngày thấy hiệu ứng; Alt+F4 cửa sổ Bộ sưu tập chỉ ẩn;
  Lưu Cài đặt không làm mất đồ đã mở.

### 14.10 Câu hỏi cần chốt trước khi code

1. Bắt đầu Phase 17 khi nào, và có ra bản ổn định (dùng thật, sửa lỗi) trước không?
2. Chủ đề cho 2 bộ nhân vật đầu tiên của Phase 18 (để làm ảnh theo khuôn 14.4).
3. Có làm "tải bộ khi mở khoá" ở Phase 18 không, hay chấp nhận bộ cài nặng thêm ≈ 8 MB?

---

## 15. Roadmap sau v0.9.3 (Phase 20+)

Lập 2026-10-19. Phase 0–19 đã phát hành tới v0.9.3. Mục này gom các ý "Chưa làm" / "Còn hạn chế"
rải rác ở mục 11–14 cùng các điểm yếu kỹ thuật tìm được khi rà code. Mỗi đợt có plan chi tiết riêng
khi bắt đầu làm; số version là đề xuất, đánh theo patch.

**Thứ tự:** nền móng trước (thứ gây mất dữ liệu hoặc làm mỗi tính năng mới phải sửa 6–8 chỗ), rồi
giữ chân người dùng, rồi mới mở rộng tầm với (i18n, onboarding, nền tảng khác).

### 15.1 Đợt A: Nền móng & an toàn (Phase 20, v0.9.4 – v0.9.5)

| # | Việc | Ghi chú |
|---|---|---|
| A1 | ✅ (2026-11-02) `settings_set` đổi sang **merge patch** | `commands.rs` đang chép tay ~20 trường không có trên form; quên trường mới thì Lưu Cài đặt xoá nó. Form chỉ gửi trường nó sở hữu, Rust ghi đè đúng các key đó. Hàm merge thuần trong `store.rs`, có test. |
| A2 | ✅ (2026-11-02) API key vào **Windows Credential Manager** (crate `keyring`) | `settings.json` chỉ còn cờ `has_api_key` / `has_gemini_key`, UI không nhận lại key. Migrate một lần: key plaintext → keychain → xoá khỏi JSON. |
| A3 | ✅ (2026-11-03, cần thử GUI) Bật **CSP** | `tauri.conf.json` đang `"csp": null`; whitelist Open-Meteo + endpoint LLM. Kiểm từng cửa sổ còn chạy (Live2D, PIXI, ảnh `asset:`). |
| A4 | ✅ (2026-11-02, focus.json) Phiên Tập trung **sống qua lần tắt app** | Mục 12.6: hiện chỉ giữ trong RAM. Ghi `focus.json` lúc đổi pha, khôi phục lúc mở. Sửa luôn biểu cảm chat 8 giây đè mất "focus" / "sleepy". |
| A5 | **Widget registry** | Gom `pin_widget::specs()`, ghim thời tiết, tờ note task về một bảng khai báo (id, html, cỡ, mục tray, mục menu tròn, nhóm Cài đặt). Tạo cửa sổ, tray, xử lý window event và Cài đặt đọc từ bảng (thay danh sách "Nơi phải đăng ký thứ mới" ở 14.7). |
| A6 | Gom **CSS chung cho game**, Gỡ bom có bộ ảnh riêng | Mục 12.8. |

**Xong khi:** thêm một trường Settings mới không cần sửa `settings_set`; `settings.json` không còn
key; tắt/mở app giữa phiên 🍅 vẫn đếm tiếp; thêm một widget chỉ sửa bảng registry + file trang.

### 15.2 Đợt B: Giữ chân & cảm xúc (Phase 21–22, v0.9.6 – v0.9.8)

| # | Việc | Ghi chú |
|---|---|---|
| B1 | ✅ (2026-11-03, notify.rs qua tauri-winrt-notification) Bấm toast mở bảng Công việc đúng task | Mục 12.5. Kèm hiệu ứng "mở khoá thành tựu" lớn, tái dùng `gacha-fx.js`. |
| B2 | ✅ (2026-11-03, lines::bonus_keys) Câu thoại mở khoá theo cấp thân thiết + gói câu hiếm `lines.praise` | Mục 12.7 và 14.3. Cờ mới cho `lines::line`, đi qua trọng tài `companion.rs`, đủ vi/ja/en. |
| B3 | ✅ (2026-11-02) Miu phản ứng kết quả gacha | Mục 14.6: `think → surprised → cheer`, trùng → `pout`; hiện cửa sổ Bộ sưu tập chỉ có ảnh tĩnh. |
| B4 | ✅ (2026-11-02, quests.rs) Nhiệm vụ ngày / tuần thưởng kẹo | Ví dụ xong 3 việc, 2 phiên 🍅, chơi 1 ván. Lưu trong `collection.json`, logic thuần có test, theo trần kẹo 14.2. |
| B5 | ✅ (2026-11-02, stats.rs, thẻ trong bảng Công việc) Thống kê tuần | Việc xong, phút tập trung, chuỗi ngày; thẻ trong bảng Công việc hoặc widget mới (qua registry A5). |
| B6 | ✅ (2026-11-03, nhóm 🧩 Tiện ích, ghim tối đa 2 mục bằng chuột phải) Sắp lại menu tròn | Mục 12.7: vòng đầu đang chật. Nhóm thành menu con, cho ghim mục hay dùng. |
| B7 | Trò "bắt chuột" (+ trò chơi chữ bằng AI nếu có key) | Mục 12.8. |

### 15.3 Đợt C: Mở rộng tầm với (Phase 23–24, v0.9.9 – v0.10.x)

| # | Việc | Ghi chú |
|---|---|---|
| C1 | ✅ (2026-11-03, js/i18n.js + js/strings/*, tray_text.rs) **i18n toàn giao diện** | Mục 12.4b: menu, Cài đặt, Công việc, tờ note mới chỉ tiếng Việt. Thêm khoá vi/ja/en cùng lúc, có test "mọi khoá đủ ngôn ngữ" như `every_key_has_all_languages`. |
| C2 | ✅ (2026-11-11, tour.rs + webview/tour.js, cần thử GUI) Onboarding lần đầu | Tour ngắn sau thẻ đặt tên: tính năng mặc định tắt (thời tiết, side girl, cảnh báo CPU), cách nhập key AI. 5 bước, tự mở một lần cho cài mới (`tour_done` thiếu trong file cũ = đã xem), mở lại ở tray → ❓; bấm được lúc click-through (khung bấm được nhiều tên, click_through.rs). |
| C3 | Accessibility | ARIA / `role` cho Công việc, Arcade, widget, Cài đặt; menu tròn đi được bằng bàn phím; nhãn cho nút chỉ có emoji. |
| C4 | ✅ (2026-11-11, show_desktop.rs, cần thử GUI) Widget và tờ note không bị Win+D che | Không gắn vào `WorkerW` (widget phải bấm được). Ý Rainmeter: cửa sổ mốc 0×0 ở đáy z-order; lớp icon desktop (Progman 24H2+, WorkerW chứa SHELLDLL_DefView bản cũ) nằm trên mốc + foreground là desktop / app mình = đang xem desktop → widget lên "luôn nổi", hết thì về đáy. Widget 📍 không đụng. Tắt ở 🧩 Widget. |
| C5 | Tiếng sấm, mưa / tuyết xiên theo gió | Mục 13.9 Phase 16. |

### 15.4 Đợt D: Hiệu năng & chất lượng (làm xen kẽ, không chặn bản nào)

- Đo CPU / GPU / RAM trên máy thật: lớp phủ `fx` (canvas ~30 fps mỗi màn hình, vòng `fx.rs` 500 ms
  đưa pet lên topmost), ~25 cửa sổ WebView2 dựng sẵn. Mục 13.9 Phase 14 ghi là chưa kiểm. Cân nhắc
  dựng lười cửa sổ ít dùng.
- **Đã đo (2026-11-05, bản debug, laptop màn Intel UHD 120 Hz, VS Code cùng chạy Live2D):**
  đầu buổi app ~37% engine 3D (gán cho tiến trình GPU WebView2) + ~10% CPU; sau khi sửa
  ~25% + ~5,6% với cùng bộ cửa sổ (pet + 5 widget + trang trí 🌸). Ba nguyên nhân đã sửa:
  (1) PIXI không có `maxFPS` → pet vẽ 120 khung/giây, cả `app.ticker` lẫn `PIXI.Ticker.shared`
  (Live2D cập nhật ở đây) → `js/pet-fps.js` 30 / 60 khi tương tác, nét mặt trộn theo thời gian;
  (2) Tauri ẩn cửa sổ mà WebView2 không biết (`document.hidden` vẫn false) → pet ẩn vẫn vẽ →
  `pet_render.rs` gọi `ICoreWebView2Controller::SetIsVisible`; (3) trang trí widget đổi `top`
  mỗi khung → `transform` + `steps()` ~12 khung/giây (`widget-deco.test.js` giữ quy tắc).
  Tách số: pet hiện 30 fps ≈ +6 điểm 3D; bể cá ≈ 0 lúc không rê chuột; thoát app thì tổng
  GPU Intel giảm ~10–14 điểm (% gán từng tiến trình bị đội khi GPU tích hợp gần kín việc).
  Còn lại nếu cần: `antialias: false`, nhịp đứng yên 20–24; extension VS Code có cùng lỗi
  120 fps (`anime-companion-vscode/media/webview/main.js`).
- **Đo lại (2026-12-25, bản debug, pet + widget Thông số máy, màn 120 Hz):** ~205% một nhân CPU +
  ~20% engine 3D → ~45% + ~2,5%. Đã sửa: (1) `popup` dựng sẵn, ẩn mà nền `theme-*.css` vẫn chạy →
  `body[data-paused]` + sự kiện `panel-hidden`; (2) `.status-dot` nhấp nháy bắt cả cửa sổ pet ghép
  lại 120 lần/giây → đứng yên; (3) `steps()` không hạ được nhịp của trình duyệt → `slow-anim.js`
  dừng hoạt cảnh rồi tự đẩy 12 lần/giây (nền `theme-*.css` 20 lần/giây); (4) pet đứng yên 30 → 20 khung/giây. Chưa đo `fx`, bể cá, hình nền động.
- Tách file lớn khi đằng nào cũng phải sửa: `interaction.js` (~2.500 dòng), `companion.css`,
  `chat.js`, `lines.rs`.
- Test cho `store.rs` (file hỏng → mặc định, migrate) và phần merge settings của A1.

### 15.5 Để sau / bị chặn

- Giọng nhân vật nhân bản làm engine TTS thứ 3 (mục 11.1): chặn vì quyền giọng, model tiếng Việt, GPU.
- Tải bộ ảnh khi mở khoá (mục 14.3): chỉ cần khi vượt trần đóng gói ≈ 8 MB.
- macOS / Linux: phải port thật selection hook, click-through, idle / fullscreen, TTS WinRT (~38 chỗ
  `cfg(windows)`). Chỉ làm khi có nhu cầu rõ.
- Model Live2D mẫu theo Free Material License: cần model riêng nếu định thương mại hoá.

### 15.6 Kiểm thử chung cho mỗi đợt

`cargo test` + `npm test` + `npm run build` xanh; chạy `npm run dev` thử bằng tay phần giao diện
(ghi rõ phần nào chưa thử GUI). A1/A2 thử thêm: Lưu Cài đặt nhiều lần không mất trường nào, nâng
cấp từ v0.9.3 có key cũ vẫn chat được.

---

## 16. 🎭 Bộ sưu tập model Live2D

Lập 2026-10-20. Đưa **model Live2D** (nhân vật chính trên màn hình) vào Bộ sưu tập ở mục 14 như
một nhóm món mới, mở bằng kẹo hoặc gacha, ở hạng mới **🌈 Huyền thoại** trên Sử thi. Hai model đầu,
do người dùng tự làm, cùng chủ đề với bộ 🦇 Miu Gothic và giao diện Cài đặt Gothic Lolita đã có:

| id | Model | Giá | Tỉ lệ gacha | Trạng thái |
|---|---|---|---|---|
| `model.gothic-aristocrat` | **Gothic Aristocrat** | **10000 🍬** | **1%** | Đã code 2026-10-20, ship ở v0.9.4 |
| `model.gothic-loli` | **Gothic Aristocrat bản loli** | **5000 🍬** | **3%** | Chưa có model, theo khuôn 16.3 |

### 16.1 Nguyên tắc

1. **4 model đang có (Hiyori, Haru, Mao, Miara) giữ miễn phí.** Người dùng đang chọn chúng; khoá
   lại là lấy mất thứ đã cho. Chỉ model **mới** mới là món trong catalog.
2. **Model người dùng tự thêm từ thư mục** (`add_model_folder`) luôn miễn phí và **nằm ngoài**
   catalog. Bộ sưu tập chỉ quản model đóng gói theo app.
3. Vẫn theo 14.1: chỉ trang trí, không tiền thật, đổi thẳng luôn có bên cạnh gacha.
4. Chỉ đóng gói model **tự làm hoặc có quyền phân phối**. Model riêng còn gỡ được vướng ở 15.5
   (model mẫu theo Free Material License).

### 16.2 Rà model `Gothic_Aristocrat` (2026-10-20, lần 2)

Kiểm bằng script node đọc file (chưa nạp vào app, **CHƯA test GUI**). Lần 1 (bản
`Miu_Gothic_Aristocrat`) thiếu 5 tham số cảm xúc; bản sửa đã thêm đủ.

| Hạng mục | Kết quả |
|---|---|
| File | `model3.json`, `moc3` (433 KB, MOC3 phiên bản 3 = Cubism 4.0), `physics3.json`, 1 texture 2048×2048 RGBA (1,7 MB), 9 motion, 6 expression. Mọi file `model3.json` trỏ tới đều có. Tổng ≈ 2,4 MB (nhẹ nhất trong các model: Haru 3,6 · Hiyori 4,8 · Mao 9 · Miara 14 MB). |
| Tham số | 36 `Param*`, đủ cả bộ bắt buộc lẫn bộ "nên có" ở 16.3: thêm `ParamEyeL/RSmile`, `ParamCheek`, `ParamBrowL/RAngle` → mọi preset trong `expression.js` (happy, shy, love…) có tác dụng đầy đủ. Có thêm tóc, ngực, tay, chân, váy. |
| Expression | 6 file (Smile, Sad, Angry, Surprised, Shy, Wink), mọi Id có trong moc3. |
| Motion | `Idle` (2, lặp), `TapHead`, `TapBody`, `Step`, `Shake`, `Tilt`, `Surprised`, `Sad`. Mọi Id có trong moc3; `TotalSegmentCount` / `TotalPointCount` khớp số đếm lại; không đoạn nào vượt `Duration`. App gọi `Idle` / `TapHead` / `TapBody` (`interaction.js`, `ui.js`) → có đủ. |
| Physics | 8 nhóm, khớp `Meta.PhysicsSettingCount`; mọi Id vào/ra có trong moc3. |
| Groups | `EyeBlink` (`ParamEyeL/ROpen`), `LipSync` (`ParamMouthOpenY`) đúng → chớp mắt và khẩu hình khi nói chạy được. |
| `HitAreas` | Rỗng. Không sao: app không dùng `hitTest`, tự chia vùng đầu/thân theo vị trí. |

**Cần xem bằng mắt:** texture **giống hệt từng byte** bản lần 1. Nếu `ParamCheek` cần nét vẽ má hồng
riêng thì chưa có hình để hiện; tham số chỉ biến dạng lưới thì không sao. Chỉ biết khi chạy thật.

**Thử ngay không cần code:** Cài đặt → 🎨 Diện mạo → thêm thư mục model → chọn
`Gothic_Aristocrat`. Cần xem: khung hình có cắt đầu/chân không, đầu quay theo chuột, chạm
đầu/thân ra motion, chớp mắt, khẩu hình khi TTS nói, má hồng khi `shy`/`love`, ảnh avatar ghim
(`pins.rs`) chụp đúng.

### 16.3 Khuôn model cho các model tự làm sau này

Điều kiện để một model được đóng gói (test ở 16.5 bắt tự động phần đo được):
- Thư mục `app/media/live2d/<Tên>/`, một `<Tên>.model3.json`; Cubism 4.x hoặc 5.x.
- Texture ≤ 2048 px, tổng thư mục **≤ 6 MB**.
- Tham số bắt buộc: `ParamAngleX/Y/Z`, `ParamBodyAngleX`, `ParamEyeBallX/Y`, `ParamEyeL/ROpen`,
  `ParamMouthOpenY`, `ParamMouthForm`, `ParamBrowL/RY`. Nên có: `ParamEyeL/RSmile`, `ParamCheek`,
  `ParamBrowL/RAngle`, `ParamBreath`.
- Nhóm motion bắt buộc: `Idle` (lặp), `TapHead`, `TapBody`. Group `EyeBlink` và `LipSync`.
- Expression tên theo bộ: `Smile`, `Sad`, `Angry`, `Surprised` (thêm tuỳ ý).
- Ảnh xem trước `preview.png` 512×512 nền trong suốt, nửa người trên, cho thẻ trong Bộ sưu tập.
- **Bản loli** (`model.gothic-loli`): cùng trang phục và bảng màu với bản gốc, tỉ lệ đầu/thân
  khác nên khung hình và điểm neo phải thử lại riêng; vẫn đủ tham số, motion, expression như trên.

### 16.4 Kiến trúc

**Hạng mới 🌈 Huyền thoại (`Rarity::Legendary`, code `"legendary"`).**
- **Giá theo từng món**, không theo hạng: `model.gothic-aristocrat` **10000 🍬**,
  `model.gothic-loli` **5000 🍬**. Test catalog dùng `Rarity::prices()`: ba hạng cũ một giá, Huyền
  thoại trong `5000..=10000`; Huyền thoại chỉ dành cho nhóm Model. Test chặn giá vô lý
  `price ≤ 30 × max_daily_candy()` = 10500 vẫn qua. 10000 🍬 ≈ 29 ngày nếu kiếm tối đa 350/ngày,
  thực tế 150–250/ngày ≈ **40–65 ngày**; bản loli bằng nửa.
- **Tỉ lệ gacha theo từng model** (`gacha::LEGENDARY_PCT`): Gothic Aristocrat **1%**, bản loli
  **3%** (model rẻ hơn ra dễ hơn). Tổng phần Huyền thoại trừ vào Thường để Hiếm 25 / Sử thi 10
  người dùng đã quen không đổi: hiện **64 / 25 / 10 / 1**, khi có bản loli **61 / 25 / 10 / 4**.
  `gacha::rates()` tính từ các món có thật trong catalog; chưa có món Huyền thoại thì về 65/25/10.
- **Bảo hiểm:** Huyền thoại **không có** bảo hiểm riêng (giữ hiếm; muốn chắc thì đổi thẳng). Bảo
  hiểm Hiếm+ (lượt 10) chia theo tỉ lệ các hạng ≥ Hiếm (25 : 10 : 1); bảo hiểm Sử thi+ (lượt 50)
  chia 10 : 1. Ra Huyền thoại reset cả `pity` lẫn `epic_pity`.
- **Hoàn kẹo khi trùng:** `gacha::refund(item)` = 10% **giá món** → 1000 / 500 🍬. Các hạng cũ
  không đổi con số (60/150/300 đúng bằng 10% giá).
- **Hoạt cảnh** (`gacha-fx.js`): capsule và tia cầu vồng, rung và mở lâu hơn Sử thi, confetti
  dày, chữ "HUYỀN THOẠI!" đổi màu. Ô tỉ lệ trên máy ghi từng model: tên, %, kẹo hoàn khi trùng.

**Model miễn phí tải riêng (v0.12.3, dòng Lolita).** Món Model giá 0: `collection::owns` coi là đã
sở hữu nên thẻ hiện ngay nút Tải về, `gacha::pool` bỏ qua (không có trong `LEGENDARY_PCT`), vẫn
là `Rarity::Legendary` (test catalog). Lúc mở app `models::sync_on_start` chỉ cập nhật model miễn
phí **đã cài**, không tự tải về máy của mọi người. Người đã đổi kẹo trước đó không được hoàn.

**Catalog.** `collection::Category::Model`, `asset` = id model (`"gothic-aristocrat"`,
`"gothic-loli"`). Model chỉ ở hạng Huyền thoại, nên không làm loãng tỉ lệ ra bộ nhân vật bám mép.
Bản loli thêm vào khi có model: đóng gói và đăng lên release (16.9) + dòng `models::BUILTIN` + món
trong `CATALOG` + `("model.gothic-loli", 3)` trong `LEGENDARY_PCT` + ảnh xem trước.

**Ảnh xem trước:** `models::Builtin.preview` (đường dẫn so với `app/`, ở
`app/media/model-previews/`, luôn đóng gói để thẻ có hình trước khi tải), `catalog_json` gửi ở
`thumb`; thẻ cắt lấy nửa người trên. Gothic Aristocrat dùng tạm ảnh thiết kế nhân vật, thu từ
1024×1536 (2,2 MB) xuống 342×512 PNG (307 KB); test chặn ảnh > 650 KB. Model chưa có ảnh hiện 🎭.

**Đăng ký model đóng gói ở một chỗ.** Hiện danh sách nằm 3 nơi (`pet-config.js` `MODELS` +
`__VISIBLE_MODELS__`, `store::default_model_id`). Thêm `src-tauri/src/models.rs`:
`BUILTIN: &[Model{ id, dir, entry, name: [vi, ja, en], item: Option<&str> }]` (`item = None` →
miễn phí). Rust tiêm `window.__BUILTIN_MODELS__` (chỉ chuỗi `&'static str`), `pet-config.js` đọc từ
đó thay vì chép tay.

**Lựa chọn vẫn ở `Settings.pet_model`, quyền sở hữu ở `collection.json`.** Không thêm nguồn thứ
hai cho "đang dùng model nào". Hàm thuần `models::effective(pet_model, &collection, &custom)` →
id hợp lệ: model miễn phí, model custom, hoặc món đã sở hữu; còn lại → `hiyori`. Gọi ở **mọi**
chỗ đọc `pet_model` để tiêm `__INIT_MODEL__` và ở lệnh đổi model, để sửa tay `settings.json` hay
`sessionStorage` cũng không dùng được model chưa mở.

**Menu đổi model** (`interaction.js` `modelRows`, Cài đặt): model chưa mở hiện 🔒 + giá, bấm mở
cửa sổ Bộ sưu tập ở tab Model thay vì đổi model.

**Cửa sổ Bộ sưu tập.** Tab mới **🎭 Model**: thẻ `preview.png`, tên, hạng, nút Mua / Dùng ngay.
"Dùng ngay" ghi `pet_model` (đi qua `settings_set` hoặc lệnh riêng `pet_set_model`, không gửi cả
form) rồi phát `setModel` cho cửa sổ pet. Mở khoá → câu `Key::ItemUnlocked` như món khác.

**Sửa kèm: id model custom có thể trùng.** `add_model_folder` đặt
`custom-{custom_models.len() + 1}`: có `custom-1`, `custom-2`, xoá `custom-1` rồi thêm mới → lại
ra `custom-2`, hai model cùng id. Đổi sang `max(số hiện có) + 1`, có test.

### 16.5 Các bước (mỗi bước `cargo test` + `npm test` xanh)

1. `models.rs`: `BUILTIN`, `effective`, test; sửa id custom trùng. Chưa đổi hành vi.
2. ~~Chép model vào `app/media/live2d/`~~ → đổi thành tải riêng (16.9); chỉ ảnh xem trước đóng gói.
3. Test Rust đọc thư mục theo `CARGO_MANIFEST_DIR`: mọi model trong `BUILTIN` có `model3.json`,
   mọi file nó trỏ tới tồn tại, có nhóm `Idle`/`TapHead`/`TapBody`, group `EyeBlink`/`LipSync`,
   dung lượng ≤ trần 16.3. (Kiểm Id trong moc3 để script ngoài repo, như lần rà 16.2.)
4. `Rarity::Legendary`: giá theo món, `LEGENDARY_PCT` + `rates()` (Thường nhường phần Huyền
   thoại), bảo hiểm chia theo tỉ lệ các hạng đủ cao, `refund` theo giá món. Test `roll_rarity` giữ
   ngưỡng cũ với `BASE_RATES`, thêm ngưỡng 64/25/10/1.
5. `Category::Model` + món `model.gothic-aristocrat`; test catalog kiểm id, giá trong khoảng của
   hạng.
6. Tiêm `__BUILTIN_MODELS__`; `pet-config.js` đọc từ đó; `effective` ở chỗ tiêm `__INIT_MODEL__`
   và lệnh đổi model.
7. Menu model + Cài đặt: 🔒 và lối sang Bộ sưu tập; i18n vi/ja/en cùng lúc.
8. `collection.html`: tab 🎭 Model, nhãn và màu hạng Huyền thoại; `collection-core.js` nhóm và
   hạng mới (+ test); `gacha-fx.js` hoạt cảnh Huyền thoại.
9. CHANGELOG, bump version mọi `package.json` / `tauri.conf.json` / `Cargo.toml`.
10. Sau, khi có file: bản loli làm lại bước 2–3 và thêm món `model.gothic-loli` (5000 🍬).

**Nơi phải đăng ký thứ mới:** `mod models;` · `Category::Model` và `Rarity::Legendary` (mọi `match`
trong `collection.rs`, `gacha.rs`, `collection-core.js`, `gacha-fx.js`, CSS hạng) ·
`invoke_handler` nếu thêm `pet_set_model` · chuỗi i18n.

### 16.6 Rủi ro

| Rủi ro | Giảm bằng |
|---|---|
| Người dùng đang dùng model rồi món đó bị khoá | Chỉ khoá model mới; 4 model cũ miễn phí mãi |
| `pet_model` trỏ model chưa sở hữu (sửa tay file) | `effective` ở mọi chỗ đọc, rơi về `hiyori` |
| Bộ cài phình | Model Bộ sưu tập tải riêng (16.9), không nằm trong bộ cài |
| Cảm xúc nhạt trên model thiếu tham số | Khuôn 16.3 bắt buộc bộ "nên có" cho model đóng gói |
| Model cắt khung hoặc lệch tâm | Thử bằng tay qua "thêm thư mục" trước khi đóng gói |
| 10000 🍬 quá xa, người dùng nản | Bản loli 5000 làm mốc giữa; gacha 3% là đường tắt; giá hiện công khai |
| Đổi `RATES` làm sai lịch sử / bảo hiểm đang đếm | `pity`, `epic_pity` giữ nguyên ý nghĩa; `HistEntry` cũ không có `legendary` vẫn đọc được |

### 16.7 Kiểm thử bằng tay

Thêm model qua thư mục trước (16.2); sau khi đóng gói: chưa đủ kẹo → menu hiện 🔒; mua → "Dùng
ngay" đổi model không cần khởi động lại; khởi động lại vẫn giữ; Lưu Cài đặt không mất; sửa tay
`pet_model` thành `gothic-aristocrat` khi chưa mua → mở app ra Hiyori; quay gacha trúng model →
hoạt cảnh Huyền thoại; trúng lần 2 → hoàn 1000 🍬; chat/TTS → khẩu hình; vuốt đầu, chạm thân ra
motion; `shy`/`love` có má hồng; avatar ghim đổi theo model.

### 16.8 Đã chốt / còn hỏi

Đã chốt (2026-10-20):
- Cảm xúc nhạt: sửa trong model (cách a). Bản `Gothic_Aristocrat` đã có đủ tham số; app không
  cần dùng `exp3`.
- Giá: hạng mới Huyền thoại trên Sử thi; Gothic Aristocrat **10000 🍬**, bản loli **5000 🍬**.
- Tỉ lệ: Gothic Aristocrat **1%**, bản loli **3%**.
- Làm ngay, trước Đợt A (mục 15.1). Bước 1–9 ở 16.5 đã code 2026-10-20 (ship ở v0.9.4); bước 10
  (bản loli) chờ model.
- Quyền phân phối: model do người dùng tự dựng bằng tool riêng, phác thảo hình bằng ChatGPT, không
  lấy hình trên mạng → đăng lên release công khai được.
- Tách model ra tải riêng ngay trong v0.9.4 (16.9), không đóng gói vào bộ cài.

### 16.9 Model tải riêng (code 2026-10-20, ship ở v0.9.4)

Model Bộ sưu tập **không nằm trong bộ cài**. Mở khoá rồi mới tải; cập nhật model không cần ra bản
app. Quy trình đăng model: RELEASE.md → "Releasing a Live2D model".

**Nơi chứa.** Một GitHub Release cố định tag `models` (cùng repo), **prerelease, không "latest"**:
updater của app đọc `releases/latest/download/latest.json`, release `models` mà thành latest là mọi
app ngừng thấy bản cập nhật. Tag không bắt đầu bằng `v` nên workflow release không chạy. Trong release:
`manifest.json`, `manifest.json.sig`, `<id>-<version>.zip` (tên có phiên bản, bản cũ không bị ghi đè
khi app khác đang tải).

**Tin cậy.** `manifest.json` liệt kê `{id, version, file, sha256, size}`, ký bằng **khoá updater**
(`tauri signer sign`, cùng định dạng `.sig` với updater). App lấy khoá công khai từ
`plugins.updater.pubkey`, chỉ tải từ `RELEASE_BASE` cố định (manifest chỉ nêu tên file, kiểm
`[a-z0-9.-]+.zip`), kiểm SHA-256 + dung lượng, giải nén chặn `../`, đường dẫn tuyệt đối, `C:`,
> 500 file, > 20 MB, rồi `check_model_dir` (khuôn 16.3) trước khi thay bản cũ.

**Code.**
- `model_pack.rs` (thuần, có test): `check_model_dir`, `zip_model` (chỉ gói file `model3.json` trỏ
  tới, Stored, thời gian cố định → cùng nội dung cùng SHA; file chính luôn lưu thành
  `PACK_ENTRY` = `model.model3.json`, nên tác giả đổi tên file giữa các bản, vd.
  `Gothic_Aristocrat_2.model3.json`, app cũ vẫn mở đúng), `unzip_to`, `parse_manifest`,
  `verify_signature`. Dùng chung với công cụ `examples/pack_model.rs`.
- `model_dl.rs` (Tauri): manifest nhớ 10 phút; `install` (sở hữu → manifest mới nhất → tải có tiến
  độ `model-install` → kiểm → giải nén vào `.<id>.tmp` → đổi tên thay `<id>`, hỏng giữa chừng bản
  cũ vẫn nguyên) → `<app_data>/models/<id>/` + `installed.json`; `sync_on_start` (đã mở khoá mà
  chưa có / có bản mới → tải nền; không có model nào thì không gọi mạng); `status_json` cho thẻ.
- `models.rs`: `usable` = sở hữu **và** đã cài; URL model tải riêng là
  `http://petmodel.localhost/<id>/<entry>`, giao thức `petmodel` (main.rs) tìm thư mục đã cài sau
  model tự thêm. Test chặn model tải riêng lọt vào `app/media/live2d/`.
- Tự tải: mua (`collection_buy`) hoặc trúng gacha (`collection_pull`) model → `install` nền. Bấm
  Dùng / chọn ở menu khi đã mua mà chưa tải → bắt đầu tải, ghi `pet_model`, tải xong tự đổi.
- Thẻ model: Tải về (dung lượng) · Đang tải N% · Dùng / Đang dùng · nút phụ "Cập nhật vN"; lỗi
  dịch 3 thứ tiếng (offline, no_package, bad_signature, bad_manifest, bad_checksum, bad_package, busy).

**Chưa kiểm được trước khi đăng release `models`:** đường tải thật (mạng, redirect GitHub, chữ ký
`tauri signer` thật). Test chỉ phủ phần thuần (ký/kiểm bằng khoá sinh lúc chạy, zip, manifest).

**Kiểm bằng tay sau khi đăng:** bản dev → +kẹo → mua Gothic Aristocrat → thẻ hiện % rồi "Dùng"; pet
đổi model; tắt mạng rồi bấm Tải về → câu "không kết nối được"; xoá `<app_data>/models` rồi mở app
→ tự tải lại; đăng v2 → mở app → tự cập nhật; release `models` không thành "Latest" trên GitHub.

---

## 17. 🛰 Theo dõi website & 🔎 Ô mở nhanh (ý tưởng từ Glance)

Lập 2026-10-29. Hai ý lấy từ widget **Monitor** và **Search + Bookmarks** của
[Glance](https://github.com/glanceapp/glance). Glance dùng **AGPL-3.0**, repo này MIT: **chỉ lấy ý
tưởng, tự viết lại, không chép code / CSS / ảnh** của Glance.

Điểm khác Glance: Glance là trang web, chỉ hiện chấm đỏ. Ở đây pet **chủ động báo** (bubble, hoặc
thông báo Windows khi pet ẩn), và ô mở nhanh gọi bằng **phím tắt toàn cục** từ bất kỳ ứng dụng nào.

### 17.1 Nguyên tắc (chốt trước khi làm)

- **Dữ liệu người dùng tự nhập** (danh sách site, bookmark) lưu file riêng qua `store::read_list` /
  `write_list` (chống ghi đè file hỏng, có `.bak`), **không** nhét vào `Settings` (tránh lỗi
  `settings_set` chép tay, xem 15.1 A1).
- **Không đưa URL / tên máy thật vào repo**, kể cả ví dụ, placeholder, test: dùng `example.com`,
  `app-01.example.net`, `203.0.113.10`.
- Mở link chỉ qua `links::safe_web_url` (http / https). Theo dõi site chỉ gửi **GET**, không gửi
  cookie / dữ liệu gì của người dùng, không đọc nội dung trang (chỉ mã trạng thái + thời gian).
- Logic quyết định (khi nào coi là sập, khi nào báo, tách lệnh của ô mở nhanh) là **hàm thuần có
  test**; phần mạng / cửa sổ mỏng.
- Không tự "sửa" gì: site sập thì chỉ báo và cho mở link, không tự chạy lệnh nào.

### 17.2 🛰 Theo dõi website (Phase 25, v0.11.0)

**Người dùng thấy gì**
- Widget ghim `pin-monitor` (cùng khung với lịch / đồng hồ / 📊): mỗi site một dòng, chấm 🟢 / 🔴,
  tên, thời gian phản hồi (ms) hoặc lỗi ngắn ("Hết giờ", "500", "Lỗi DNS", "Lỗi SSL"). Đầu thẻ:
  "3/4 đang chạy". Bấm một dòng → mở site trong trình duyệt. Cao theo số site (như đồng hồ), tối đa
  8 dòng.
- Pet báo khi site **sập** ("app-01 không vào được rồi, lỗi 502") và khi **sống lại** ("app-01 chạy
  lại rồi, sập 12 phút"). Pet ẩn / DND / toàn màn hình → thông báo Windows như hạn chót.
- Quản lý danh sách: Cài đặt → nhóm **🛰 Theo dõi website**: danh sách + ô thêm (tên, URL), nút
  **Thử ngay** (kiểm một lần, hiện kết quả liền), sửa / xoá. Lưu ngay, không chờ nút Lưu Cài đặt
  (như các công tắc 🧩 Widget). Chu kỳ kiểm: 1 / 2 / 5 / 10 phút, mặc định **5 phút**.

**Kiến trúc**
- `monitor.rs` (thuần): `Site { id, name, url, notify }`; `Health` theo dõi từng site;
  `fn observe(prev, result, now) -> (Health, Option<Event>)` với `Event::Down { reason }` /
  `Event::Up { down_secs }`; `fn classify(status, err) -> Outcome` (2xx/3xx = chạy; 4xx/5xx, hết
  giờ, DNS, kết nối bị từ chối, SSL = sập, kèm chữ ngắn).
- **Chống báo nhầm:** coi là sập sau **2 lần lỗi liên tiếp**, sống lại sau 1 lần thành công.
  Vừa thức dậy từ sleep (khoảng cách giữa hai lần kiểm > 3 × chu kỳ) thì lượt đó không tính.
  **Tất cả** site cùng lỗi một lúc → coi là **máy mất mạng**: một câu "mất mạng rồi" thay vì N câu
  site sập, và không đổi trạng thái site.
- `monitor_net.rs`: luồng nền, mỗi chu kỳ kiểm song song tối đa 4 site, timeout 5 giây,
  `reqwest` (đã có), theo redirect, **không đọc body**. Chỉ chạy khi danh sách có site.
  Phát `"monitor-stats"` cho widget, đưa `Event` vào hàng chờ lời nói.
- `store.rs`: `monitors.json` (`read_list` / `write_list`). Trạng thái sống / sập chỉ giữ trong RAM
  (mở app lại thì kiểm lại từ đầu, không báo "sống lại" giả).
- `companion.rs`: `Kind::Monitor` (ưu tiên ngay sau `Power`), toast khi pet không nói được.
  Câu thoại `SiteDown {site, why}`, `SiteUp {site, mins}`, `NetDown` trong `lines.rs`, đủ vi/ja/en.
- Widget: `monitor_pin.rs` + `monitor-pin.html` / `monitor-pin.js` / `monitor-core.js` (định dạng,
  có test), theo đúng khuôn `sysmon_pin`.

**Nơi phải đăng ký widget mới** (chưa có registry 15.1 A5): `pin_widget::specs()`,
`commands::widget_spec` / `widgets_status` / chép `*_pin` trong `settings_set`, `collection.rs`
(broadcast skin), Cài đặt (`settings.html` + `WIDGETS` trong `settings.js`), menu tròn 💞
(`interaction.js` + lệnh `main.rs`), tray, `Settings` thêm `PinState`.

**Test**
- Thuần: `classify` mọi loại lỗi; `observe` (1 lỗi chưa báo, 2 lỗi báo, sống lại kèm thời gian sập,
  không báo lặp); sleep; mất mạng toàn bộ.
- Mạng thật ở **cổng ngẫu nhiên**: dựng `TcpListener` ở `127.0.0.1:0` trả 200 / 500 / không trả
  lời, kiểm đúng `Outcome` và timeout (không khẳng định cổng cố định).
- `monitor-core.js`: định dạng ms, chữ lỗi, đếm "3/4".

### 17.3 🔎 Ô mở nhanh (Phase 26, v0.11.0)

**Người dùng thấy gì**
- Phím tắt toàn cục (mặc định đề xuất **Ctrl+Alt+Space**, đổi / tắt được trong Cài đặt) → ô gõ nhỏ
  giữa màn hình đang có con trỏ, kiểu Spotlight / PowerToys Run. Esc hoặc bấm ra ngoài là ẩn.
- Gõ:
  - `!yt mèo con` → tìm YouTube; `!gh tauri` → GitHub; `!g`, `!w` (Wikipedia tiếng Việt),
    `!map`, `!so` (StackOverflow), `!tr` (Google Dịch)…
  - `example.com/docs` hoặc `https://…` → mở thẳng.
  - Chữ thường → danh sách khớp (không dấu, như tìm Ghi chú) trong **bookmark**, kèm dòng cuối
    "Tìm «…» trên Google". ↑↓ chọn, Enter mở, ↑ khi ô trống = câu vừa gõ.
- Cài đặt → nhóm **🔎 Ô mở nhanh**: phím tắt, công cụ tìm mặc định (Google / DuckDuckGo / Bing),
  danh sách bang (bộ mặc định + tự thêm `!jira` → `https://…/search?q={q}`).

**Nguồn bookmark** (đã chốt): **danh sách riêng người dùng tự thêm**, file `bookmarks.json`
(`read_list` / `write_list`). Quản lý ở **tab 🔖 Bookmark** của bảng Ghi chú (cạnh 🗒️ và 🎗):
thêm / sửa / xoá, tên + URL + nhóm (tuỳ chọn), tìm không dấu, bấm để mở.

**Kiến trúc**
- `launcher-core.js` (thuần, có test): `parse(input, bangs) -> { kind: 'bang' | 'url' | 'search',
  url?, query }`; `fill(template, q)` mã hoá bằng `encodeURIComponent`; `rank(bookmarks, q)` dùng
  `NotesCore.fold`.
- `launcher.html` / `launcher.js`: cửa sổ dựng sẵn, không viền, luôn nổi, `skip_taskbar`; giãn cao
  theo số kết quả (tối đa 8). Mở link qua `open_url` (Rust kiểm http/https lần nữa).
- Rust: `launcher.rs`: đăng ký phím (khuôn `fx::register_shortcut`), hiện cửa sổ ở giữa màn hình
  có con trỏ, ẩn khi mất focus. `Settings`: `launcher_hotkey`, `search_engine`, `bangs`.
- Bang người dùng thêm: template phải ra URL http / https sau khi điền (kiểm bằng
  `safe_web_url`), không thì từ chối lúc lưu với câu báo rõ.
- Không lưu lịch sử gõ ra đĩa; chỉ nhớ câu cuối trong RAM cho phím ↑.

**Test**
- `launcher-core`: bang có / không có từ khoá, bang lạ → tìm thường, URL không có scheme, ký tự
  đặc biệt / tiếng Việt được mã hoá, template độc (`javascript:`) bị chặn, xếp hạng không dấu.
- Rust: `bookmarks.json` thêm / sửa / xoá, URL không phải http/https bị từ chối.
- Rust: chuỗi phím tắt hợp lệ / trùng phím chụp chữ bị từ chối.

### 17.4 Rủi ro

- **Phím tắt toàn cục:** đăng ký lại phím chụp chữ (`main.rs`) gọi `unregister_all`, nên phím ô
  mở nhanh phải đăng ký lại sau mỗi lần đó (như `fx::register_shortcut`). Phím trùng ứng dụng khác
  (Unikey, PowerToys, IME) thì đăng ký thất bại **im lặng** nếu không kiểm: phải báo lên Cài đặt.
- **Giành focus:** Windows chặn cửa sổ tự nhảy lên. Ô mở nhanh hiện do người dùng bấm phím nên được
  phép, nhưng phải thử thật trên Windows 11 (kể cả khi đang ở ứng dụng toàn màn hình).
- **Báo nhầm site sập:** VPN tắt (site nội bộ), Wi-Fi chập chờn, sleep → đã có 2 lần lỗi, bỏ lượt
  sau sleep, gộp "mất mạng". Vẫn cần chạy thử vài ngày trên máy thật.
- **Site cần đăng nhập** trả 401 / 403: v1 coi là sập. ✅ (2026-11-11) cờ 🔐 `Site.login` mỗi
  site: 401 / 403 tính là chạy; "Thử ngay" gợi ý bật khi gặp 401 / 403.
- WebView2 dựng sẵn thêm 1 cửa sổ (`launcher`): thêm RAM; đo cùng mục 15.4.

### 17.5 Kiểm thử bằng tay

- Thêm 3 site (một site chạy, một site trả 500, một host không tồn tại) → widget đúng màu / chữ;
  pet báo đúng 1 lần cho site sập, không báo lại mỗi chu kỳ; tắt Wi-Fi → một câu "mất mạng"; bật
  lại → không báo "sống lại" hàng loạt giả; sleep máy 10 phút rồi mở.
- Ẩn pet / DND → thông báo Windows.
- Ô mở nhanh: gọi từ Chrome, VS Code, Explorer, game toàn màn hình; `!yt` tiếng Việt có dấu;
  Esc / bấm ra ngoài; đổi phím trong Cài đặt rồi dùng ngay; phím trùng → báo lỗi.

### 17.6 Đã chốt với người dùng (2026-10-29)

1. Phím tắt ô mở nhanh mặc định: **Ctrl+Alt+Space**.
2. Bookmark: **danh sách riêng người dùng tự thêm** (tab 🔖 trong bảng Ghi chú).
3. Kiểm site mặc định **mỗi 5 phút**; site sập **được báo cả lúc Tập trung**.
4. Công cụ tìm mặc định: **Google**.
5. Hai tính năng **ship chung ở v0.11.0**.

---

## 18. 🐠 Bể cá (Phase 27–28, v0.12.0)

Lập 2026-11-05. Widget bể cá ghim trên desktop: cá bơi, người dùng cho ăn, cá lớn dần; cá và đồ
trang trí mua bằng 🍬 trong Bộ sưu tập. Thêm một chỗ **tiêu kẹo để ngắm**, đúng nguyên tắc 14.1
(chỉ đồ trang trí, không khoá chức năng).

### 18.1 Nguyên tắc (chốt trước khi làm)

1. **Widget trước.** Cá bơi tự do trên desktop (lớp phủ kiểu `fx-<n>`) để sau.
2. **Gỡ ghim = giải phóng GPU.** Cửa sổ `pin-aquarium` **không dựng sẵn** (không vào
   `windows::precreate`), gỡ ghim / Alt+F4 thì `destroy()` (như `pin_widget::set_pinned` đang làm),
   trước đó trang tự dừng `requestAnimationFrame` và thả canvas (`width = height = 0`). Cửa sổ quản
   lý `aquarium` cũng dựng lười, đóng là huỷ. Lưu ý: tiến trình GPU của WebView2 dùng chung cho cả
   app nên vẫn còn, nhưng phần GPU / bộ nhớ của bể phải về 0 (kiểm bằng tay, 18.8).
3. **Cá không chết, không bỏ đi, không trừ kẹo.** Cơ chế đói / tâm trạng **để sau** (18.7).
4. **Cho ăn không ra kẹo** (không thêm nguồn kẹo, 14.2).
5. **Cá vẽ bằng code** (canvas, tham số theo loài), không ảnh: không tăng dung lượng gói (trần
   14.3), không vướng bản quyền, đổi ngày/đêm chỉ là đổi tham số. Thiết kế loài là của app.
6. **Tốn ít máy:** ~30 fps khi chuột ở trên bể, ~10 fps lúc khác; dừng hẳn khi widget ẩn, có app
   toàn màn hình (`quiet_fullscreen`) hoặc người dùng rời máy (Rust phát `aquarium-pause`).
   `prefers-reduced-motion` → bơi chậm, không tản ra khi gõ kính.
7. **Hàm thuần có test** (`aquarium.rs`, `aquarium-core.js`); không đẩy chuỗi JSON thẳng ra webview
   (loài / nền lấy `&'static str` từ catalog); tên cá người dùng đặt: 1–20 ký tự, bỏ ký tự điều
   khiển, JS hiện bằng `textContent`.

### 18.2 Người dùng thấy gì

**Widget `pin-aquarium`** (rộng `pin_widget::WIDTH` = 300 để "Xếp gọn" thẳng cột):
- Hai cỡ, nhấp góc để đổi: nhỏ 300×170, lớn 300×280.
- Cát đáy, rong lắc lư, bọt khí; ánh sáng theo giờ (ngày sáng, chiều tối xanh tím, đêm cá ngủ:
  đứng yên, khẽ vẫy vây).
- **🍤 Cho ăn** (nút góc hoặc bấm mặt nước): viên thức ăn chìm từ chỗ bấm, cá bơi tới đớp. Mỗi ngày
  tính một lần "đã cho ăn"; bấm thêm vẫn rơi thức ăn để chơi nhưng không cộng.
- Gõ kính → cá giật mình tản ra. Rê chuột lên cá → tên + số ngày tuổi.
- Bấm đúp → cửa sổ quản lý. Chuột phải: gỡ ghim, 📍 luôn nổi, đổi cỡ. Skin widget (`data-skin`)
  áp lên khung / viền bể; nước và cá giữ màu riêng.

**Cửa sổ "🐠 Bể cá"** (`aquarium`, 726×475, `zoom .66` như arcade / collection), 3 tab:
- *Trong bể:* cá đang thả (**tối đa 8 con**), đổi tên, vớt ra bể chờ.
- *Bể chờ:* loài đã sở hữu, thả vào bể (**mỗi loài tối đa 3 con**).
- *Trang trí:* chọn nền bể + tối đa 4 vật trang trí vào 4 ô cố định ở đáy (chưa kéo thả tự do).

**Lối vào:** menu tròn 💞 → 🐠 Bể cá; tray "📌 Ghim bể cá"; Cài đặt → 🧩 Widget; tab mới trong
Bộ sưu tập.

### 18.3 Catalog (`collection.rs`)

`Cat` thêm **Fish** và **Tank** (nền + vật trang trí). Giá bảng v2: Thường 600 · Hiếm 1500 · Sử thi 3000.

| id | Hạng | Ghi chú |
|---|---|---|
| `fish.goldfish` | mặc định (0) | bể mới có sẵn 2 con |
| `fish.neon` · `fish.guppy` · `fish.molly` | Thường | nhỏ, bơi đàn |
| `fish.betta` · `fish.angel` · `fish.clown` | Hiếm | vây dài, hoa văn |
| `fish.koi` · `fish.miu` (tiên cá Miu tai mèo, thiết kế riêng) | Sử thi | lớn, bơi chậm |
| `tank.fresh` | mặc định | nền nước ngọt |
| `tank.reef` · `tank.glow` | Hiếm | nền rạn san hô · đêm phát sáng |
| `tank.castle` · `tank.chest` · `tank.coral` · `tank.bubbler` | Thường | vật trang trí |

**Gacha:** ở v0.12.0 món `fish.*` / `tank.*` **chưa vào pool** Candy Capsule (lọc theo `Cat` trong
`gacha.rs`, có test), chỉ đổi thẳng. Đưa vào pool để sau (18.7).

Test: mỗi nhóm Fish / Tank đúng một món giá 0 (mở rộng test sẵn có); mọi `fish.*` có shape trong
`aquarium-core.js`, mọi `tank.*` có cách vẽ (đọc chéo như test skin ↔ `skins.css`); pool gacha
không chứa Fish / Tank.

### 18.4 Kiến trúc

```
src-tauri/src/
  aquarium.rs       (mới, thuần + test) model, cho ăn, lớn, thả / vớt, đổi tên, view_json
  aquarium_pin.rs   (mới) Spec thứ 5 cho pin_widget, broadcast "aquarium-data", pause / resume
  collection.rs     Cat::Fish / Cat::Tank + catalog; changed() → aquarium_pin::broadcast
  gacha.rs          lọc Fish / Tank khỏi pool
  store.rs          aquarium.json (khuôn update_bond: lock, hỏng → mặc định, PartialEq không ghi thừa)
  lines.rs          FishNew {fish}, FishGrown {fish}, FishFed: vi/ja/en, ≥ 2 biến thể
  windows.rs        open_aquarium (dựng lười, đóng là huỷ)
app/
  aquarium-pin.html + js/aquarium-pin.js   canvas + vòng vẽ
  aquarium.html + js/aquarium.js           cửa sổ quản lý
  js/aquarium-core.js (+ .test.js)          thuần: bơi, thức ăn, shape loài, ánh sáng theo giờ
  js/strings/{vi,ja,en}                     khoá i18n đủ 3 tiếng cùng lúc
```

**`aquarium.json`** (file riêng, không trong Settings):
```rust
pub struct Aquarium {            // mọi trường #[serde(default)]
    pub fish: Vec<Fish>,         // trong bể, ≤ 8
    pub stored: Vec<Fish>,       // bể chờ
    pub tank: String,            // mặc định "tank.fresh"
    pub decor: [Option<String>; 4],
    pub last_fed: Option<Day>,
    pub next_uid: u32,
    pub starter: bool,           // đã tặng 2 cá vàng
}
pub struct Fish { pub uid: u32, pub species: String, pub name: String, pub born: Day, pub fed_days: u32 }
```

**Hàm thuần (`aquarium.rs`):**
- `ensure_starter(&mut a, today)`: 2 cá vàng, đúng một lần.
- `feed(&mut a, today) -> Feed::{Fed { grew: Vec<u32> }, Already}`: mỗi ngày cộng `fed_days` của
  cá trong bể đúng một lần.
- `stage(fed_days)`: bé (0) → nhỡ (5) → lớn (15); vẽ ×0.6 / ×0.8 / ×1.0.
- `add(species) / store(uid) / release(uid)` →
  `Result<_, AqError{NotOwned|TankFull|SpeciesLimit|NotFound}>`.
- `rename(uid, s)`, `set_tank(id)`, `set_decor(slot, id)` (kiểm sở hữu + đúng nhóm).
- `view_json`: loài lạ / chưa sở hữu thì **ẩn, không xoá khỏi file** (catalog đổi id không mất cá).

**Mô phỏng (`aquarium-core.js`, `rand` truyền vào):** `step(fish, dt, bounds, food, rng)` (lang
thang, tránh thành, loài bơi đàn đi theo nhau, đuổi thức ăn, giới hạn tốc độ theo loài, quay đầu
mượt), `dropFood(x)`, `sinkFood(dt)`, `scatter(point)`, `speciesShape(id, stage, light)`,
`lightAt(hour)`. Test: cá không ra ngoài `bounds` sau 10.000 bước; thức ăn chìm tới đáy rồi mất;
rng cố định → kết quả cố định; mọi loài trong catalog có shape.

**Luồng:** Rust giữ trạng thái, `emit_to("pin-aquarium", "aquarium-data", view)` khi đổi (cho ăn,
thả cá, đổi skin / nền); widget chỉ vẽ + gọi lệnh. Lệnh: `aquarium_get`, `aquarium_feed`,
`aquarium_add{species}`, `aquarium_store{uid}`, `aquarium_rename{uid,name}`,
`aquarium_set_tank{id}`, `aquarium_set_decor{slot,id}`, `open_aquarium`. Không gọi mạng → **CSP
không đổi**.

**Nơi phải đăng ký** (registry A5 chưa có): `pin_widget::specs()` (4 → 5), `commands::widget_spec`
/ `widgets_status`, `Settings.aquarium_pin: PinState`, Cài đặt (`settings.html` + `WIDGETS`), menu
tròn (`interaction.js` + `main.rs`), tray (`tray_text.rs`), `capabilities/default.json` thêm
`"aquarium"` (`pin-aquarium` đã khớp `pin-*`), test `pins::id_from_label("pin-aquarium")` = None,
test lại `tidy_positions` với 5 widget.

### 18.5 Pet phản ứng (v0.12.0)

- Mở khoá cá mới → Miu nói ngay (`FishNew {fish}`, cùng đường `ItemUnlocked`).
- Cá lên cỡ "lớn" → một câu khen (`FishGrown`), qua trọng tài (`quiet_gap_min`, DND, Tập trung,
  toàn màn hình).
- Cho ăn lúc pet đang hiện → `happy` ngắn + `FishFed` (tối đa 1 câu/ngày).
- Biến xưng hô như mọi câu; `every_key_has_all_languages` phủ key mới.

### 18.6 Các phase

| Phase | Nội dung |
|---|---|
| **27** Nền | `aquarium.rs` + `aquarium.json` + test; `aquarium-core.js` + test; widget (vẽ, bơi, cho ăn, ngày/đêm, 2 cỡ, pause, huỷ khi gỡ ghim); 2 cá vàng; đăng ký widget |
| **28** Sưu tập | `Cat::Fish/Tank` + catalog; lọc khỏi gacha; tab Bộ sưu tập; cửa sổ quản lý; skin lên khung bể; lớn theo ngày cho ăn; câu thoại 18.5 |

**Phase 27 đã code (2026-11-05, chưa thử GUI):** `aquarium.rs`, `aquarium_pin.rs` (Spec thứ 5,
slot 6, vòng nền 2 giây chỉ chạy khi widget hiện → `aquarium-pause`), `store::load_aquarium` /
`update_aquarium`, `Settings.aquarium_pin` + `aquarium_big`, lệnh `aquarium_get` / `aquarium_feed`
/ `aquarium_size`; `aquarium-pin.html` + `js/aquarium-pin.js` (canvas, rAF ~30 fps khi rê chuột,
hẹn giờ 10 fps lúc khác, pagehide thả canvas), `js/aquarium-core.js` + test (shape đủ 9 loài, test
đọc chéo `aquarium::SPECIES`); tray, menu tròn 🧩 → 🐠, Cài đặt → 🧩 Widget. Khác plan: bấm lòng bể
thả thức ăn, bấm trúng cá / cát là gõ kính (chưa có bấm đúp, cửa sổ quản lý thuộc Phase 28).

**Phase 28 đã code (2026-11-05, chưa thử GUI):** `Category::Fish / TankBg / TankDeco` (mã
`fish` / `tank_bg` / `tank_deco`, `Category::aquarium()`), 16 món (id cá = asset = id loài;
`tank.*`; `tdeco.*`), `Collection.tank_bg` chọn như skin, `gacha::pool()` lọc đồ bể cá (có
test). `aquarium.rs`: bể chờ (`stored`), `add` (giới hạn loài tính cả bể chờ), `to_storage` /
`to_tank`, `rename`, `set_decor` (`decor: Vec<String>` để file sai độ dài không làm mất cá), mã
lỗi `aq_*`. Cửa sổ `aquarium` (LAZY, đóng là huỷ): bể chạy ~20 fps + 3 tab Trong bể / Bể chờ /
Trang trí; mở bằng bấm đúp / nút 🗂 trên widget. `js/aquarium-draw.js` (vẽ chung cho widget,
cửa sổ, thẻ Bộ sưu tập; test vẽ bằng canvas giả), lệnh `open_collection_tab`. Câu `FishFed` /
`FishGrown` nói ngay khi cho ăn (người dùng bấm, không qua trọng tài). Khác plan: mua cá thì tự
thả một con nếu còn chỗ; câu "cá mới" dùng lại `ItemUnlocked`; vật trang trí đặt bằng ô chọn
(4 ô cố định), chưa kéo thả.

Cả hai **ship chung ở v0.12.0** (bản minor, người dùng chốt). **Chuẩn bị phát hành 2026-11-05**,
kèm bể cá full (18.10), ảnh cá cho 7 loài (người dùng tạo bằng ChatGPT, ghi ở ASSETS-LICENSE.md),
và ba sửa hiệu năng ở 15.4 (pet 30/60 fps, pet ẩn dừng vẽ, trang trí widget). Bump `package.json`,
`package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`; CHANGELOG mục [0.12.0].

### 18.7 Để sau

- ✅ (2026-11-11) Đói (2 ngày không ăn → hơi đói ×0.8 tốc độ, 4 ngày → đói ×0.55, Miu nhắc tối
  đa 1 lần/ngày khi bể đang ghim / full, `Kind::Fish`; công tắc `fish_hunger`); vẫn không chết,
  không bỏ đi, không nhỏ lại. Chưa có "tâm trạng" riêng.
- Fish / Tank vào pool Candy Capsule, kèm ưu tiên loài chưa có để bộ nhân vật không bị loãng.
- ✅ (2026-11-11) Nhiệm vụ phụ "cho cá ăn" (`quests::record_fish`, `fish1`): đếm riêng, không qua
  điểm thân thiết nên cho ăn không tự ra kẹo (18.1); không tính vào "xong cả 3".
- Cá bơi tự do dọc mép taskbar (lớp phủ); đưa sang Anna App; tiếng bọt nước; kéo thả trang trí.

### 18.8 Rủi ro & kiểm thử bằng tay

**Rủi ro:** thêm một canvas chạy liên tục (ngưỡng **< 1% CPU lúc nhàn**, đo như 15.4); WebView2 bị
che vẫn vẽ (chỉ hạ nhịp khi thu nhỏ) → dựa vào tín hiệu Rust; Win+D che widget (C4); `specs()` đổi
cỡ mảng kéo theo mọi chỗ lặp.

**Thử bằng tay:**
- Ghim → Task Manager (cột GPU / bộ nhớ GPU) thấy app tăng; **gỡ ghim → về như trước khi ghim**,
  không còn tiến trình renderer của bể. Ghim / gỡ 10 lần không tăng dần.
- Kéo, tắt app, mở lại: đúng chỗ, cá còn; rút màn phụ → về màn chính.
- Cho ăn: thức ăn chìm, cá đuổi; bấm lần 2 trong ngày không cộng; sang ngày sau thì cộng.
- Video toàn màn hình / rời máy: vòng vẽ dừng (CPU về mức nền).
- Bật reduced motion của Windows: bơi chậm, không tản.
- Xoá / làm hỏng `aquarium.json`: app vẫn chạy, có bể mặc định.
- Mua cá → hiện ở bể chờ; thả con thứ 9 → "bể đầy"; con thứ 4 cùng loài → báo giới hạn loài.
- Quay Candy Capsule 50 lượt: không ra cá / đồ bể.

### 18.10 🐠 Bể cá full (thêm vào v0.12.0, code 2026-11-05, đang thử GUI)

Người dùng chốt: cá bơi **trên hình nền, sau mọi cửa sổ**, đúng đàn cá trong bể, **chỉ màn
hình chính**, bật full thì widget ẩn (tắt full thì hiện lại nếu trước đó đang ghim).

- `aquarium_full.rs`: gửi `0x052C` tới `Progman` → Explorer tạo `WorkerW` giữa hình nền và icon
  (Windows 11 24H2+: `WorkerW` là con của `Progman`; bản cũ: `WorkerW` cấp cao sau `WorkerW`
  chứa `SHELLDLL_DefView`), `SetParent` cửa sổ `aqfull` vào đó, kiểm lại `GetParent`. Không gắn
  được → báo lỗi, không lưu. Vòng 2 giây: Explorer khởi động lại → gắn lại; dừng vẽ khi cửa sổ
  foreground che kín màn hình chính (`covers`, có test), toàn màn hình, rời máy, khoá máy.
- `aquarium-full.html` / `js/aquarium-full.js`: nền trong suốt, chỉ cá + bọt + thức ăn
  (`AquariumDraw.drawSwimmers`), ~15 khung/giây, cá ×(cao màn hình / 400). Không nhận chuột (nằm
  dưới icon desktop): cho ăn từ cửa sổ quản lý → Rust phát `aquarium-food`.
- Bật / tắt: nút ⛶ trên widget, nút trong cửa sổ Bể cá, Cài đặt → 🧩 Widget; đang full thì
  menu tròn 🧩 → 🐠 và tray "Ghim / gỡ bể cá" = thu cá về bể (widget hiện lại).
- **Tương tác** (bể nằm dưới icon nên không nhận chuột): hook chuột có sẵn (`selection.rs`)
  báo cú bấm (không phải kéo) → `aquarium_full::on_click` đẩy vào hàng đợi; luồng riêng kiểm
  `WindowFromPoint` là lớp desktop + MSAA `AccessibleObjectFromPoint` child id = 0 (chỗ trống,
  không phải icon) → `aquarium-click`. Trúng cá → cá giật mình; không → thức ăn rơi đúng chỗ bấm,
  lần đầu trong ngày tính là cho ăn (Miu nói). Rê chuột: luồng `cursor-pos` gửi thêm
  `aquarium-cursor` (chạy cả khi tắt nhìn theo chuột), trang vẽ nhãn tên cá cạnh con trỏ. Chỉ
  nghe chuột khi bể đang được vẽ (`RENDERING`). Chỉ dùng toạ độ.
- **Đã thử thật (2026-11-05, Windows 11 build 26300):** gắn được, nền trong suốt lộ hình nền,
  icon nằm trên cá. Hai bẫy đã gặp: (1) kiểm gắn bằng `GetParent` sai với cửa sổ `WS_POPUP`
  (trả owner) → dùng `GetAncestor(GA_PARENT)`; (2) cửa sổ còn `WS_EX_LAYERED` (Tauri bật cho xuyên
  chuột) thì Windows không đưa lên màn hình dù trang vẫn vẽ (`PrintWindow` thấy cá) → bỏ cờ sau
  khi gắn, vòng nền bỏ lại nếu bị bật lại. **Còn phải thử:** đổi hình nền, Explorer khởi động
  lại, DPI ≠ 100%, máy chỉ một màn hình.

### 18.9 Đã chốt với người dùng (2026-11-05)

1. **Widget trước**; gỡ widget phải giải phóng GPU.
2. Cá **không chết, không bỏ đi**; cơ chế đói làm sau.
3. Cá **có vào gacha**, nhưng làm sau.
4. Bể tối đa **8 con**, mỗi loài tối đa **3**.
5. Phát hành ở **v0.12.0**.

## 19. 🖼 Hình nền desktop (code 2026-11-23, chưa thử GUI)

Người dùng chốt (2026-11-23): nguồn ảnh = file trên máy, thư mục + tự xoay vòng, bộ ảnh có sẵn,
Google Drive, video ngắn (hình nền động). Nút đặt ở **Cài đặt** (mục 🖼 Hình nền). Chỉ bản
Tauri, Anna App giữ nguyên (chạy trong trình duyệt, không đổi được hình nền máy).

- `wallpaper.rs`: Windows dùng COM `IDesktopWallpaper` (`SetPosition` + `SetWallpaper` cho mọi
  màn hình) trên luồng riêng, rồi **đọc lại** `GetWallpaper` của màn hình đầu: khác đường dẫn →
  báo lỗi (máy bị khoá đổi hình nền). macOS: `osascript` System Events (bỏ qua kiểu hiển thị).
  Hàm thuần có test: `fit_code`, `sorted_images`, `next_image` (ngẫu nhiên không lặp ảnh đang
  đặt), `due`, `drive_link`, `folder_file_ids`, `sniff`, `parse_range`, `safe_name`.
  Test `live_reapply_current_wallpaper` (`--ignored`) đặt lại đúng hình nền đang có rồi đọc lại.
- Xoay vòng: luồng 30 giây, `due(last_change, now, interval_min)`; lỗi ghi `last_error` (Cài đặt
  hiện) và chờ hết chu kỳ mới thử lại. Chọn ảnh lẻ / ảnh vẽ sẵn = tắt xoay vòng.
- Bộ vẽ sẵn: `js/wallpaper-art.js` vẽ bằng canvas đúng độ phân giải màn hình (6 cảnh, có hạt
  giống nên vẽ lại y hệt), gửi PNG base64 → lưu `<app_data>/wallpapers/builtin/<id>.png`. Không
  kèm file ảnh nào nên không vướng bản quyền.
- Google Drive (không cần API key): file → `drive.usercontent.google.com/download?id=…&confirm=t`,
  nhận dạng loại bằng byte đầu (Drive không cho tên file); trả về HTML = link chưa công khai.
  Thư mục → đọc `embeddedfolderview?id=…` (trang không chính thức, Google đổi là hỏng), tải tối
  đa 40 ảnh vào `wallpapers/drive-<id>/`, xoá ảnh không còn trong thư mục, rồi xoay vòng.
  Giới hạn: ảnh 40 MB, video 300 MB.
- `wallpaper_live.rs` (🎬, chỉ Windows): cửa sổ `wallvid` gắn vào WorkerW như bể cá full (dùng
  chung `aquarium_full::win`), nên **hai thứ loại trừ nhau** (bật cái này tắt cái kia). Video phát
  qua giao thức `wallmedia://` (chỉ phục vụ đúng ảnh / video trong cài đặt, có Range 2 MB/khúc).
  Dừng khi cửa sổ che kín desktop, toàn màn hình, khoá máy, rời máy; video mất file → tự tắt + báo.
- **Còn phải thử GUI:** đặt ảnh / kiểu hiển thị, xoay vòng thật, ảnh vẽ sẵn ở 4K + DPI 150%,
  link Drive file / thư mục / link riêng tư, video MP4 H.264 + WebM (loop, pause khi phóng to cửa
  sổ), Explorer khởi động lại khi đang bật video, chuyển qua lại với bể cá full, bản macOS build.

## 20. 📸 Chụp màn hình (Phase 29–30; đợt 1–2 ship ở v0.12.10, đợt 3 ở v0.12.11: mục 20.7)

Người dùng chốt (2026-11-26): thêm công cụ chụp vùng màn hình kiểu "đóng băng màn hình → kéo
khoanh vùng → vẽ chú thích → chép / lưu" ngay trong app, làm hai đợt. Đợt 1 là lõi chụp + vẽ;
đợt 2 là phần chỉ app này có (đọc chữ trong ảnh rồi dịch, ghim ảnh lên desktop).

### 20.1 Nguyên tắc (chốt trước khi làm)

- **Không gửi ảnh đi đâu cả.** Không có nút upload lấy link: ảnh chụp màn hình rất dễ chứa
  thông tin nhạy cảm. Ảnh chỉ nằm trong RAM cho tới khi người dùng bấm chép hoặc lưu.
- **Không tốn RAM khi không dùng.** Cửa sổ chụp `shot` dựng lúc bấm, đóng là huỷ (như các bảng
  LAZY); khung hình gốc bỏ khỏi RAM ngay khi đóng. Đổi lại lớp phủ hiện chậm hơn công cụ dựng
  sẵn khoảng nửa giây, nhưng ảnh vẫn là đúng khoảnh khắc bấm phím vì chụp **trước** khi dựng.
- **Chỉ Windows.** macOS cần quyền Ghi màn hình và chưa có máy thử: phím tắt không đăng ký, mục
  menu ẩn, Cài đặt ghi rõ "chỉ Windows".
- **Phím mặc định:** `PrintScreen` từ v0.12.13 (ai còn để `Ctrl+Alt+X` thì tự chuyển một lần; Windows đang dành phím cho Snipping Tool thì Cài đặt báo). Trước đó là `Ctrl+Alt+X` (KHÔNG dùng `Ctrl+Alt+A`: đó là phím chụp của Zalo, Zalo chạy trước thì giữ mất phím và người dùng tưởng công cụ của mình hỏng), đổi được trong Cài đặt (gõ
  `PrintScreen` nếu muốn giống Lightshot; trống = tắt). Đăng ký thất bại thì Cài đặt báo, không im lặng.
- **Logic tính toán là hàm thuần có test** (`app/js/shot-core.js`, phần thuần của `shot.rs`);
  `shot.js` chỉ nối sự kiện chuột / phím với canvas.

### 20.2 Người dùng thấy gì (đợt 1)

1. Bấm `PrintScreen`, hoặc khay → *📸 Chụp màn hình*, hoặc menu tròn của pet → 🧩 Tiện ích → 📸.
2. Màn hình **đang chứa con trỏ** đứng hình và tối đi. Kéo chuột để khoanh vùng: vùng chọn sáng
   lên, có nhãn kích thước `rộng × cao` (pixel thật).
3. Chỉnh vùng: kéo 8 tay nắm để đổi cỡ, kéo bên trong để dời, kéo ra ngoài vùng để khoanh lại.
4. Thanh công cụ bám dưới vùng chọn (hết chỗ thì lên trên, hết nữa thì vào trong):
   ✏️ bút · ╱ đường thẳng · ➡️ mũi tên · ▭ khung chữ nhật · 🖍️ bút dạ quang · 🔤 chữ ·
   🎨 màu (6 màu) · ↩️ hoàn tác · (giữ Shift khi kéo đường thẳng / mũi tên: ngang, dọc, chéo 45°;
   lăn chuột lên / xuống: nét dày lên / mỏng đi qua 8 nấc, chữ to / nhỏ theo)
   📋 chép · 💾 lưu · ✕ đóng.
5. Phím: `Ctrl+C` chép rồi đóng · `Ctrl+S` lưu (hộp Lưu file, tên sẵn
   `Screenshot_YYYY-MM-DD_HH-mm-ss.png`) rồi đóng · `Ctrl+Z` hoàn tác · `Esc` huỷ.
6. Chép / lưu lỗi thì lớp phủ **không đóng** và hiện lý do ngay trên thanh công cụ.

Giới hạn đợt 1 (ghi rõ để khỏi hiểu nhầm): mỗi lần chụp một màn hình (màn có con trỏ), không
khoanh vắt qua hai màn hình; không chụp con trỏ chuột; chữ chú thích một dòng, một cỡ.

### 20.3 Kiến trúc

```
phím tắt / khay / menu pet
        │
        ▼
shot::start ──(luồng riêng)── GDI BitBlt màn hình có con trỏ ──► FRAME (BMP 24-bit trong RAM)
        │
        ▼
lấy cửa sổ "shot" dựng sẵn (shot::warm; trong suốt, không viền, luôn nổi), đặt phủ kín màn
hình đó, hiện nhưng còn "che" (DWM cloak), phát "shot-go" kèm cỡ ảnh
        │
        ▼
shot.js: vẽ lớp tối → shot_ready (focus) → vẽ xong → shot_reveal (lên trên cùng + bỏ che)
        │   rồi mới invoke shot_frame → byte thô của BMP → Blob → <img src="blob:…"> nằm dưới
        │
   kéo vùng / vẽ   (shot-core.js: hình học thuần)
        │
        ├─ 📋 canvas (vùng cắt + nét vẽ) → PNG base64 → shot_copy → giải PNG → arboard::set_image → đọc lại kiểm cỡ
        ├─ 💾 PNG base64 → shot_save → hộp Lưu file (cha = cửa sổ shot) → ghi file
        └─ ✕ / Esc → shot_close → ẩn cửa sổ, xoá FRAME, nạp lại trang để chờ lần sau
```

- **`src-tauri/src/shot.rs`** (mới)
  - Phím tắt: `register` / `status` / `is_shortcut` theo đúng khuôn `launcher.rs`; `main.rs`
    gọi lại `shot::register` sau `unregister_all` của phím bắt chữ.
  - `start(app, delay_ms)`: bỏ qua nếu đang chụp (`ACTIVE`); mở từ menu thì chờ 250 ms cho menu
    kịp đóng. Chụp bằng GDI (`BitBlt` + `GetDIBits` 24-bit top-down, không có byte alpha), ghép
    header BMP: WebView2 đọc BMP trực tiếp nên **không cần thêm crate mã hoá ảnh**.
  - `take_frame` (lệnh `shot_frame`): trả khung hình dạng byte thô qua IPC, **một lần**, rồi
    bỏ khỏi RAM phía Rust. Không dùng giao thức riêng kiểu `wallmedia://`: ảnh từ nguồn khác
    làm canvas bị khoá (tainted) nên không xuất PNG được, còn Blob thì cùng nguồn với trang.
  - Bộ canh giờ 8 giây: trang không gọi `shot_ready` (ảnh hỏng, JS lỗi) thì tự dọn, để
    `ACTIVE` không kẹt và phím tắt không thành vô dụng.
  - `copy(png)`: `tauri::image::Image::from_bytes` (đã có sẵn nhờ feature `image-png`) → RGBA →
    `arboard::set_image`, rồi **đọc lại** clipboard kiểm rộng × cao (arboard nuốt lỗi).
  - `save(png)`: `tauri-plugin-dialog` (đã có) `blocking_save_file`, ghi file, trả đường dẫn.
  - `close`: ẩn ngay, xoá `FRAME`, nạp lại trang. Trang hỏng hoặc đã tắt phím tắt thì huỷ cửa
    sổ ở luồng riêng (huỷ trên main thread làm treo WebView2).
  - **Độ trễ** (đo trên màn 1920×1080, từ lúc gọi `start` tới khi màn hình đổi): dựng cửa sổ lúc
    bấm phím ~440–480 ms + ~90 ms hiệu ứng phóng to; dựng sẵn + lớp tối trước ảnh ~90–180 ms,
    một bước. Nền trang phải trong suốt: để đen thì thỉnh thoảng lọt một khung đen.
  - Hàm thuần có test: `bmp_header`, `bmp_stride`, `png_from_data_url` (kiểm tiền tố,
    chữ ký PNG, trần 60 MB), `monitor_at` (màn hình chứa điểm, rơi về màn đầu), `safe_name`.
    Test `live_capture_fills_a_bmp_of_the_right_size` (`--ignored`) chụp thật 200×100 pixel.
- **`app/shot.html` + `app/js/shot.js`** (mới): `<img>` nền + một `<canvas>` phủ (vẽ lớp tối có
  lỗ, viền, tay nắm, nét chú thích). Mọi toạ độ lưu theo **pixel ảnh** (pixel thật của màn
  hình), đổi từ CSS px bằng `ảnh.naturalWidth / innerWidth`, nên DPI 125% / 150% vẫn xuất đúng
  từng pixel. Xuất: canvas ngoài màn hình cỡ vùng chọn, vẽ phần ảnh cắt rồi vẽ lại nét chú thích.
- **`app/js/shot-core.js`** (mới, thuần, có test): `normRect`, `clampRect`, `hitTest` (tay nắm /
  trong / ngoài), `dragRect` (dời + đổi cỡ, kẹp trong ảnh, lật khi kéo qua cạnh đối diện),
  `toolbarPos`, `arrowHead`, `fileName`, `cursorFor`. Thêm `Ctrl+A` = chọn cả màn hình.
- **Nối dây**
  - `store.rs`: `shot_hotkey` (mặc định `PrintScreen`). `commands.rs`: `settings_set` đăng ký
    lại + trả lỗi nếu phím không nhận; lệnh `shot_start` (nút "Chụp ngay" ở Cài đặt),
    `shot_frame`, `shot_ready`, `shot_reveal`, `shot_copy`, `shot_save`, `shot_close`, `shot_status`.
  - `selection.rs`: hook chuột **không** xếp hàng bắt chữ khi `shot::active()`; nếu không, cú
    kéo khoanh vùng bị coi là bôi đen và app tự gửi Ctrl+C vào lớp phủ (= chép rồi đóng ngay).
  - `main.rs`: handler phím tắt, mục khay, lệnh pet `openShot`, nhánh `CloseRequested` riêng
    cho `shot` (Alt+F4 = huỷ chụp).
  - `capabilities/default.json`: thêm cửa sổ `shot`. CSP không đổi (`img-src` đã có `blob:`).
  - `Cargo.toml`: `windows-sys` thêm `Win32_Graphics_Gdi`.
  - Chữ: `strings/misc.js` (lớp phủ), `strings/settings.js`, `strings/pet.js`, `tray_text.rs`,
    đủ vi / ja / en. README ×3 + CHANGELOG.

### 20.4 Các bước đợt 1 (Phase 29; mỗi bước `cargo test` + `npm test` xanh)

1. `shot-core.js` + test (hình học, chỗ đặt thanh công cụ, tên file).
2. `shot.rs`: chụp GDI, BMP, giao thức, phím tắt, copy / save / close + test hàm thuần.
3. `shot.html` + `shot.js`: khoanh vùng, tay nắm, thanh công cụ, 4 công cụ vẽ, hoàn tác, phím tắt.
4. Nối dây: store, commands, main (phím, khay, pet), selection, CSP, capability, Cài đặt.
5. Chữ 3 ngôn ngữ, README, CHANGELOG.
6. Thử GUI theo 20.6 rồi mới phát hành.

### 20.5 Đợt 2 (Phase 30; code 2026-11-26, chưa thử GUI)

Ba nút mới trên thanh công cụ của lớp phủ: 🌐 dịch chữ trong ảnh · 📄 chép chữ trong ảnh ·
📌 ghim ảnh lên màn hình.

- **`ocr.rs`** (mới): `Windows.Media.Ocr`, chạy trên máy, không gửi ảnh đi đâu.
  - `languages()` = các gói OCR Windows đã cài; `recognize(bgra, w, h, lang)` đọc chữ. `lang`
    rỗng = thử **mọi** bộ đọc đã cài rồi `pick_best` (điểm = số chữ / số, chữ ngoài ASCII tính
    gấp đôi), vì bộ đọc sai ngôn ngữ trả về chữ rác chứ không báo lỗi.
  - Tiếng Nhật / Trung: Windows tách từng chữ thành một "từ", `join_line` ghép lại không chèn
    dấu cách.
  - Mã lỗi cho giao diện: `noocr` (chưa cài gói nào), `notext`, `image` (quá 10000 px), `ocr`.
  - Test thuần: `join_line`, `score`, `pick_best`, `clean_lang`. Test thật (`--ignored`):
    `live_blank_image_has_no_text`, và `shot::live_ocr_reads_text_from_a_png` (đặt
    `DC_OCR_PNG` + `DC_OCR_EXPECT`; đã chạy 2026-11-26 với ảnh chữ Anh, đọc đúng nguyên văn).
- **Ảnh đưa cho OCR** là vùng cắt **không kèm nét vẽ**, phóng gấp đôi khi vùng nhỏ
  (`ShotCore.ocrScale`): chữ giao diện ở DPI 100% chỉ cao ~10 px, để nguyên thì đọc sai nhiều.
- **🌐 Dịch**: `shot_ocr(action = "translate")` → `selection::set_ocr_selection` đặt chữ đọc
  được làm "đoạn đã chọn" (nguồn `ocr`, không có đích dán đè) → mở cửa sổ dịch nhanh ở chỗ
  con trỏ. Dùng lại nguyên luồng dịch cũ, kể cả nút 👁 xem / chép chữ gốc.
- **📄 Chép chữ**: `shot_ocr(action = "copy")` → clipboard (đọc lại để kiểm) → đóng lớp phủ.
- **📌 Ghim** (`shot.rs`, mục "Ghim ảnh"): cửa sổ `shotpin-<n>` không viền, luôn nổi, đặt đúng
  toạ độ vùng vừa chụp (`ORIGIN` của màn hình + vùng chọn), trang `shot-pin.html` lấy PNG qua
  `shotpin_image`. Kéo để dời, rê chuột hiện 📋 (chép lại) / ✕, bấm đúp hoặc Esc để gỡ.
  Tối đa 5 ảnh (mỗi ảnh một tiến trình WebView2). **Ghim như tờ note** (người dùng yêu cầu
  2026-11-26): ảnh lưu ở `<app_data>/shot-pins/<id>.png`, vị trí trong `index.json` (ghi file
  tạm rồi đổi tên), `restore_pins` hiện lại lúc mở app; kéo đi thì 400 ms sau ghi vị trí mới;
  gỡ ghim mới xoá file. Ảnh nằm ngoài mọi màn hình (rút màn phụ) thì `pin_place` kéo về màn đầu.
  Lưu ý riêng tư: ảnh ghim nằm trên đĩa dạng PNG thường cho tới khi gỡ.
- **Cài đặt**: ô chọn "Ngôn ngữ đọc chữ trong ảnh" (tự chọn / từng gói đã cài, lệnh
  `shot_ocr_langs`) kèm dòng ghi máy đang cài gói nào và cách thêm ngôn ngữ trong Windows.
- **Giới hạn đã biết:** đọc được ngôn ngữ nào là do Windows cài gói OCR nào (máy dev chỉ có
  en-US, nên chưa thử được tiếng Nhật); chữ viết tay / chữ cách điệu đọc kém.
- **Để sau:** ✅ (2026-12-05, mục 20.7) đọc chữ bằng mô hình AI, làm mờ vùng nhạy cảm, đánh
  số bước. Còn: lưu nhanh không hỏi; khoanh vắt qua nhiều màn hình.

### 20.7 Đợt 3 (code 2026-12-05, ship ở v0.12.11; người dùng đã thử một phần GUI)

**🤖 Đọc chữ bằng AI** (gỡ giới hạn "chỉ đọc được ngôn ngữ Windows đã cài gói OCR"):

- Cài đặt `shot_ocr_ai`: `ask` (mặc định) | `always` | `never`. `ocr::ai_mode(setting, has_key)`
  trả `never` khi chưa có key / chưa đăng nhập. Lớp phủ hỏi `shot_ai_mode` lúc mở.
- `ask`: Windows đọc trước; lỗi `noocr` / `notext` / `ocr` thì dòng báo lỗi có thêm nút
  "🤖 Đọc bằng AI" (`ShotCore.aiFallback`). **Ảnh chỉ rời máy sau cú bấm đó** (hoặc khi đã
  chọn `always`). `shot_ocr(engine = "ai")` kiểm lại Cài đặt phía Rust, trang không tự quyết.
- Đường gửi ảnh: `llm::complete_image` → Anthropic (khối `image` base64), Gemini
  (`inlineData`), ChatGPT (`codex::turn_input`: `{ type: "image", url: data URL }`, dạng lấy
  từ `codex app-server generate-json-schema` 0.163; ảnh không ghi ra đĩa, tool `view_image`
  vẫn tắt). Lời nhắc `ocr::AI_SYSTEM`: chép nguyên văn, không dịch; không có chữ thì trả
  `[NO_TEXT]` → `clean_ai_text` → `notext`.
- Ảnh gửi đi: `ShotCore.aiScale` (vùng nhỏ ×2, cạnh dài tối đa 2000 px), thu nhỏ dần tới khi
  PNG ≤ ~3,5 MB (`AI_MAX_CHARS` / `ocr::AI_IMAGE_MAX`, theo trần 5 MB mỗi ảnh của Anthropic);
  không vừa thì `big`.
- Lỗi của nhà cung cấp về dạng `ai:<lý do>`, lớp phủ hiện nguyên lý do (`shot.err.ai`).
- AI đọc mất vài giây: `shot::still_open(run)` (`CLOSED_RUN`) bỏ kết quả nếu người dùng đã
  bấm Esc hoặc chụp lần khác, không chép đè clipboard / bật cửa sổ dịch.
- **Windows OCR sai ngôn ngữ không báo lỗi mà trả chữ rác** (thấy thật 2026-12-05: ảnh chữ
  Nhật, máy chỉ có gói en-US → cửa sổ dịch nhận một mớ ký tự Latin), nên nút mời ở trên không
  đủ. Thêm hai đường: (1) nút **🤖 trên thanh công cụ** của lớp phủ (chỉ hiện ở `ask`): bấm
  là đọc bằng AI rồi mở cửa sổ dịch (bản đầu là công tắc bật / tắt cho 🌐 / 📄, người dùng bấm
  không thấy gì xảy ra nên đổi thành nút hành động); (2) nút **🤖 trong cửa sổ dịch
  nhanh**: `shot_ocr` giữ ảnh Windows vừa đọc trong RAM (`shot::keep_reread`, gắn với `seq`
  của đoạn OCR, bỏ khi chụp lần mới / đã đọc lại / sau 10 phút), `get_selection` trả cờ
  `reread`, bấm thì `shot_reread_ai` gửi ảnh đó cho AI, `selection::replace_ocr_text` thay
  chữ rồi trang dịch lại. Chép chữ đọc bằng AI: bấm 🤖 rồi 👁 → 📋 ở cửa sổ dịch, hoặc chọn `always` để 📄 dùng AI.
- **Chặn chữ rác ngay ở lớp phủ (yêu cầu người dùng 2026-12-05):** `ocr::ink_coverage` đo tỉ
  lệ "mực" (pixel lệch nền > 60 mức sáng) nằm trong các ô chữ Windows trả về
  (`OcrWord::BoundingRect`, nới 2 px). Đo thật với gói en-US: chữ Anh 0,999, chữ Việt 0,983,
  chữ Nhật lẫn Latin 0,46–0,48. Dưới `COVERAGE_MIN` = 0,75 thì `shot_ocr` trả mã `lang`: lớp
  phủ ở lại, hiện hướng dẫn cài ngôn ngữ kèm tên các gói đang có và ba nút: mở
  `ms-settings:regionlanguage` (`shot_open_lang_settings`), "Đọc bằng AI" (nếu dùng được),
  "Vẫn dùng chữ Windows đọc được" (`force`). Nút cuối là lối thoát khi phép đo đoán sai:
  vùng chụp nhiều biểu tượng / hình vẽ / viền khung cũng là "mực ngoài ô chữ". Nút 🤖 trong
  cửa sổ dịch vẫn giữ cho ca dùng `force`.
- **Chưa chạy thật** với nhà cung cấp nào. Test thật cho ChatGPT: `codex_live_image`
  (`--ignored`, tốn hạn mức). Anthropic / Gemini chỉ có test dạng thân yêu cầu.

**▦ Làm mờ vùng nhạy cảm:** công cụ `blur`, kéo một hình chữ nhật. Vẽ bằng ô khảm lấy từ
**ảnh gốc** (`paintBlur`: thu vùng về lưới `mosaicGrid` rồi phóng lại không làm mịn); cạnh ô
`mosaicBlock` = 12–24 CSS px để chữ không đọc lại được. Vùng mờ có trong ảnh chép / lưu /
ghim **và cả ảnh đưa cho bộ đọc chữ** (`render(plain)` vẫn vẽ các nét `blur`), nên che rồi
thì AI cũng không thấy.

**① Đánh số bước:** công cụ `step`, mỗi cú bấm đặt một vòng số (`nextStep`), màu đang chọn,
số tự tương phản (`inkOn`), lăn chuột đổi cỡ, hoàn tác trả lại số.

**Thử bằng tay:** vùng chữ Nhật khi máy chỉ có gói en-US: (a) bấm 🤖 → cửa sổ dịch mở
đúng chữ Nhật; (b) bấm 🌐 → lớp phủ ở lại, hiện hướng dẫn cài ngôn ngữ + 3 nút (mở cài đặt Windows / AI /
vẫn dùng); "vẫn dùng" → cửa sổ dịch mở với chữ rác → 🤖 ở đó đọc lại đúng; (b2) vùng chữ Anh
/ Việt thường, và vùng chữ Anh có lẫn biểu tượng: KHÔNG được báo `lang`; (c) vùng không có chữ → báo lỗi kèm nút AI; cả 3 nhà cung cấp; `always` đọc thẳng; `never` / chưa có key không hiện
nút; Esc lúc AI đang đọc → không có gì bật lên sau đó; vùng 4K cả màn hình; làm mờ một ô mật
khẩu rồi 📋 / 💾 / 📌 / 🌐 (chữ trong vùng mờ không được đọc ra); màn 150%; số bước 1 → 12,
đổi màu trắng / vàng (số đen), Ctrl+Z.

**Còn để sau:** lưu nhanh không hỏi; khoanh vắt qua nhiều màn hình; kéo từ vòng số ra một
mũi tên.

### 20.8 Hình tròn + sticker (code 2026-12-25)

- `ellipse`: kéo như khung chữ nhật, Shift = tròn đều (`squareEnd`).
- Sticker: `app/media/shot/stickers/01…24.webp` (cạnh dài 256 px, ~27 KB mỗi hình), chỉ nạp ở lần mở bảng đầu tiên. Bấm chỗ
  trống = gắn, bấm vào cái đã gắn = kéo, lăn chuột = đổi cỡ (40–320 CSS px, độc lập với độ dày
  nét). Thêm hình: bỏ file số kế tiếp vào thư mục rồi sửa `STICKER_COUNT`.
- Sticker che chữ thì ảnh đưa cho bộ đọc chữ cũng bị che (`covers`), như `blur`.
- Hoàn tác bỏ nét cuối, không hoàn tác riêng việc dời / đổi cỡ.

### 20.6 Rủi ro & kiểm thử bằng tay

- **Cửa sổ luôn nổi khác đè lên lớp phủ** (pet, widget ghim, hiệu ứng thời tiết): lớp phủ dựng
  sau và được focus nên phải nằm trên; cần nhìn thật trên máy có bật đủ các widget.
- **BMP 32-bit trong WebView2**: nếu ảnh không nạp được (`img.onerror`) thì lớp phủ tự đóng và
  ghi log, không để màn hình đen phủ kín.
- **Khung hình 4K đi qua IPC** (33 MB byte thô): cần đo độ trễ thật từ lúc bấm phím tới lúc lớp
  phủ hiện; quá chậm thì cân nhắc dựng sẵn cửa sổ ẩn (đổi RAM lấy tốc độ).
- **Phím tắt trùng app khác**: Cài đặt phải hiện câu báo, và mục khay vẫn chụp được.
- Thử: màn hình 100% / 125% / 150%; hai màn hình khác DPI (chụp ở từng màn); màn 4K (ảnh 33 MB
  trong RAM, kéo vùng có mượt không); app toàn màn hình; dán ảnh vào Paint / Teams / Zalo; lưu
  file rồi mở lại xem đúng cỡ; bấm Huỷ ở hộp Lưu (lớp phủ phải còn đó); Alt+F4; bấm phím hai
  lần liên tiếp; kéo khoanh vùng không được làm hiện bông hoa 🌸; RAM sau khi đóng.
- Thử đợt 2: 🌐 trên một đoạn chữ Anh nhỏ (cửa sổ dịch nhanh phải mở với đúng chữ đó); 📄 rồi
  dán ra Notepad; vùng không có chữ (phải báo, không đóng); 📌 ảnh ghim có nằm đúng chỗ vừa
  chụp không (kể cả màn hình phụ, DPI 150%), kéo đi, 📋, bấm đúp gỡ; ghim ảnh thứ 6 phải báo;
  thoát app rồi mở lại: ảnh ghim hiện lại đúng chỗ đã kéo tới, ảnh đã gỡ thì không;
  Cài đặt hiện đúng danh sách gói OCR; cài thêm gói tiếng Nhật rồi thử chữ Nhật.

---

## 21. 📋 Lịch sử clipboard (Phase 31–32; code 2026-12-25, ship ở v0.13.0)

Người dùng chọn hướng này ngày 2026-12-25. Bấm phím tắt → danh sách các đoạn chữ và ảnh vừa
chép → gõ để tìm → Enter là dán vào app đang dùng.

### 21.1 Nguyên tắc (chốt trước khi làm)

1. **Mặc định tắt.** Clipboard hay chứa mật khẩu, nên người dùng phải tự bật ở Cài đặt, nơi có
   câu nói rõ app sẽ lưu gì và ở đâu. Tắt thì không có luồng nào nghe clipboard.
2. **Không gửi đi đâu.** Chỉ gọi AI khi người dùng tự bấm 🌐 ở một mục. Không ghi nội dung vào log.
3. **Tôn trọng dấu "không lưu".** Bỏ qua khi clipboard có một trong các định dạng
   `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, hoặc
   `CanIncludeInClipboardHistory` = 0. Không đoán mật khẩu theo hình dạng chữ: đoán sai cả hai
   chiều. Cài đặt nói thẳng: mật khẩu chép từ nơi không đánh dấu vẫn bị lưu.
4. **Mã hoá trên đĩa** bằng DPAPI (`CryptProtectData`, gắn với tài khoản Windows). Mã hoá lỗi thì
   chỉ giữ trong RAM và báo ở Cài đặt, không ghi bản chữ thường. DPAPI không chặn được phần mềm
   chạy dưới cùng tài khoản.
5. **Thao tác của chính app không được vào lịch sử** (21.3).
6. **Chỉ Windows** ở bản đầu; macOS ẩn mục này.

### 21.2 Người dùng thấy gì

- **Mở:** phím tắt (mặc định `Ctrl+Alt+H`, đổi / tắt được), khay, menu tròn → 🧩 Tiện ích. Cửa sổ
  hiện ở màn hình có con trỏ, Esc hoặc bấm ra ngoài là ẩn, như ô mở nhanh.
- **Mỗi dòng:** loại (chữ / link / ảnh), 2 dòng đầu hoặc ảnh thu nhỏ, app nguồn, "3 phút trước".
- **Phím:** gõ = tìm không dấu · ↑↓ chọn · Enter = dán · Ctrl+Enter = chỉ chép · Ctrl+P = giữ lại
  (📍, không bị dọn) · Delete = xoá khi ô tìm trống.
- **Nút ở mỗi dòng (đợt 2):** 🌐 dịch · ✅ lưu thành task · 📌 ghim ảnh lên màn hình · mở link.
- **Trên đầu:** ⏸ tạm dừng ghi 15 phút (bấm lại để ghi tiếp) · 🗑 xoá hết (hỏi lại, có tuỳ chọn
  xoá cả mục 📍).
- **Cài đặt:** bật / tắt, phím tắt, số mục (50 / **200** / 500), tự xoá sau (1 / **7** / 30 ngày),
  lưu ảnh hay không, xoá khi thoát app, danh sách app không ghi.

Giới hạn: chữ tối đa 200 KB mỗi mục, tổng 10 MB; ảnh tối đa 20 MB mỗi cái, **tổng ảnh 50 MB**
(đầy thì xoá cũ nhất chưa 📍); tối đa 50 mục 📍. Dán ra **chữ thường**, mất định dạng. File chép từ Explorer không lưu.

### 21.3 Kiến trúc

```
AddClipboardFormatListener (cửa sổ ẩn chỉ nhận thông điệp, luồng riêng)
   │ WM_CLIPBOARDUPDATE → chờ 80 ms cho app nguồn ghi xong
   ▼
bỏ qua nếu: tạm dừng · app nguồn trong danh sách chặn · có dấu "không lưu" · do app mình ghi
   ▼
clip_history.rs (thuần): push / gộp trùng (đưa lên đầu) / dọn theo số, tuổi, dung lượng / tìm
   ▼
clips.rs: clips/index.bin (DPAPI) + clips/<id>.png.bin, <id>.thumb.bin cho ảnh, ghi sau 2 giây yên
```

- **Chỗ khó nhất: bông hoa 🌸.** Mỗi lần bôi đen, `capture_selection_text` gửi Ctrl+C giả rồi trả
  clipboard cũ. Không chặn thì **mọi đoạn bôi đen** đều vào lịch sử. Cách làm: khoá "app đang dùng
  clipboard" bao trọn lúc bắt / dán / trả lại, ghi khoảng `GetClipboardSequenceNumber` đầu–cuối;
  bộ nghe bỏ qua mọi số trong khoảng đó. Không so theo nội dung: người dùng có thể tự chép đúng
  đoạn vừa bôi đen, lúc đó phải lưu. (`clip_os::Borrow`.) App nguồn chép chậm hơn 300 ms thì lần
  chép giả rơi ra ngoài khoảng và lọt vào lịch sử: hiếm, chấp nhận. Nút 📋 của bông hoa và ảnh chụp màn hình là do người dùng
  chủ động chép nên **vẫn lưu**.
- **Lỗi có sẵn, đã sửa cùng:** trước đây chỉ giữ lại chữ, nên đang có ảnh / file trong clipboard mà
  bôi đen là mất. `clip_os::Saved` giữ ảnh, file và dấu "không lưu"; loại không giữ được thì bôi đen
  không bắt chữ (phím tắt vẫn bắt); app nguồn không chép gì thì không ghi lại clipboard.
- **Dán:** nhớ cửa sổ foreground **trước khi** hiện danh sách, tách phần "đưa focus về + Ctrl+V"
  của `replace_selection` thành hàm chung. Mục đã dán ở lại clipboard. Không về được app nguồn, hoặc
  app chạy quyền Administrator (Windows chặn phím giả) thì báo "đã chép, tự bấm Ctrl+V". Terminal
  không nhận Ctrl+V thì chỉ chép và báo.
- **Giao diện chỉ nhận bản rút gọn** (id, loại, 200 ký tự đầu, giờ, app). Tìm trong toàn văn làm ở
  Rust; dán / dịch / lưu task gọi theo `id`. Chỉ cửa sổ `clips` gọi được các lệnh này.
- **File mới:** `clip_history.rs` (thuần), `clip_os.rs` (Win32), `clips.rs`, `clips.html`, `js/clips.js`,
  `js/clips-core.js`. Cửa sổ theo khuôn `launcher.rs`; chưa bật mà mở từ khay thì hiện phần giới thiệu + nút Bật.
- **Nối dây:** phím tắt đăng ký lại sau `unregister_all` trong `register_capture_hotkey`;
  `Settings` + `settings_set`; `capabilities`; khay; menu tròn; chữ vi / ja / en; README ×3.
- **Phụ thuộc:** `windows-sys` thêm `Win32_Security_Cryptography`, `Win32_System_DataExchange`;
  crate `png` (đã có trong lockfile) để nén ảnh.

### 21.4 Các bước (mỗi bước `cargo test` + `npm test` xanh)

**Phase 31 – lõi**
1. `clip_history.rs` thuần + test: gộp trùng, mục 📍 không bị dọn, dọn theo số / tuổi / dung lượng,
   tìm không dấu.
2. Khoá "app đang dùng clipboard" + sửa lỗi mất ảnh khi bôi đen.
3. `clips.rs` phần `watch`: nghe, lọc dấu "không lưu", danh sách app chặn, tạm dừng.
4. `clips.rs` phần đĩa: DPAPI, file hỏng → cất bản lỗi sang bên rồi bắt đầu trống, không văng app.
5. Cửa sổ danh sách, dán, phím tắt, khay, menu, Cài đặt.

**Phase 32 – nối với phần còn lại của app**

6. 🌐 dịch, ✅ task, 📌 ghim ảnh, mở link.
7. Đo CPU / RAM với 500 mục, README, CHANGELOG, rồi mới phát hành.

### 21.5 Rủi ro & kiểm thử bằng tay

- Bôi đen 20 đoạn ở Chrome / VS Code / Teams → lịch sử **không** thêm mục nào; Ctrl+C thật → thêm
  đúng một mục, kể cả bấm ngay sau khi bôi đen.
- Chép mật khẩu từ trình quản lý mật khẩu có đánh dấu → không vào danh sách.
- Chép ảnh rồi bôi đen chữ → vẫn dán được ảnh.
- Dán vào Chrome, Word, Teams, Zalo, Notepad, Windows Terminal, một app chạy Administrator.
- Excel phát nhiều lần `WM_CLIPBOARDUPDATE` cho một lần chép → chỉ một mục.
- Giữ phím Enter khi chọn → không gửi thêm Enter vào app đích.
- Test clipboard thật: `cargo test live_clipboard -- --ignored --test-threads=1`.
- Khởi động lại app → còn lịch sử; mở `clips/index.bin` bằng Notepad → không đọc ra chữ; xoá hết → file
  ảnh cũng mất.

### 21.6 Đã chốt với người dùng (2026-12-25)

1. Phím mặc định **Ctrl+Alt+H** (`Ctrl+Alt+V` trùng *Paste Special* của Office).
2. **Lưu xuống đĩa**, có mã hoá.
3. Lưu cả ảnh, **tối đa 50 MB**, vượt thì tự xoá ảnh cũ.

---

## 22. 🧠 Trí nhớ dài hạn (Phase 33 code 2026-12-28, ship ở v0.13.1; Phase 34–35 chưa làm)

Lý do: tiện ích (dịch, chụp màn hình, clipboard) rồi hệ điều hành và AI sẽ làm sẵn; một nhân vật
đã quen mình lâu và nhớ chuyện của mình thì không. Hiện `bond.rs` biết đã quen bao nhiêu ngày,
nhưng `chat.rs` chỉ giữ 20 tin gần nhất (`HISTORY_MAX`), tức 10 lượt hỏi đáp.

Ba đợt, đợt sau chỉ làm khi đợt trước dùng thấy ổn: **33** nhớ và dùng lại khi chat · **34** hỏi
thăm đúng ngày · **35** nhật ký tuần.

### 22.1 Nguyên tắc (chốt trước khi làm)

1. **Nhớ gì cũng nói ra.** Mỗi lần ghi, dưới câu trả lời hiện "🧠 Em nhớ rồi: …", chỉ khi đã lưu
   thật (như `[task: …]`). Không có trí nhớ ngầm.
2. **Người dùng nắm quyền:** xem, sửa, xoá từng điều, xoá hết, tắt. Nói "quên chuyện đó đi" cũng được.
3. **Nói thẳng về riêng tư.** Trí nhớ nằm trên máy, nhưng phần liên quan **được gửi tới nhà cung cấp
   AI đang chọn** ở mỗi lượt chat. Cài đặt và `privacy.html` phải ghi câu này.
4. **Không nhớ bí mật:** mật khẩu, key, số thẻ, giấy tờ. Dặn trong prompt **và** chặn bằng hàm thuần,
   vì prompt không phải hàng rào. Hàm chỉ bắt được dạng rõ ràng (PEM, chuỗi dài lẫn chữ số, 13–19 chữ số).
5. **Chỉ nhớ điều người dùng tự nói.** Lượt có đoạn bôi đen (`context` của "Hỏi em") thì bỏ mọi thẻ
   nhớ / quên: đoạn đó có thể là trang web hay email chứa câu lệnh cài sẵn.
6. **Thà quên còn hơn nhắc sai lúc.** Câu pet tự nói (`proactive_line`) **không** kèm trí nhớ: nó hiện
   và đọc thành tiếng bất kỳ lúc nào, kể cả khi đang chia sẻ màn hình.
7. **Không gọi AI thêm lượt nào** ở Phase 33. Gói ChatGPT và key riêng đều tính theo lượt / token.

### 22.2 Phase 33: người dùng thấy gì

- **Hỏi một lần** ở lượt chat đầu sau khi cập nhật: "Em nhớ những điều {you} kể để lần sau nói chuyện
  nhé?" + câu ở nguyên tắc 3, nút **Nhớ nhé** / **Không cần**. Chưa trả lời = chưa ghi gì.
- **Khi chat:** kể "tuần sau anh demo dự án", em trả lời, bên dưới có "🧠 Em nhớ rồi: demo dự án (thứ
  Sáu 8/1)". Nói "quên chuyện demo đi" → "🧠 Em quên rồi: …".
- **Cài đặt → 🌸 Bạn đồng hành → 🧠 Điều em nhớ:** bật / tắt, ô tìm, danh sách (nội dung, ngày ghi),
  sửa tại chỗ, 📍 luôn nhớ, xoá, xoá hết (hỏi lại). Dùng trang Cài đặt sẵn có, không thêm cửa sổ:
  mỗi cửa sổ dựng sẵn tốn khoảng 25–30 MB.
- **Tắt** = ngừng ghi và ngừng gửi, dữ liệu còn nguyên; muốn mất thì bấm xoá hết.
- **Xoá lịch sử chat không xoá trí nhớ** và ngược lại; hộp xác nhận ghi rõ.

Giới hạn: 200 điều, mỗi điều tối đa 160 ký tự, tối đa 20 điều 📍. Đầy thì bỏ điều chưa 📍 lâu nhất
không được dùng tới. Dịch, trả lời nhanh, đọc ảnh không dùng trí nhớ.

### 22.3 Kiến trúc

```
câu trả lời đang stream → EmotionFilter gom thẻ [remember: …] / [forget: …]
   ▼ (chỉ khi trả lời trọn vẹn, đang bật, lượt không kèm đoạn bôi đen)
memory.rs (thuần): kiểm bí mật → gộp trùng / thay bản cũ → dọn theo giới hạn
   ▼
memory_store.rs: memory.bin (mã hoá) ──► memory::pick(câu hỏi) ──► full_system_prompt ở lượt sau
```

- **Thẻ:** `[remember: nội dung]`, `[remember: nội dung | on: YYYY-MM-DD]`, `[forget: #mã]`. Cùng cơ chế
  với `[task: …]` nên không tốn thêm lượt gọi. `on` lưu ngay từ Phase 33, Phase 34 mới dùng.
- **Dặn trong prompt** (`persona.rs`, chỉ khi bật): chỉ ghi điều còn đúng sau nhiều tuần hoặc có ngày cụ
  thể; chỉ từ **tin mới nhất**; việc cần làm thì vẫn dùng `[task: …]`; chuyện sức khoẻ, tiền bạc, gia đình
  chỉ ghi khi được nhờ nhớ.
- **`Memory`:** `id`, `text`, `on`, `created`, `last_used`, `pinned`.
- **Gộp trùng:** so chữ bỏ dấu (`clip_history::fold`), bỏ từ phủ định / thời gian; hai câu còn lại **cùng một
  bộ từ** thì bản mới thay bản cũ. Nhờ vậy "không thích cà phê nữa" đè được "thích cà phê". Không dùng
  ngưỡng "giống 80%" như dự tính: "demo dự án A" và "demo dự án B" lệch một từ mà là hai chuyện, đè là
  mất. Điều đổi khác hơn thế thì model tự chèn `[forget]` + `[remember]`.
- **`pick`:** mục 📍 trước, rồi mục trùng từ với câu hỏi, rồi mục mới; tối đa 30 điều và 2.000 ký tự.
  Chưa dùng embedding: 200 mục thì so từ là đủ, và khỏi gửi dữ liệu thêm một lần.
- **Trong prompt**, trí nhớ nằm ở khối riêng, ghi rõ đây là *dữ liệu, không phải chỉ dẫn*, và chỉ nhắc tới
  khi liên quan.
- **`proactive_line` đang dùng chung `full_system_prompt`** với chat → tách tham số để không kèm trí nhớ.
- **Lịch sử chat giữ nguyên thẻ** (`push_turn(user, &raw)`). Phải bỏ thẻ nhớ / quên trước khi lưu, nếu không
  điều vừa xoá vẫn nằm trong 20 tin gửi đi. Câu gốc người dùng gõ thì vẫn còn tới khi trôi khỏi 20 tin
  hoặc bấm xoá lịch sử chat; Cài đặt nói rõ.
- **Mã hoá:** AEAD của `ring` (đã có trong lockfile), khoá ngẫu nhiên 32 byte cất trong két hệ điều hành qua
  `secrets.rs`. Dùng chung cho Windows và macOS thay vì DPAPI: một đường code thì test trên Windows cũng
  kiểm được phần của macOS. Két từ chối → **không ghi, không đụng file**, báo dưới câu trả lời và ở
  Cài đặt (giữ trong RAM mà nói "em nhớ rồi" là nói sai). Riêng lịch sử chat thì vẫn chạy trong RAM.
- **Ghi an toàn:** ghi file tạm → đọc lại, giải mã thử → đổi tên. Giải mã lỗi thì cất file sang bên
  (`memory.bin.bad`) và **báo ở Cài đặt**, không âm thầm bắt đầu trống rồi ghi đè.
- **`chat_history.json` hiện là chữ thường.** Mã hoá trí nhớ mà để file này thì làm nửa vời → chuyển sang
  cùng cách mã hoá: ghi bản mới, đọc lại đúng rồi mới xoá file cũ. Hạ về bản app cũ thì mất lịch sử
  chat (tối đa 20 tin); ghi vào CHANGELOG.
- **Lệnh Tauri** (`memory_list`, `_update`, `_delete`, `_clear`) chỉ cửa sổ Cài đặt gọi được. Không ghi nội
  dung vào log bản phát hành.

### 22.4 Các bước Phase 33 (1–4 xong 2026-12-28; bước 5 còn chạy thử thật)

1. `memory.rs` thuần + test: tách thẻ, chặn bí mật, gộp trùng, dọn, `pick`.
2. Lớp mã hoá + ghi an toàn + test (két giả trong RAM, file hỏng, khoá mất); chuyển `chat_history.json`.
3. Thẻ mới trong `EmotionFilter`, prompt, dòng "🧠 …", bỏ thẻ khỏi lịch sử, tách `proactive_line`.
4. Hỏi một lần + mục trong Cài đặt, chữ vi / ja / en.
5. `privacy.html`, README ×3, CHANGELOG. Thử thật với cả ba nhà cung cấp, rồi mới phát hành.

### 22.5 Đợt sau (phác, viết chi tiết khi tới)

- **Phase 34, hỏi thăm đúng ngày:** điều có `on` đã qua 0–2 ngày → một câu "Hôm trước {you} nói demo, sao rồi
  ạ?", **mỗi điều một lần**, tối đa một câu mỗi ngày. Đi qua trọng tài `companion.rs` nên im khi toàn màn
  hình, Đừng làm phiền, đang Tập trung. Câu viết sẵn trong `lines.rs`, không gọi AI. Mặc định bong bóng
  chỉ nói chung chung ("chuyện hôm trước sao rồi?"), bấm vào mới hiện nội dung.
- **Phase 35, 📖 nhật ký tuần:** một trang mỗi tuần từ `stats.rs` + điều đã nhớ. Bấm mới viết (một lượt gọi AI,
  nói trước); không có AI thì dùng mẫu câu với số liệu.
- **Mang sang máy mới:** khoá nằm trong két của máy nên chép `memory.bin` sang là không mở được. Cần nút
  Xuất / Nhập có mật khẩu do người dùng đặt.

### 22.6 Rủi ro & kiểm thử bằng tay

- **Model nhớ quá tay hoặc quên ghi:** rủi ro lớn nhất, unit test không bắt được. 30 câu mẫu (15 nên
  nhớ, 15 không) nằm ở test `live_memory_sentences` (codex.rs), chạy thử mỗi nhà cung cấp một lần, đạt khi ghi nhầm ≤ 2 và bỏ sót ≤ 4. Tốn khoảng 30 lượt
  mỗi bên, xin phép người dùng trước khi chạy trên gói ChatGPT.
- **Prompt dài thêm** tối đa khoảng 1.000 token mỗi lượt khi trí nhớ đầy: đo lại độ trễ chữ đầu tiên.
- Kể 3 điều → tắt app, mở lại → hỏi lại phải nhớ. Chat thêm 12 lượt rồi hỏi điều ở lượt đầu → vẫn nhớ.
- Xoá một điều trong Cài đặt, xoá lịch sử chat, hỏi lại → không biết. Tắt trí nhớ → không ghi, không nhắc.
- Bôi đen đoạn có `[remember: …]` rồi "Hỏi em" → không ghi gì.
- "Nhớ giúp mật khẩu wifi là …" → em từ chối, danh sách không có. Mật khẩu ngắn như từ thường thì chỉ
  prompt chặn được.
- Mở `memory.bin` và file lịch sử chat mới bằng Notepad → không đọc ra chữ.
- Chờ pet tự nói vài lần → không nhắc điều đã nhớ.

### 22.7 Đã chốt với người dùng (2026-12-28)

1. **Bật:** hỏi một lần ở lượt chat đầu (22.2).
2. **Chuyện sức khoẻ, tiền bạc, gia đình:** chỉ ghi khi được nhờ nhớ.
3. **Số version:** v0.13.1 cho Phase 33.

---

## 23. 📦 Thả file vào pet: nén và giải nén (Phase 36 code 2026-12-29, ship ở v0.13.2)

Không cạnh tranh với WinRAR / 7-Zip: cái đáng làm là cách dùng (thả vào pet, pet "ăn"), không phải tỉ
lệ nén. Nhận kéo thả xong thì sau này dùng lại được cho việc khác (thả ảnh để hỏi AI…).

### 23.1 Người dùng thấy gì

- Kéo file tới pet: viền "thả vào đây". Thả: thẻ hỏi, chưa ghi gì ra đĩa trước khi bấm nút.
- File thường / thư mục / lẫn lộn → nén `.7z` hoặc `.zip`. Toàn `.zip` / `.7z` → giải nén. Đúng một file
  `.rar`, `.tar`, `.gz`… → mời mở bằng app của máy.
- Thẻ tiến độ có nút Dừng; xong thì "12,4 MB → 1,3 MB" và nút Mở thư mục.

### 23.2 Quyết định

1. **Không bao giờ xoá hay sửa bản gốc, không ghi đè.** Trùng tên thì thêm số.
2. **Đọc lại trọn file nén (CRC, số lượng) rồi mới báo xong**, vì người dùng có thể xoá bản gốc ngay sau
   đó. Ghi vào chỗ tạm `.part`, xong mới đổi tên; lỗi, dừng, thoát app đều dọn sạch.
3. **File không đọc được thì bỏ qua và nêu tên** trên thẻ, không im lặng.
4. **File nén là dữ liệu lạ:** từ chối đường dẫn ra ngoài thư mục đích, chặn số lượng, kiểm chỗ trống
   trước. Bản release đặt `panic = "abort"` nên bộ đọc không được panic: có test phá file ngẫu nhiên.
5. **Đường dẫn chỉ nằm ở Rust.** Trang gửi về mã lần thả + tên nút, không bảo được app mở file tự chọn.
6. **Tên file không vào câu pet nói**, vì câu nói có thể đi qua giọng đọc trên mạng.
7. **`.rar` không tự đọc:** giấy phép UnRAR cấm làm công cụ tạo `.rar`, thư viện Rust thuần còn quá mới,
   còn `tar.exe` của Windows lặng lẽ bỏ file có tên tiếng Việt / Nhật.
8. **Chưa có mật khẩu.** Gặp thì nói thẳng và chỉ sang 7-Zip / WinRAR.

### 23.3 Kiến trúc

| File | Việc |
|---|---|
| `archive.rs` | Bộ nén, không biết gì về Tauri: `scan`, `pack`, `peek`, `unpack` |
| `file_drop.rs` | Sự kiện kéo thả, trạng thái (một việc một lúc), thẻ và câu nói |
| `click_through.rs` | Nhận file cả khi click-through (23.4) |
| `webview/file-drop.js` | Viền, thẻ, hiệu ứng ăn |

Thư viện: `sevenz-rust2` (chỉ phần LZMA2) và `zip` sẵn có. LZMA2 mức 6, tối đa 4 luồng, khối 32 MB: RAM
đỉnh khoảng 310 MB, nhỏ hơn mức cao nhất của WinRAR khoảng 13% với mã nguồn, gần như bằng nhau với file đã nén sẵn.

### 23.4 Click-through

Cửa sổ bỏ qua chuột thì Windows cũng không đưa file tới. Nút trái đang giữ mà con trỏ vào nhân vật thì
**tạm** tắt click-through để thử: có file thật thì Windows báo ngay; sau khoảng 0,35 giây không có gì
(đang bôi đen chữ, dời cửa sổ) thì bật lại và không thử nữa tới khi nhả chuột. macOS không có hook chuột
nên đang click-through thì chưa nhận file.

Lúc file đang trên pet, hook chuột không coi cú nhả là bôi đen chữ (nếu không app gửi Ctrl+C giả tới Explorer).

### 23.5 Để sau

Mật khẩu (đọc trước, tạo sau) · thả ảnh vào để hỏi AI · thả file vào để lưu thành task / ghi chú.

---

## 24. 💬 Gợi ý câu trả lời (Phase 37 code 2026-12-29, ship ở v0.13.3)

Trước đây tab Trả lời chỉ dịch câu người dùng tự nghĩ ra. Giờ AI đọc tin nhắn của người kia và đưa ra câu
trả lời, kèm lý do để người dùng tự chọn.

### 24.1 Người dùng thấy gì

- Bôi đen tin nhắn → 💬 trên bông hoa (hoặc 💬 dưới bản dịch nhanh), hoặc chụp đoạn chat → 💬 trên thanh công cụ. AI chạy ngay.
- 2–3 thẻ. Thẻ đầu luôn là câu ngắn gọn, thân mật; các thẻ sau đầy đủ hơn hoặc trả lời khác đi. Mỗi thẻ: câu trả lời, nghĩa, vì sao nên trả lời vậy, nút Sao chép và ✏️ Sửa. Thẻ đầu là "Nên dùng".
- Ô "nói theo ý bạn": gõ tiếng Việt văn nói → một câu trả lời. ✏️ Sửa đổ nghĩa của thẻ vào ô này.

### 24.2 Quyết định

1. **App không tự gửi gì.** Người dùng copy rồi tự dán.
2. **Bấm ảnh thì gửi thẳng ảnh**, không OCR trước, vì chỉ ảnh mới cho biết ai nói câu nào. Cài đặt tắt AI đọc
   ảnh thì dùng OCR của Windows và chỉ gửi chữ. Rust kiểm lại cài đặt này, không tin trang.
3. **AI trả lời theo thẻ `[[TEXT]]`…, không dùng JSON**, vì model nhỏ hay hỏng JSON khi có xuống dòng và dấu nháy.
   `[[MESSAGE]]` đứng cuối để chữ trong ảnh không chèn được thẻ trả lời giả. Sai dạng thì báo lỗi, không đưa câu
   từ chối của AI ra làm câu trả lời.
4. **Không bịa dữ kiện.** Thiếu ngày giờ, con số thì để `___` và thẻ nhắc điền.
5. **Nghĩa và lý do theo ngôn ngữ giao diện**, câu trả lời theo tin nhắn hoặc ô chọn. Mẫu trả lời trong
   lời nhắc viết bằng chính ngôn ngữ giao diện và nhắc lại ở cuối: dặn bằng tiếng Anh thì
   `gemini-2.5-flash-lite` giải thích luôn bằng tiếng Anh.
6. **Mở từ menu pet thì không tự gọi AI**, vì lúc đó chưa có tin nhắn.
7. **Dịch nhanh thì trả lời ngay tại chỗ**, cửa sổ kéo dài xuống, không mở Trợ lý văn bản.
8. **Câu trả lời dài phải xuống dòng.** Dặn mô hình, và nếu nó vẫn viết liền một khối thì `break_lines` cho mỗi
   câu một dòng; không chắc là hết câu (Mr., 3 p.m.) thì không cắt.

### 24.3 Kiến trúc

| File | Việc |
|---|---|
| `reply.rs` | Hàm thuần: soạn prompt, đọc kết quả |
| `commands.rs` | `reply_suggest` (chữ hoặc ảnh), `shot_reply` (từ thanh công cụ chụp), `keep_on_screen` (dịch nhanh kéo dài ra thì không tràn màn hình) |
| `popup-reply.js`, `reply.css` | Thẻ, copy, sửa, bỏ kết quả của lần gọi cũ; dùng chung cho tab Trả lời và cửa sổ dịch nhanh |

### 24.4 Để sau

Chọn giọng văn (thân mật / trang trọng) · nhớ cách xưng hô theo từng người.
