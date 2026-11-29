// 녹화 조작 버튼. 상태는 Rust가 보내고, 여기서는 그리고 요청만 보낸다.
'use strict';

let startKey = '⌥⇧5';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const $ = (id) => document.getElementById(id);

let waiting = false;

const send = (command) => invoke('record_command', { command }).catch(console.error);

function clock(seconds) {
  const two = (n) => String(n).padStart(2, '0');
  const hours = Math.floor(seconds / 3600);
  const rest = `${two(Math.floor(seconds / 60) % 60)}:${two(seconds % 60)}`;
  return hours ? `${hours}:${rest}` : rest;
}

// 마우스를 올렸을 때 보이는 이름.
function name(button, text) {
  button.dataset.tip = text;
  button.ariaLabel = text;
}

function render(progress) {
  waiting = progress.phase === 'waiting';
  const saving = progress.phase === 'saving';
  const counting = progress.phase === 'countdown';
  document.body.classList.toggle('paused', progress.paused);
  $('time').textContent = counting ? `${progress.count}초`
    : !saving ? clock(progress.seconds)
      : progress.percent == null ? '저장 중…' : `마무리 중 ${progress.percent}%`;
  $('start').hidden = !(waiting || counting);
  name($('start'), counting ? '바로 시작' : `녹화 시작 (${startKey})`);
  $('start-icon').toggleAttribute('hidden', counting);
  $('skip-icon').toggleAttribute('hidden', !counting);
  $('cursor').hidden = !waiting;
  $('size').hidden = !waiting;
  $('cancel').hidden = !(waiting || counting);
  $('dot').hidden = waiting;
  $('time').hidden = waiting;
  for (const id of ['pause', 'stop']) $(id).hidden = waiting || counting;
  $('pause').disabled = saving;
  $('stop').disabled = saving;
  const label = progress.paused ? '계속 녹화' : '일시정지';
  name($('pause'), label);
  $('pause-icon').toggleAttribute('hidden', progress.paused);
  $('resume-icon').toggleAttribute('hidden', !progress.paused);
}

$('start').addEventListener('click', () => send('start'));
$('cursor').addEventListener('click', () => invoke('record_cursor').catch(console.error));
$('size').addEventListener('click', () => invoke('record_size').catch(console.error));
$('pause').addEventListener('click', () => send('pause'));
$('stop').addEventListener('click', () => send('stop'));
$('cancel').addEventListener('click', () => send('stop'));
// 시작 전의 Esc는 Rust가 어느 창에 있어도 받는다. 등록하지 못했을 때를 위해 이 창에서도 받는다.
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && waiting) send('stop');
});

// 녹화 시작 키는 설정에서 바꿀 수 있어 받아 온다.
invoke('record_start_key').then((key) => {
  startKey = key;
  if (waiting) name($('start'), `녹화 시작 (${startKey})`);
});
appWindow.listen('record-progress', (event) => render(event.payload));
invoke('record_view').then((view) => render(view.progress));
