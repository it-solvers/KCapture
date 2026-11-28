// 캡처 중인 영역의 바깥에 테두리를 그린다. 클릭과 스크롤은 아래 창으로 넘어간다.
'use strict';

const { invoke } = window.__TAURI__.core;

invoke('scroll_view').then((view) => {
  const [x, y, w, h] = view.region;
  const region = document.getElementById('region');
  Object.assign(region.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
  // 위에 자리가 없으면 이름표를 숨긴다.
  region.classList.toggle('top', y < 34);
  region.hidden = false;
  // 화면에 그려진 다음 알려야 선택 화면이 끊김 없이 바뀐다.
  requestAnimationFrame(() => requestAnimationFrame(() => invoke('scroll_drawn')));
});
