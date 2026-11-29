// 녹화 영역의 테두리. 클릭은 아래 창으로 넘어간다. 시작하기 전에는 마우스가 영역 위에 있는 동안
// 이 창이 클릭을 받아, 안을 끌면 옮기고 모서리와 변을 끌면 크기를 바꾼다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const region = document.getElementById('region');

// 저작권 보호 영상 안내는 시작 전에만 영역 가운데에 둔다. 영역이 작으면 밖으로 넘친다. 크기·커서
// 창이 열려 있으면 그 창을 가리지 않게 감춘다.
const drm = document.getElementById('drm');
let waiting = false;
let panelOpen = false;
// 녹화할 크기. 영역 위 왼쪽에 두고, 자리가 없거나 조작 버튼이 위에 있으면 안쪽 위에 둔다.
const sizeLabel = document.getElementById('size-label');
// 조작 버튼 창의 높이와 영역과의 사이(record_window.rs와 같은 값).
const BAR_ROOM = 90;
// 이보다 큰 영역은 30프레임까지만 녹화한다(ffmpeg.rs와 같은 값).
const LARGE = 3840 * 2160;
let scale = 1;

function placeSize() {
  sizeLabel.hidden = !waiting || panelOpen;
  if (sizeLabel.hidden) return;
  const [x, y, w, h] = area;
  const [wide, tall] = [Math.round(w * scale), Math.round(h * scale)];
  document.getElementById('size-text').textContent = `${wide} × ${tall} 픽셀${wide * tall > LARGE ? ' · 최대 30프레임' : ''}`;
  const { offsetWidth: width, offsetHeight: height } = sizeLabel;
  const barAbove = y + h + BAR_ROOM > innerHeight && y >= BAR_ROOM;
  const above = y - height - 14;
  sizeLabel.style.left = `${Math.max(4, Math.min(x, innerWidth - width - 4))}px`;
  sizeLabel.style.top = `${above >= 4 && !barAbove ? above : y + 14}px`;
}

const leader = document.getElementById('leader');
const number = document.getElementById('number');
const sweep = document.getElementById('sweep');
// 도는 테의 둘레.
const AROUND = 2 * Math.PI * sweep.r.baseVal.value;
let counted = 0;

// 1초마다 테가 한 바퀴 돌고 숫자가 바뀐다.
function countDown(left) {
  number.textContent = left;
  sweep.getAnimations().forEach((a) => a.cancel());
  sweep.animate([{ strokeDashoffset: AROUND }, { strokeDashoffset: 0 }], { duration: 1000, fill: 'forwards' });
}

function render(progress) {
  leader.hidden = progress.phase !== 'countdown';
  if (leader.hidden) counted = 0;
  else if (progress.count !== counted) {
    counted = progress.count;
    countDown(counted);
  }
  // 시작 전에는 점선으로 아직 녹화하지 않음을 알린다.
  region.classList.toggle('waiting', ['waiting', 'countdown'].includes(progress.phase));
  region.classList.toggle('editable', progress.phase === 'waiting');
  region.classList.toggle('paused', progress.paused);
  waiting = progress.phase === 'waiting';
  placeNotice();
}

function placeNotice() {
  placeSize();
  drm.hidden = !waiting || panelOpen;
  if (drm.hidden) return;
  const [x, y, w, h] = area;
  const { offsetWidth: width, offsetHeight: height } = drm;
  const inside = (at, length, screen) => Math.max(4, Math.min(at, screen - length - 4));
  drm.style.left = `${inside(x + (w - width) / 2, width, innerWidth)}px`;
  drm.style.top = `${inside(y + (h - height) / 2, height, innerHeight)}px`;
}

const MIN_SIDE = 40;
let area = [0, 0, 0, 0];

function place(next) {
  area = next;
  const [x, y, w, h] = area;
  Object.assign(region.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
  // 안내의 너비는 영역에 맞춘다.
  leader.style.setProperty('--text', `${Math.max(Math.min(w - 24, 520), 260)}px`);
  placeNotice();
}

// 끈 거리만큼 바꾼 영역. 화면을 벗어나지 않고 너무 작아지지 않게 한다.
function dragged([x, y, w, h], direction, dx, dy) {
  const limit = (value, low, high) => Math.min(Math.max(value, low), high);
  if (direction === 'move') {
    return [limit(x + dx, 0, innerWidth - w), limit(y + dy, 0, innerHeight - h), w, h];
  }
  let [left, top, right, bottom] = [x, y, x + w, y + h];
  if (direction.includes('w')) left = limit(left + dx, 0, right - MIN_SIDE);
  if (direction.includes('e')) right = limit(right + dx, left + MIN_SIDE, innerWidth);
  if (direction.includes('n')) top = limit(top + dy, 0, bottom - MIN_SIDE);
  if (direction.includes('s')) bottom = limit(bottom + dy, top + MIN_SIDE, innerHeight);
  return [left, top, right - left, bottom - top];
}

region.addEventListener('pointerdown', (down) => {
  // 손잡이와 변이 아닌 안쪽은 이동이다.
  const inside = down.target === region && region.classList.contains('editable');
  const direction = down.target.dataset.d || (inside ? 'move' : null);
  if (!direction || down.button !== 0) return;
  down.preventDefault();
  const handle = down.target;
  const from = area;
  const move = (event) => {
    place(dragged(from, direction, event.clientX - down.clientX, event.clientY - down.clientY));
    invoke('record_region', { region: area, done: false });
  };
  const end = () => {
    handle.removeEventListener('pointermove', move);
    handle.removeEventListener('lostpointercapture', end);
    // 화면 픽셀에 맞춘 영역을 돌려받는다.
    invoke('record_region', { region: area, done: true }).then(place);
  };
  handle.setPointerCapture(down.pointerId);
  handle.addEventListener('pointermove', move);
  handle.addEventListener('lostpointercapture', end);
});

appWindow.listen('record-progress', (event) => render(event.payload));
// 크기 창에서 바꾼 영역.
appWindow.listen('record-region', (event) => place(event.payload));
appWindow.listen('record-panel', (event) => {
  panelOpen = event.payload;
  placeNotice();
});
// 녹화 시작 키는 설정에서 바꿀 수 있어 받아 온다.
invoke('record_start_key').then((key) => {
  document.getElementById('start-hint').textContent = `${key} 녹화 시작`;
  if (waiting) placeSize();
});
invoke('record_view').then((view) => {
  scale = view.scale;
  place(view.region);
  render(view.progress);
  region.hidden = false;
  // 화면에 그려진 다음 알려야 선택 화면이 끊김 없이 바뀐다.
  requestAnimationFrame(() => requestAnimationFrame(() => invoke('record_drawn')));
});

// 영상에 들어갈 커서와 클릭 원을 화면에도 그린다. 원의 크기와 시간은 영상과 같다.
const cursor = document.getElementById('cursor');
const RIPPLE = { from: 10, to: 34, time: 500 };
let hot = [0, 0];

function draw(picture, scale) {
  cursor.width = picture.width;
  cursor.height = picture.height;
  const pixels = new ImageData(picture.width, picture.height);
  const from = picture.data;
  for (let i = 0; i < from.length; i += 4) {
    // 색에 불투명도가 곱해진 파랑·초록·빨강을 화면 그림의 형식으로 바꾼다.
    const alpha = from[i + 3];
    const plain = (v) => (alpha ? Math.min(255, Math.round((v * 255) / alpha)) : 0);
    pixels.data.set([plain(from[i + 2]), plain(from[i + 1]), plain(from[i]), alpha], i);
  }
  cursor.getContext('2d').putImageData(pixels, 0, 0);
  cursor.style.width = `${picture.width / scale}px`;
  cursor.style.height = `${picture.height / scale}px`;
  hot = [picture.hot[0] / scale, picture.hot[1] / scale];
}

function ripple([x, y]) {
  const ring = document.createElement('div');
  ring.className = 'ripple';
  Object.assign(ring.style, { left: `${x}px`, top: `${y}px` });
  document.body.insertBefore(ring, cursor);
  const size = (radius) => `${radius * 2}px`;
  ring.animate([
    { width: size(RIPPLE.from), height: size(RIPPLE.from), opacity: 1 },
    { width: size(RIPPLE.to), height: size(RIPPLE.to), opacity: 0 },
  ], { duration: RIPPLE.time, fill: 'forwards' }).onfinish = () => ring.remove();
}

appWindow.listen('record-cursor-live', ({ payload }) => {
  if (payload.picture) draw(payload.picture, payload.scale);
  cursor.hidden = !payload.at;
  if (!payload.at) return;
  cursor.style.left = `${payload.at[0] - hot[0]}px`;
  cursor.style.top = `${payload.at[1] - hot[1]}px`;
  if (payload.clicked) ripple(payload.at);
});

