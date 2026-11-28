// 녹화 영역 바깥의 테두리. 클릭은 아래 창으로 넘어간다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const region = document.getElementById('region');

const count = document.getElementById('count');

function render(progress) {
  count.hidden = progress.phase !== 'countdown';
  count.textContent = progress.count;
  // 시작 전에는 점선으로 아직 녹화하지 않음을 알린다.
  region.classList.toggle('waiting', ['waiting', 'countdown'].includes(progress.phase));
  region.classList.toggle('paused', progress.paused);
}

appWindow.listen('record-progress', (event) => render(event.payload));
invoke('record_view').then((view) => {
  const [x, y, w, h] = view.region;
  Object.assign(region.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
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

