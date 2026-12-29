import { state, vscode, debugLog } from './core.js';
import { setExpression } from './expression.js';
import { updateMoodIndicator } from './expression.js';
import { playFx } from './fx-pet.js';
import { initAmbientAudio, playAudio, setAmbientPreset, setGlobalAudioMuted, speakText } from './audio.js';
import {
  showBubble,
  showError,
  showLoading,
  hideLoading,
  showFallback,
  playMotion,
  createSparkle,
  showProtectedBranchConfirm,
  showStageAllConfirm,
  showCommitMessageInput,
  updatePomodoroRing,
  hidePomodoroRing,
  appendBubbleStream,
  isBubbleStreaming,
  finishBubbleStream,
  errorBubbleStream,
  syncQuickChatConversationHistory,
  appendQuickChatHistoryDelta,
  finishQuickChatHistoryTurn,
  failQuickChatHistoryTurn,
  takeWatchdogCancel,
  streamTimeoutText,
} from './ui.js';
import { handleTtsAudio, stopTts, playVoiceClip } from './tts-player.js';
import { handleNamingMessage } from './naming.js';
import { handleTourMessage, openVoiceOffer } from './tour.js';
import { handleFileDropMessage } from './file-drop.js';
import { handleDailyGachaMessage, initDailyGacha } from './daily-gacha.js';
import { handleBondMessage } from './bond.js';
import { applyShowcaseBanner, openQuickChatOverlay, openShareCardPreview, receiveShareCardSaveResult, renderAgentAvailableTools, renderAgentProfileList, setupModel, showAchievementUnlockEffect, showAchievementsPanel, updateAchievementsPanelData } from './interaction.js';

function disposeCurrentModel() {
  state.isLive2DReady = false;

  if (state.model) {
    try {
      if (typeof state.model.destroy === 'function') {
        state.model.destroy();
      }
    } catch (err) {
      debugLog('Model destroy failed: ' + (err && err.message ? err.message : String(err)));
    }
    state.model = null;
  }

  if (state.app) {
    try {
      if (typeof state.app.destroy === 'function') {
        state.app.destroy(true, { children: true, texture: false, baseTexture: false });
      }
    } catch (err) {
      debugLog('PIXI app destroy failed: ' + (err && err.message ? err.message : String(err)));
    }
    state.app = null;
  }
}

// ─── Nhịp vẽ (js/pet-fps.js) ─────────────────────────────────────────────
// Hai vòng cùng phải giới hạn: app.ticker vẽ canvas, PIXI.Ticker.shared là
// nơi plugin Live2D cập nhật model (autoUpdate). Không giới hạn thì cả hai chạy
// theo tần số quét màn hình (120 Hz trên laptop) dù pet chỉ đứng thở.
let petLastActive = NaN;
let petFpsTimer = 0;

function petTickers() {
  const list = [];
  if (state.app && state.app.ticker) list.push(state.app.ticker);
  if (typeof PIXI !== 'undefined' && PIXI.Ticker && PIXI.Ticker.shared) list.push(PIXI.Ticker.shared);
  return list;
}

function applyPetFps() {
  if (!window.PetFps) return;
  const fps = window.PetFps.fpsAt(performance.now(), petLastActive);
  for (const t of petTickers()) t.maxFPS = fps;
}

function markPetActive() {
  if (!window.PetFps) return;
  const wasIdle = window.PetFps.fpsAt(performance.now(), petLastActive) === window.PetFps.IDLE_FPS;
  petLastActive = performance.now();
  if (wasIdle) applyPetFps();
  clearTimeout(petFpsTimer);
  petFpsTimer = setTimeout(applyPetFps, window.PetFps.ACTIVE_HOLD_MS + 50);
}

for (const ev of ['pointermove', 'pointerdown', 'wheel', 'keydown']) {
  window.addEventListener(ev, markPetActive, { passive: true, capture: true });
}
// Dừng hẳn cả hai vòng khi pet không ai thấy. Rust báo "render" (pet_render.rs):
// Tauri ẩn cửa sổ thì WebView2 không biết, document.hidden vẫn false, nên không
// thể chỉ dựa vào visibilitychange.
let petRenderOn = true;

function syncPetTickers() {
  const run = petRenderOn && !document.hidden;
  for (const t of petTickers()) {
    if (run && !t.started) t.start();
    else if (!run && t.started) t.stop();
  }
  if (run) applyPetFps();
}

function setPetRendering(on) {
  petRenderOn = on !== false;
  syncPetTickers();
}

document.addEventListener('visibilitychange', syncPetTickers);

async function initLive2D() {
  try {
    disposeCurrentModel();
    showLoading('Loading Live2D...');
    debugLog('Starting Live2D initialization...');

    if (typeof PIXI === 'undefined') throw new Error('PIXI is not loaded');
    debugLog('PIXI loaded: v' + PIXI.VERSION);

    if (typeof Live2DCubismCore === 'undefined') throw new Error('Live2DCubismCore is not loaded');
    debugLog('Live2DCubismCore loaded');

    if (!PIXI.live2d) throw new Error('PIXI.live2d plugin is not loaded');
    debugLog('PIXI.live2d plugin loaded');

    const Live2DModel = PIXI.live2d.Live2DModel;
    if (!Live2DModel) throw new Error('Live2DModel class not found');

    const wrapper = document.getElementById('characterWrapper');
    const canvas = document.getElementById('live2dCanvas');
    const wrapperWidth = wrapper.clientWidth || 350;
    const wrapperHeight = wrapper.clientHeight || 350;

    debugLog('Canvas size: ' + wrapperWidth + 'x' + wrapperHeight);

    state.app = new PIXI.Application({
      view: canvas,
      width: wrapperWidth,
      height: wrapperHeight,
      transparent: true,
      backgroundAlpha: 0,
      antialias: true,
      autoStart: true,
    });
    debugLog('PIXI Application created');
    syncPetTickers();

    const modelUrl = window.__MODEL_URL__;
    debugLog('Model URL: ' + modelUrl);
    if (!modelUrl) throw new Error('Model URL not provided');

    showLoading('Connecting to model server...');
    try {
      const testResp = await fetch(modelUrl);
      if (!testResp.ok) throw new Error('Server returned ' + testResp.status);
      const testJson = await testResp.json();
      debugLog('Model3.json loaded! Version: ' + testJson.Version);
    } catch (fetchErr) {
      throw new Error('Cannot reach model server: ' + fetchErr.message);
    }

    showLoading('Loading model...');
    state.model = await Live2DModel.from(modelUrl, {
      autoInteract: false,
      autoUpdate: true,
    });
    debugLog('Model loaded successfully!');

    setupModel();

    canvas.style.display = 'block';
    hideLoading();
    state.isLive2DReady = true;

    debugLog('Live2D fully initialized!');
    vscode.postMessage({ command: 'live2dReady' });
    // Chụp mặt nhân vật cho cây ghim của các tờ note. Đợi model đứng yên một
    // chút; Rust bỏ qua nếu đã có ảnh của đúng model này.
    setTimeout(() => capturePinAvatar(false), 2500);
  } catch (error) {
    const errMsg = error && error.message ? error.message : String(error);
    showError('Live2D Error: ' + errMsg);
    debugLog('FATAL: ' + errMsg);
    debugLog('Stack: ' + (error && error.stack ? error.stack : 'N/A'));
    setTimeout(() => showFallback(), 3000);
  }
}

const fallbackImg = document.getElementById('fallbackImg');
if (fallbackImg) {
  fallbackImg.addEventListener('click', () => {
    fallbackImg.classList.add('poked');
    setTimeout(() => fallbackImg.classList.remove('poked'), 400);
    vscode.postMessage({ command: 'poke' });
    createSparkle();
  });
}

window.addEventListener('message', (event) => {
  const { command, text } = event.data;
  switch (command) {
    case 'chat:snapshot':
      if (window.__DESKTOP_PET_MODE__) {
        syncQuickChatConversationHistory(event.data.messages || []);
      }
      break;
    case 'showMessage':
      showBubble(text);
      if (event.data.speakText) {
        void speakText(event.data.speakText);
      }
      break;
    case 'setAmbientPreset':
      setAmbientPreset(event.data.preset);
      break;
    case 'setMutedState':
      setGlobalAudioMuted(event.data.muted);
      if (event.data.muted) stopTts(undefined, true);
      break;
    case 'playMotion':
      playMotion(event.data.group, event.data.index);
      break;
    case 'setExpression':
      setExpression(event.data.expression, event.data.duration);
      break;
    case 'render':
      // pet_render.rs: pet ẩn / không ai ngồi trước máy → dừng vẽ Live2D.
      setPetRendering(event.data.on);
      break;
    case 'fx':
      // Hiệu ứng thưởng đã mở trong Bộ sưu tập (collection.rs): pháo giấy / pháo hoa.
      playFx(event.data.kind);
      break;
    case 'pomodoroStart':
      setExpression('focus', null);
      showBubble('🍅 Bắt đầu focus thôi nào~ em ngồi cổ vũ Onii-chan đây!');
      playAudio('poke.mp3');
      break;
    case 'pomodoroBreak':
      setExpression('sleepy', null);
      showBubble('🍅 Xong một phiên rồi nè~ nghỉ tay và uống nước chút nha!');
      // Different sound cue for break vs work ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â break uses headpat (gentler)
      playAudio('headpat.mp3');
      if (state.model) {
        try {
          state.model.motion('TapBody');
        } catch (_) {
          // ignore
        }
      }
      break;
    case 'pomodoroStop':
      setExpression('neutral', null);
      showBubble('🍅 Pomodoro dừng lại rồi nha~ khi nào cần em thì mình bắt đầu tiếp!');
      hidePomodoroRing();
      break;
    case 'pomodoroTick':
      if (event.data.state === 'idle' || !event.data.totalSeconds) {
        hidePomodoroRing();
      } else {
        updatePomodoroRing(event.data.state, event.data.secondsLeft, event.data.totalSeconds);
      }
      break;
    case 'tapBody':
      playMotion('TapBody');
      break;
    case 'setMood': {
      state.currentMood = event.data.mood || 'idle';
      updateMoodIndicator();
      const moodExprMap = { happy: 'happy', angry: 'angry', sleepy: 'sleepy', idle: 'neutral' };
      setExpression(moodExprMap[state.currentMood] || 'neutral', null);
      break;
    }
    case 'setAchievementsData':
      updateAchievementsPanelData(event.data.achievements || []);
      break;
    case 'setShowcase':
      applyShowcaseBanner(event.data.showcase || null);
      break;
    case 'showAchievementsPanel':
      showAchievementsPanel();
      break;
    case 'achievementUnlocked':
      showAchievementUnlockEffect(event.data);
      break;
    case 'openShareCardPreview':
      openShareCardPreview(event.data.profile || {});
      break;
    case 'shareCardSaveResult':
      receiveShareCardSaveResult(event.data);
      break;
    case 'showProtectedBranchConfirm':
      showProtectedBranchConfirm(event.data.requestId, event.data.branch);
      break;
    case 'showStageAllConfirm':
      showStageAllConfirm(event.data.requestId, event.data.unstagedCount);
      break;
    case 'showCommitMessageInput':
      showCommitMessageInput(event.data.requestId, event.data.stagedCount);
      break;
    case 'captureModelChibi':
      void handleCaptureModelChibi(event.data.modelId);
      break;
    case 'capturePinAvatar':
      capturePinAvatar(true);
      break;
    // "Đừng làm phiền" (companion.rs): menu tròn đọc cờ này lúc mở.
    case 'dndState':
      window.__DND__ = !!event.data.on;
      break;
    // Bảng "💗 Thân thiết" (companion.rs → show_bond_card).
    case 'bond:card':
      handleBondMessage(event.data);
      break;
    // Phiên Tập trung (companion.rs): menu tròn đọc cờ này lúc mở.
    case 'focusState':
      window.__FOCUS_ACTIVE__ = !!event.data.on;
      break;
    // Thẻ đặt tên / chọn xưng hô (naming.rs).
    case 'naming:askName':
    case 'naming:askAddress':
    case 'memory:ask':
    case 'naming:done':
    case 'naming:error':
      handleNamingMessage(event.data);
      break;
    // ❓ Hướng dẫn nhanh (tour.rs): lần đầu sau thẻ hỏi tên, hoặc tray → ❓.
    case 'tour:open':
      handleTourMessage(event.data);
      break;
    // 📦 Thả file vào pet để nén / giải nén (file_drop.rs).
    case 'filedrop:hover':
    case 'filedrop:card':
    case 'filedrop:eat':
      handleFileDropMessage(event.data);
      break;
    // Khung 🎁 quay miễn phí mỗi ngày (companion.rs offer_free_spin, commands.rs free_spin).
    case 'gacha:offer':
    case 'gacha:result':
    case 'gacha:gift':
      handleDailyGachaMessage(event.data);
      break;
    // Đổi "Ngôn ngữ chữ" từ bảng Cài đặt. Nhớ qua sessionStorage vì trang pet
    // nạp lại khi đổi model (pet-config.js đọc lại).
    case 'messageLanguage':
      if (['vi', 'ja', 'en'].includes(event.data.value)) {
        window.__MESSAGE_LANGUAGE__ = event.data.value;
        document.documentElement.lang = event.data.value;
        try { sessionStorage.setItem('messageLanguage', event.data.value); } catch (_) { /* ignore */ }
      }
      break;
    case 'agentProfile:list:state':
      renderAgentProfileList(event.data.profiles || []);
      break;
    case 'agentProfile:availableTools:state':
      renderAgentAvailableTools(event.data.tools || []);
      break;
    case 'pet:tts:audio':
      handleTtsAudio(event.data);
      break;
    case 'pet:tts:clip':
      // Câu mẫu có clip thu sẵn: phát bản của giọng tiếng Việt đang chọn.
      if (typeof event.data.file === 'string' && /^[0-9a-f]{16}\.mp3$/.test(event.data.file)) {
        playVoiceClip('lines/' + event.data.file);
      }
      break;
    case 'pet:tts:stop':
      stopTts(event.data.gen);
      break;
    case 'pet:tts:error': {
      // Lỗi giọng nói phải nói ra được nguyên nhân, đừng im lặng.
      const msg = I18n.t('pet.tts.error', { msg: event.data.message || I18n.t('pet.err.unknown') });
      if (isBubbleStreaming()) appendBubbleStream('\n' + msg);
      else showBubble(msg);
      break;
    }
    case 'pet:askAbout':
      openQuickChatOverlay(event.data.text || '');
      break;
    case 'pet:chat:delta':
      appendQuickChatHistoryDelta(event.data.requestId, event.data.delta || '');
      appendBubbleStream(event.data.delta || '');
      break;
    case 'pet:chat:end':
      finishQuickChatHistoryTurn(event.data.requestId, event.data.text || '');
      finishBubbleStream({ autoDismissMs: 12000 });
      break;
    case 'pet:chat:error':
      // Bộ đếm hết giờ tự huỷ: bong bóng đã báo hết giờ rồi, giữ nguyên câu đó.
      if (event.data.aborted && takeWatchdogCancel()) {
        failQuickChatHistoryTurn(event.data.requestId, streamTimeoutText());
        break;
      }
      {
        const failText = event.data.aborted
          ? I18n.t('pet.qc.cancelled')
          : I18n.t('pet.qc.error', { msg: event.data.message || I18n.t('pet.err.unknown') });
        failQuickChatHistoryTurn(event.data.requestId, failText);
        errorBubbleStream(failText);
      }
      break;
  }
});

// Snapshot the live2D canvas into a PNG, auto-crop the fully-transparent
// borders so the chibi has zero padding, then post the dataURL back to the
// extension which writes it to disk and tells cursor-chibi to reload.
async function handleCaptureModelChibi(modelId) {
  try {
    if (!state.isLive2DReady) {
      vscode.postMessage({
        command: 'modelChibiCaptureFailed',
        reason: 'Live2D model is not ready yet — wait for it to finish loading.',
      });
      return;
    }
    const canvas = document.getElementById('live2dCanvas');
    if (!canvas) {
      vscode.postMessage({ command: 'modelChibiCaptureFailed', reason: 'Canvas element not found.' });
      return;
    }

    // PIXI uses requestAnimationFrame for rendering. Force one extra frame so
    // the canvas pixels we read are the most recent state of the model.
    if (state.app && typeof state.app.render === 'function') {
      try { state.app.render(); } catch (_) { /* ignore */ }
    }
    await new Promise((r) => requestAnimationFrame(() => r()));

    const cropped = autoCropCanvas(canvas);
    if (!cropped) {
      vscode.postMessage({ command: 'modelChibiCaptureFailed', reason: 'Canvas is fully transparent — model not visible.' });
      return;
    }

    const dataUrl = cropped.toDataURL('image/png');
    vscode.postMessage({
      command: 'modelChibiCaptured',
      modelId: modelId || window.__MODEL_ID__,
      dataUrl,
      width: cropped.width,
      height: cropped.height,
    });
  } catch (err) {
    vscode.postMessage({
      command: 'modelChibiCaptureFailed',
      reason: (err && err.message) ? err.message : String(err),
    });
  }
}

// Returns a NEW canvas containing only the non-transparent pixel region of
// `src`. Returns null if the canvas is fully transparent. Reads pixels via a
// 2D context backed by the PIXI WebGL canvas — copying into a 2D canvas first
// because getImageData on a WebGL context isn't always available across browsers.
function autoCropCanvas(src) {
  const w = src.width;
  const h = src.height;
  if (!w || !h) return null;

  const tmp = document.createElement('canvas');
  tmp.width = w;
  tmp.height = h;
  const tctx = tmp.getContext('2d');
  if (!tctx) return null;
  tctx.drawImage(src, 0, 0);

  const data = tctx.getImageData(0, 0, w, h).data;

  let minX = w, minY = h, maxX = -1, maxY = -1;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const alpha = data[(y * w + x) * 4 + 3];
      if (alpha > 8) {
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
      }
    }
  }
  if (maxX < 0) return null;

  const cw = maxX - minX + 1;
  const ch = maxY - minY + 1;

  // Cap the output image. VS Code's icon decoration honors sizePx more
  // reliably when the source PNG is already small — large source images
  // sometimes render at natural size and ignore the sizePx CSS, which made
  // captured chibis impossible to shrink via the Tune command.
  const MAX_DIM = 96;
  let outW = cw, outH = ch;
  if (Math.max(cw, ch) > MAX_DIM) {
    const ratio = MAX_DIM / Math.max(cw, ch);
    outW = Math.max(1, Math.round(cw * ratio));
    outH = Math.max(1, Math.round(ch * ratio));
  }

  const out = document.createElement('canvas');
  out.width = outW;
  out.height = outH;
  const octx = out.getContext('2d');
  if (!octx) return null;
  octx.imageSmoothingEnabled = true;
  octx.imageSmoothingQuality = 'high';
  octx.drawImage(tmp, minX, minY, cw, ch, 0, 0, outW, outH);
  return out;
}

// Cắt phần đầu nhân vật thành ảnh vuông 128px cho cây ghim (pin.html).
// Vẽ lại rồi đọc canvas NGAY trong cùng một lượt: canvas WebGL không bật
// preserveDrawingBuffer, đợi sang frame sau thì có thể đọc ra ảnh trống.
// `force` = người dùng vừa ghim mà chưa có ảnh nào; không thì Rust chỉ lưu
// khi model khác với model của ảnh đang có.
function capturePinAvatar(force) {
  try {
    const canvas = document.getElementById('live2dCanvas');
    if (!state.isLive2DReady || !canvas || !canvas.width || !canvas.height) return;
    if (state.app && typeof state.app.render === 'function') state.app.render();

    const w = canvas.width;
    const h = canvas.height;
    const tmp = document.createElement('canvas');
    tmp.width = w;
    tmp.height = h;
    const tctx = tmp.getContext('2d', { willReadFrequently: true });
    if (!tctx) return;
    tctx.drawImage(canvas, 0, 0);
    const data = tctx.getImageData(0, 0, w, h).data;

    let minX = w, minY = h, maxX = -1, maxY = -1;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        if (data[(y * w + x) * 4 + 3] > 8) {
          if (x < minX) minX = x;
          if (x > maxX) maxX = x;
          if (y < minY) minY = y;
          if (y > maxY) maxY = y;
        }
      }
    }
    if (maxX < 0) return; // canvas trống: giữ ảnh cũ / ảnh mặc định

    const cw = maxX - minX + 1;
    const ch = maxY - minY + 1;
    // Đầu + vai: ~28% chiều cao với model toàn thân, không rộng quá thân hình.
    const side = Math.max(16, Math.round(Math.min(cw * 0.8, ch * 0.28)));
    // Tâm ngang = trung bình các điểm có màu trong dải đầu (tóc xoã hai bên
    // làm lệch tâm của khung bao, nhưng ít lệch trung bình).
    let sumX = 0, n = 0;
    for (let y = minY; y < Math.min(h, minY + side); y++) {
      for (let x = minX; x <= maxX; x++) {
        if (data[(y * w + x) * 4 + 3] > 8) { sumX += x; n++; }
      }
    }
    const cx = n ? sumX / n : minX + cw / 2;
    const sx = Math.round(Math.min(Math.max(cx - side / 2, 0), Math.max(0, w - side)));
    const sy = Math.max(0, minY - Math.round(side * 0.04));

    const out = document.createElement('canvas');
    out.width = 128;
    out.height = 128;
    const octx = out.getContext('2d');
    if (!octx) return;
    octx.imageSmoothingQuality = 'high';
    octx.drawImage(tmp, sx, sy, side, side, 0, 0, 128, 128);
    vscode.postMessage({
      command: 'pinAvatar',
      dataUrl: out.toDataURL('image/png'),
      modelId: window.__MODEL_ID__ || '',
      force: !!force,
    });
  } catch (err) {
    debugLog('capturePinAvatar failed: ' + (err && err.message ? err.message : err));
  }
}

debugLog('Webview script loaded');
// Trang pet nạp lại mỗi lần đổi model: hỏi lại trạng thái "Đừng làm phiền".
vscode.postMessage({ command: 'dnd:sync' });
vscode.postMessage({ command: 'focus:sync' });
// Thẻ 📦 đang hỏi / đang chạy cũng mất theo trang cũ: xin vẽ lại.
vscode.postMessage({ command: 'filedrop:sync' });
// Khung 🎁 quay miễn phí: hỏi thẳng Rust (khung cũ mất theo trang khi nạp lại).
initDailyGacha();
initAmbientAudio();
initLive2D();

// 🔊 Mời người dùng cũ đổi sang giọng tiếng Việt, MỘT lần: chữ đang là tiếng Việt
// mà giọng thì chưa (voice-core.js). Bản cài mới đã có giọng Việt sẵn nên không
// bị hỏi. Đợi pet lên hình rồi mới hỏi; đang "Đừng làm phiền" hay có thẻ khác
// trên pet thì thử lại sau, quá số lần thì để lần mở app sau.
const VOICE_OFFER_DELAY_MS = 20_000;
const VOICE_OFFER_RETRY_MS = 60_000;
const VOICE_OFFER_TRIES = 5;

function voiceOffered() {
  try { return localStorage.getItem('voiceOffered') === '1'; } catch (_) { return true; }
}

function tryVoiceOffer(attempt) {
  const due = window.VoiceCore.offerDue({
    textLang: window.__MESSAGE_LANGUAGE__,
    voice: window.__VOICE_LANGUAGE__ || 'ja',
    offered: voiceOffered(),
    muted: window.__AUDIO_MUTED__,
  });
  if (!due) return;
  const shown = !window.__DND__ && state.isLive2DReady && openVoiceOffer(() => {
    vscode.postMessage({ command: 'setVoiceLanguage', voiceLanguage: window.VoiceCore.forLanguage('vi') });
    // Nói thử ngay một câu bằng giọng mới.
    showBubble(I18n.t('pet.bubbles.muteOff'));
    playVoiceClip('bubble-muteOff.mp3');
  });
  if (shown) {
    // Hiện là tính đã hỏi: bấm "Để sau" hay để thẻ tự đóng cũng không hỏi lại.
    try { localStorage.setItem('voiceOffered', '1'); } catch (_) { /* ignore */ }
  } else if (attempt + 1 < VOICE_OFFER_TRIES) {
    setTimeout(() => tryVoiceOffer(attempt + 1), VOICE_OFFER_RETRY_MS);
  }
}
setTimeout(() => tryVoiceOffer(0), VOICE_OFFER_DELAY_MS);
