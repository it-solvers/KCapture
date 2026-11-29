// 단추 곁에 여는 창의 높이를 내용에 맞춰 스크롤이 생기지 않게 한다. 글꼴 적용이나 안내 문구로
// 내용의 높이가 바뀔 때마다 다시 맞춘다.
'use strict';

new ResizeObserver(([entry]) => {
  window.__TAURI__.core.invoke('record_panel_fit', { height: entry.target.offsetHeight })
    .catch(console.error);
}).observe(document.querySelector('main'));
