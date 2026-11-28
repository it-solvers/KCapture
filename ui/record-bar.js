// 녹화 조작 단추. 상태는 Rust가 보내고, 여기서는 그리고 요청만 보낸다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const $ = (id) => document.getElementById(id);

const send = (command) => invoke('record_command', { command }).catch(console.error);

function clock(seconds) {
  const two = (n) => String(n).padStart(2, '0');
  const hours = Math.floor(seconds / 3600);
  const rest = `${two(Math.floor(seconds / 60) % 60)}:${two(seconds % 60)}`;
  return hours ? `${hours}:${rest}` : rest;
}

function render(progress) {
  const countdown = progress.phase === 'countdown';
  const saving = progress.phase === 'saving';
  document.body.classList.toggle('paused', progress.paused);
  $('time').textContent = countdown ? '곧 시작' : saving ? '저장 중…' : clock(progress.seconds);
  $('pause').hidden = countdown;
  $('stop').hidden = countdown;
  $('cancel').hidden = !countdown;
  $('pause').disabled = saving;
  $('stop').disabled = saving;
  const label = progress.paused ? '계속 녹화' : '일시정지';
  $('pause').title = label;
  $('pause').ariaLabel = label;
  $('pause-icon').toggleAttribute('hidden', progress.paused);
  $('resume-icon').toggleAttribute('hidden', !progress.paused);
}

$('pause').addEventListener('click', () => send('pause'));
$('stop').addEventListener('click', () => send('stop'));
$('cancel').addEventListener('click', () => send('stop'));

appWindow.listen('record-progress', (event) => render(event.payload));
invoke('record_view').then((view) => render(view.progress));
