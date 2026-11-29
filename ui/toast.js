'use strict';

const { invoke, convertFileSrc } = window.__TAURI__.core;
const label = window.__TAURI__.webviewWindow.getCurrentWebviewWindow().label;
const $ = (id) => document.getElementById(id);

// 영상 길이. 캡처 목록과 같다. 예: 3:05, 1:02:07
function lengthText(seconds) {
  const two = (n) => String(n).padStart(2, '0');
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  return hours ? `${hours}:${two(minutes)}:${two(seconds % 60)}` : `${minutes}:${two(seconds % 60)}`;
}

invoke('toast_info').then((info) => {
  const seconds = info.video_seconds;
  const video = seconds !== null;
  const detail = video ? lengthText(seconds) : `${info.width}×${info.height}`;
  $('file').textContent = `${info.file_name} · ${detail}`;
  $('copied').hidden = !info.copied;
  if (info.scroll) $('title').textContent = '스크롤 캡처를 저장했습니다';
  if (video) {
    $('title').textContent = '영상을 저장했습니다';
    return;
  }
  // 작은 그림이 없는 아주 긴 이미지는 자리를 비운다.
  $('thumb').onload = () => { $('thumb').hidden = false; };
  $('thumb').src = convertFileSrc(label, 'frame');
});
