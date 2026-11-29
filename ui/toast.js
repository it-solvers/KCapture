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

$('open').addEventListener('click', () => invoke('toast_open'));
$('reveal').addEventListener('click', () => invoke('toast_reveal'));
$('close').addEventListener('click', () => invoke('close_window'));

invoke('toast_info').then((info) => {
  const seconds = info.video_seconds;
  const video = seconds !== null;
  const detail = video
    ? lengthText(seconds)
    : `${info.width}×${info.height}`;
  $('file').textContent = `${info.file_name} · ${detail}`;
  $('copied').hidden = !info.copied;
  if (info.scroll) document.querySelector('.text b').textContent = '스크롤 캡처를 저장했습니다';
  if (video) {
    document.querySelector('.text b').textContent = '영상을 저장했습니다';
    $('thumb').hidden = true;
  } else {
    $('thumb').src = convertFileSrc(label, 'frame');
  }
});
