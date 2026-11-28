'use strict';

const { invoke, convertFileSrc } = window.__TAURI__.core;
const label = window.__TAURI__.webviewWindow.getCurrentWebviewWindow().label;
const $ = (id) => document.getElementById(id);

$('open').addEventListener('click', () => invoke('toast_open'));
$('reveal').addEventListener('click', () => invoke('toast_reveal'));
$('close').addEventListener('click', () => invoke('close_window'));

invoke('toast_info').then((info) => {
  const seconds = info.video_seconds;
  const video = seconds !== null;
  const detail = video
    ? `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
    : `${info.width}×${info.height}`;
  $('file').textContent = `${info.file_name} · ${detail}`;
  $('copied').hidden = !info.copied;
  if (video) {
    document.querySelector('.text b').textContent = '영상을 저장했습니다';
    $('thumb').hidden = true;
  } else {
    $('thumb').src = convertFileSrc(label, 'frame');
  }
});
