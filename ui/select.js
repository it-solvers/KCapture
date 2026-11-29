// 영역 선택 화면. 좌표 계산은 하지 않고 마우스·키 입력을 Rust에 보낸 뒤 돌려받은 상태를 그린다.
'use strict';

const { invoke, convertFileSrc } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const $ = (id) => document.getElementById(id);

let info = null;
let image = { w: 1, h: 1 };
let state = { rect: null, fixed: false };
let dragging = false;
// 마우스를 누르고 있는 동안에는 움직이는 안내를 감춘다.
let pressing = false;
let busy = false;
let chosen = 1;

const viewSize = () => [window.innerWidth, window.innerHeight];

function showMessage(text) {
  $('message').textContent = text;
  $('message').hidden = !text;
}

// 요청은 순서대로 하나씩 보낸다. 움직임은 가장 최근 것만 보낸다.
let chain = Promise.resolve();
let pendingMove = null;

function send(command, args) {
  chain = chain
    .then(() => invoke(command, args))
    .then((view) => { if (view) render(view); })
    .catch((error) => showMessage(String(error)));
  return chain;
}

function pointer(phase, event, kind) {
  return send('pointer', { phase, kind, point: [event.clientX, event.clientY], view: viewSize() });
}

function queueMove(phase, event) {
  const scheduled = pendingMove !== null;
  pendingMove = { phase, point: [event.clientX, event.clientY] };
  if (scheduled) return;
  chain = chain
    .then(() => {
      const move = pendingMove;
      pendingMove = null;
      return move && invoke('pointer', { ...move, kind: null, view: viewSize() });
    })
    .then((view) => { if (view) render(view); })
    .catch((error) => showMessage(String(error)));
}

function render(view) {
  state = view;
  const rect = view.rect;
  $('stage').classList.toggle('fixed', view.fixed);
  $('stage').classList.toggle('locked', view.locked);
  // 손잡이로 바꾼 크기를 입력칸에도 보여 준다. 입력 중인 칸은 건드리지 않는다.
  if (view.fixed && rect && !view.reduced) {
    for (const [id, value] of [['width', rect.w], ['height', rect.h]]) {
      if (document.activeElement !== $(id)) $(id).value = value;
    }
  }
  $('rect').hidden = !rect;
  $('label').hidden = !rect;
  $('dim').hidden = !!rect;
  if (view.reduced) showMessage('모니터보다 커서 모니터 크기로 줄였습니다');
  showHint(view);
  if (!rect) {
    placeInfo(null);
    placeNotice(null);
    placeDock(null);
    return;
  }

  const percent = (value, total) => `${(value / total) * 100}%`;
  Object.assign($('rect').style, {
    left: percent(rect.x, image.w),
    top: percent(rect.y, image.h),
    width: percent(rect.w, image.w),
    height: percent(rect.h, image.h),
  });

  $('label-size').textContent = `${rect.w} × ${rect.h} 픽셀`;

  const box = $('rect').getBoundingClientRect();
  placeInfo(box);
  placeNotice(box);
  placeDock(box);
}

// 영역을 고르기 전에는 움직이는 안내를, 고른 뒤에는 크기와 쓸 수 있는 키를 보여 준다.
function showHint({ rect, fixed, locked }) {
  const record = info?.purpose === 'record';
  const following = fixed && !locked;
  const early = following || !rect;
  // 모니터를 고르는 화면에는 고를 영역이 없다.
  $('guide-card').hidden = !(early && !pressing && info && info.mode !== 'full');
  const [kind, title] = following ? ['fix', '고정 크기']
    : record ? ['video', '영상 녹화']
      : info?.purpose === 'scroll' ? ['scroll', '스크롤 캡처'] : ['drag', '캡처'];
  $('guide-card').dataset.kind = kind;
  $('card-title').textContent = title;
  // 가운데의 안내와 겹치지 않도록 보호 영상 안내는 안내가 사라진 뒤에 보여 준다.
  if (!$('guide-card').hidden) $('drm').hidden = true;
  $('card-text').textContent = following ? '원하는 곳에서 한 번 누르세요' : '왼쪽 버튼을 꾹 누른 채 움직이세요';
  $('info').hidden = !rect;
  $('info').classList.toggle('alone', following);
  $('hint').hidden = following;
  $('guide').hidden = !record;
  $('keys').hidden = record;
}

// 보호 영상 안내를 영역 가운데에 둔다. 화면 밖으로는 나가지 않는다.
function placeNotice(box) {
  const notice = $('drm');
  notice.hidden = !box || !$('guide-card').hidden;
  if (notice.hidden) return;
  const { offsetWidth: width, offsetHeight: height } = notice;
  const inside = (at, length, screen) => Math.max(4, Math.min(at, screen - length - 4));
  notice.style.left = `${inside(box.left + (box.width - width) / 2, width, window.innerWidth)}px`;
  notice.style.top = `${inside(box.top + (box.height - height) / 2, height, window.innerHeight)}px`;
}

// 캡처 버튼과 크기 선택은 화면 아래에 두지 않고, 녹화 준비 화면처럼 고른 영역의 오른쪽 아래
// 바깥에 둔다. 자리가 없으면 안쪽 오른쪽 아래이고, 영역이 작아 안에 둘 수 없으면 위다. 끄는 동안과 고정 크기 틀이 마우스를 따라다니는 동안에는 감춘다.
// 녹화는 영역을 놓으면 바로 준비 화면으로 가므로 버튼이 없다.
function placeDock(box) {
  const dock = $('dock');
  const shown = Boolean(box) && !dragging && !(state.fixed && !state.locked)
    && info?.purpose !== 'record';
  $('actions').hidden = !shown;
  $('size').hidden = !state.fixed;
  // 틀이 다시 마우스를 따라가면 크기 창은 닫는다.
  if (state.fixed && !state.locked) sizeOpen = false;
  // 크기를 입력하는 동안에는 입력칸이 달아나지 않게 자리를 지킨다.
  if (shown && dock.classList.contains('near') && document.activeElement?.tagName === 'INPUT') {
    showSizePanel();
    return;
  }
  dock.classList.toggle('near', shown);
  if (!shown) {
    dock.removeAttribute('style');
    showSizePanel();
    return;
  }
  const gap = 10;
  const { offsetWidth: width, offsetHeight: height } = dock;
  const left = Math.max(4, Math.min(box.right - width, window.innerWidth - width - 4));
  const bottom = Math.min(box.bottom, window.innerHeight);
  let top = box.bottom + gap;
  if (top + height > window.innerHeight) {
    top = bottom - gap - height;
    if (bottom - box.top < height + gap * 2) {
      top = box.top - gap - height;
      // 위에 있는 크기 표시와 겹치면 그 위로 올린다.
      const label = $('info').getBoundingClientRect();
      if (label.right > left && label.left < left + width && label.bottom > top && label.top < top + height) {
        top = label.top - height - 6;
      }
      top = Math.max(4, top);
    }
  }
  Object.assign(dock.style, { left: `${left}px`, top: `${top}px` });
  showSizePanel();
}

// 크기 창은 버튼 줄 아래에 펴고, 자리가 없으면 위에 편다. 버튼 줄은 움직이지 않는다.
let sizeOpen = false;

function showSizePanel() {
  const panel = $('size-panel');
  const shown = sizeOpen && state.fixed && !$('actions').hidden;
  panel.hidden = !shown;
  $('size').setAttribute('aria-expanded', String(shown));
  if (!shown) return;
  const bar = $('actions').getBoundingClientRect();
  panel.classList.toggle('up', bar.bottom + 6 + panel.offsetHeight > window.innerHeight);
}

function openSize(open) {
  sizeOpen = open;
  if (!open) document.activeElement?.blur();
  showSizePanel();
}

// 크기 표시와 키 안내를 한 줄로 놓는다. 영역 위에 자리가 없으면 영역 안쪽 위에,
// 고른 영역이 없으면 화면 가운데에 둔다.
function placeInfo(box) {
  const info = $('info');
  const { offsetWidth: width, offsetHeight: height } = info;
  const left = box ? box.left : (window.innerWidth - width) / 2;
  let top = (window.innerHeight - height) / 2;
  if (box) top = box.top >= height + 12 ? box.top - height - 10 : box.top + 10;
  info.style.left = `${Math.max(4, Math.min(left, window.innerWidth - width - 4))}px`;
  info.style.top = `${top}px`;
}

function inputSize() {
  const read = (id) => Number($(id).value.trim());
  const size = [read('width'), read('height')];
  const valid = size.every((v) => Number.isInteger(v) && v >= 1 && v <= 100000);
  if (!valid) showMessage('가로와 세로는 1 이상의 숫자로 입력하세요');
  return valid ? size : null;
}

// 고정 크기 입력 줄을 보이고, 입력한 크기의 틀을 놓는다.
function useFixed() {
  const size = inputSize();
  if (!size) return;
  showMessage('');
  for (const button of $('presets').children) {
    button.classList.toggle('on', button.textContent === `${size[0]}×${size[1]}`);
  }
  send('set_mode', { size, view: viewSize() });
}

function drawPresets(presets) {
  $('presets').replaceChildren(...presets.map(([w, h]) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = `${w}×${h}`;
    button.addEventListener('click', () => {
      $('width').value = w;
      $('height').value = h;
      useFixed();
    });
    return button;
  }));
}

// 저장 요청. 성공하면 프로그램이 끝나고, 실패하면 이유를 보여 준다.
function save(command, args) {
  if (busy) return;
  busy = true;
  showMessage('');
  chain
    .then(() => invoke(command, args))
    .catch((error) => { busy = false; showMessage(String(error)); });
}

function confirmSelection() {
  if (!state.rect) {
    showMessage('먼저 영역을 고르세요');
    return;
  }
  save('confirm');
}

function chooseMonitor(number) {
  chosen = number;
  [...$('cards').children].forEach((card, i) => card.classList.toggle('on', i + 1 === number));
}

function fullScreen() {
  if (info.monitors.length === 1) {
    save('capture_monitor', { number: 1 });
    return;
  }
  chooseMonitor(info.number);
  $('chooser').hidden = false;
  document.activeElement.blur();
}

// 녹화는 영역을 끌어 놓으면 바로 준비 화면으로 간다. 실수로 만든 아주 작은 영역은 넘기지 않는다.
const SMALLEST = 32;

function startRecordingSetup() {
  const rect = state.rect;
  if (info.purpose === 'record' && rect && rect.w >= SMALLEST && rect.h >= SMALLEST) {
    save('confirm_record');
  }
}

const stage = $('stage');
stage.addEventListener('pointerdown', (event) => {
  if (event.button !== 0) return;
  document.activeElement.blur();
  showMessage('');
  pressing = true;
  showHint(state);
  const onRect = event.target === $('rect');
  if (state.fixed && !(state.locked && (onRect || event.target.dataset.kind))) {
    pointer('click', event, null);
    return;
  }
  const kind = event.target.dataset.kind || (onRect ? 'move' : 'new');
  // 위치를 정한 틀은 끌면 옮기고, 끌지 않고 누르면 다시 마우스를 따라간다.
  press = state.fixed && onRect ? [event.clientX, event.clientY] : null;
  dragging = true;
  stage.setPointerCapture(event.pointerId);
  pointer('start', event, kind);
});
// 이 거리(화면 좌표)를 넘지 않으면 끌기가 아니라 클릭이다.
const CLICK = 4;
let press = null;
stage.addEventListener('pointermove', (event) => {
  if (press && Math.hypot(event.clientX - press[0], event.clientY - press[1]) >= CLICK) press = null;
  if (dragging) queueMove('drag', event);
  else if (state.fixed) queueMove('hover', event);
});
const endDrag = (event) => {
  if (!dragging) return;
  dragging = false;
  const clicked = press !== null && event.type === 'pointerup';
  press = null;
  pointer('end', event, null);
  if (clicked) pointer('click', event, null);
  chain.then(startRecordingSetup);
};
stage.addEventListener('pointerup', endDrag);
stage.addEventListener('pointercancel', endDrag);
const release = () => {
  if (!pressing) return;
  pressing = false;
  chain.then(() => showHint(state));
};
window.addEventListener('pointerup', release);
window.addEventListener('pointercancel', release);
document.documentElement.addEventListener('mouseenter', () => invoke('focus').catch(() => {}));
document.addEventListener('contextmenu', (event) => event.preventDefault());

const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
document.addEventListener('keydown', (event) => {
  if (event.isComposing) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    // 크기 창이 열려 있으면 그것만 닫는다.
    if (!$('size-panel').hidden) openSize(false);
    else invoke('cancel');
    return;
  }
  // 저장 키. 누르고 있어도 한 번만 받는다.
  const saveKey = event.key === 'Enter' || event.key === ' ';
  if (!$('chooser').hidden) {
    const number = Number(event.key);
    if (number >= 1 && number <= info.monitors.length) chooseMonitor(number);
    if (saveKey) {
      event.preventDefault();
      if (!event.repeat) save('capture_monitor', { number: chosen });
    }
    return;
  }
  if (event.target.tagName === 'INPUT') {
    if (event.key === 'Enter') event.target.blur();
    return;
  }
  if (saveKey) {
    // 버튼에 포커스가 있어도 스페이스가 그 버튼을 누르지 않게 한다.
    event.preventDefault();
    if (!event.repeat) confirmSelection();
  } else if (arrows[event.key]) {
    event.preventDefault();
    const step = event.shiftKey ? 10 : 1;
    const [x, y] = arrows[event.key];
    send('nudge', { dx: x * step, dy: y * step, view: viewSize() });
  }
});

$('shot').addEventListener('click', confirmSelection);
$('quit').addEventListener('click', () => invoke('cancel'));
$('size').addEventListener('click', () => openSize($('size-panel').hidden));
$('size-close').addEventListener('click', () => openSize(false));
for (const id of ['width', 'height']) {
  // 치는 중에 영역이 흔들리지 않게, 녹화의 크기 창처럼 입력을 마치면 적용한다.
  $(id).addEventListener('change', useFixed);
  // 입력을 마치면 바뀐 영역 곁으로 옮긴다. 옆 입력칸으로 가는 중이면 그대로 둔다.
  $(id).addEventListener('blur', () => setTimeout(() => {
    if (!$('rect').hidden) placeDock($('rect').getBoundingClientRect());
  }));
}
$('save-preset').addEventListener('click', () => {
  const size = inputSize();
  if (!size) return;
  invoke('save_preset', { width: size[0], height: size[1] })
    .then((presets) => { drawPresets(presets); useFixed(); })
    .catch((error) => showMessage(String(error)));
});
$('chooser-cancel').addEventListener('click', () => invoke('cancel'));
$('chooser-ok').addEventListener('click', () => save('capture_monitor', { number: chosen }));

async function start() {
  appWindow.listen('cleared', () => render({ ...state, rect: null }));
  info = await invoke('init');
  const mine = info.monitors.find((m) => m.number === info.number);
  image = { w: mine.width, h: mine.height };
  drawPresets(info.presets);
  if (info.purpose === 'scroll') {
    // 영역을 정한 뒤 저장하지 않고 스크롤 캡처를 시작한다.
    // 같은 버튼을 스크롤 캡처 시작으로 쓴다.
    $('shot').innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 5l5 5 5-5M7 13l5 5 5-5"/></svg>';
    $('shot').dataset.tip = '스크롤 캡처 시작 (Space·Enter)';
    $('shot').ariaLabel = $('shot').dataset.tip;
    $('save-hint').textContent = 'Space·Enter 시작';
  }
  if (info.purpose === 'record') {
    $('drm-text').textContent = '저작권 보호(DRM) 영상(넷플릭스 등)은 검게 녹화됩니다';
  }
  showHint({ rect: null, fixed: info.mode === 'fixed', locked: false });
  placeInfo(null);
  $('cards').replaceChildren(...info.monitors.map((m) => {
    const card = document.createElement('button');
    card.type = 'button';
    const name = document.createElement('span');
    name.textContent = `모니터 ${m.number} · ${m.builtin ? '내장 디스플레이' : '외장 모니터'}`;
    const size = document.createElement('small');
    size.textContent = `${m.width} × ${m.height} 픽셀 · 배율 ${m.scale}배`;
    const number = document.createElement('b');
    number.textContent = m.number;
    card.append(number, name, size);
    card.addEventListener('click', () => chooseMonitor(m.number));
    return card;
  }));
  const screen = $('screen');
  screen.src = convertFileSrc(appWindow.label, 'frame');
  await screen.decode();
  await invoke('ready');
  if (info.mode === 'fixed') {
    [$('width').value, $('height').value] = info.fixed_size;
    useFixed();
  }
  // 전체 화면은 모니터가 둘 이상일 때만 이 화면을 거친다. 선택 창은 첫 모니터에만 띄운다.
  if (info.mode === 'full' && info.number === 1) fullScreen();
}

start().catch((error) => invoke('fail', { message: String(error) }));
