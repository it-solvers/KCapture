// 녹화를 시작하기 전에 녹화할 크기를 숫자나 프리셋으로 고른다. 왼쪽 위는 그대로 둔다.
'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

function showMessage(text) {
  $('message').textContent = text;
  $('message').hidden = !text;
}

function mark() {
  const now = `${$('width').value}×${$('height').value}`;
  for (const button of $('presets').children) button.classList.toggle('on', button.textContent === now);
}

function show([width, height]) {
  $('width').value = width;
  $('height').value = height;
  mark();
}

function inputSize() {
  const size = ['width', 'height'].map((id) => Number($(id).value.trim()));
  const valid = size.every((v) => Number.isInteger(v) && v >= 1 && v <= 100000);
  showMessage(valid ? '' : '가로와 세로는 1 이상의 숫자로 입력하세요');
  return valid ? size : null;
}

function apply() {
  const size = inputSize();
  if (!size) return;
  invoke('record_set_size', { width: size[0], height: size[1] })
    .then((fitted) => {
      show(fitted);
      if (fitted[0] !== size[0] || fitted[1] !== size[1]) showMessage('화면에 맞게 크기를 바꿨습니다');
    })
    .catch((error) => showMessage(String(error)));
}

function drawPresets(presets) {
  $('presets').replaceChildren(...presets.map(([width, height]) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = `${width}×${height}`;
    button.addEventListener('click', () => {
      show([width, height]);
      apply();
    });
    return button;
  }));
  mark();
}

// 숫자는 입력을 마치면(Enter 또는 다른 곳 누르기) 적용한다.
for (const id of ['width', 'height']) {
  $(id).addEventListener('change', apply);
}
$('save').addEventListener('click', () => {
  const size = inputSize();
  if (!size) return;
  invoke('record_save_preset', { width: size[0], height: size[1] })
    .then(drawPresets)
    .catch((error) => showMessage(String(error)));
});
const close = () => invoke('record_size').catch(console.error);
$('close').addEventListener('click', close);
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') close();
});
// 테두리의 손잡이로 바꾼 크기.
window.__TAURI__.webviewWindow.getCurrentWebviewWindow()
  .listen('record-size-changed', ({ payload }) => {
    showMessage('');
    show(payload);
  });
invoke('record_size_view')
  .then((view) => {
    drawPresets(view.presets);
    show([view.width, view.height]);
  })
  .catch((error) => showMessage(String(error)));
