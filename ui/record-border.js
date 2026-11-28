// 녹화 영역 바깥의 테두리와 시작 전 숫자를 그린다. 클릭은 아래 창으로 넘어간다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const region = document.getElementById('region');
const count = document.getElementById('count');

function render(progress) {
  count.hidden = progress.phase !== 'countdown' || !progress.count;
  count.textContent = progress.count;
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
