// 녹화 영역 바깥의 테두리. 클릭은 아래 창으로 넘어간다. 시작하기 전에는 손잡이에 마우스를 올린
// 동안만 이 창이 클릭을 받아, 영역의 크기와 위치를 고칠 수 있다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const region = document.getElementById('region');

const leader = document.getElementById('leader');
const number = document.getElementById('number');
const sweep = document.getElementById('sweep');
// 부채꼴을 그리는 원의 둘레. 선의 굵기가 반지름의 두 배라 원판처럼 칠해진다.
const AROUND = 2 * Math.PI * sweep.r.baseVal.value;
let counted = 0;

// 영화 필름의 카운트다운처럼 1초마다 부채꼴이 한 바퀴 돌고 숫자가 바뀐다.
function countDown(left) {
  number.textContent = left;
  sweep.getAnimations().forEach((a) => a.cancel());
  sweep.animate([{ strokeDashoffset: AROUND }, { strokeDashoffset: 0 }], { duration: 1000, fill: 'forwards' });
  number.animate([{ transform: 'scale(1.25)', opacity: 0.4 }, { transform: 'scale(1)', opacity: 1 }], { duration: 180 });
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
}

// 이동 손잡이를 영역 위에 둘 자리(record_adjust.rs와 같은 값). 없으면 안에 둔다.
const GRIP_ABOVE = 28;
const MIN_SIDE = 40;
let area = [0, 0, 0, 0];

function place(next) {
  area = next;
  const [x, y, w, h] = area;
  Object.assign(region.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
  region.classList.toggle('low', y < GRIP_ABOVE);
  // 카운트다운 원의 크기와 안내의 너비는 영역에 맞춘다.
  leader.style.setProperty('--text', `${Math.max(Math.min(w - 24, 520), 260)}px`);
  leader.style.setProperty('--dial', `${Math.round(Math.min(Math.max(Math.min(w * 0.4, h * 0.55), 110), 260))}px`);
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
  const direction = down.target.dataset.d;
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
invoke('record_view').then((view) => {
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

