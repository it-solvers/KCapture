'use strict';

const { invoke, convertFileSrc } = window.__TAURI__.core;
const label = window.__TAURI__.webviewWindow.getCurrentWebviewWindow().label;
const $ = (id) => document.getElementById(id);

$('open').addEventListener('click', () => invoke('toast_open'));
$('reveal').addEventListener('click', () => invoke('toast_reveal'));
$('close').addEventListener('click', () => invoke('close_window'));

invoke('toast_info').then((info) => {
  $('file').textContent = `${info.file_name} · ${info.width}×${info.height}`;
  $('copied').hidden = !info.copied;
  $('thumb').src = convertFileSrc(label, 'frame');
});
