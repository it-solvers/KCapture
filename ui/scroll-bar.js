// 영역 오른쪽 아래의 작은 조작 단추. 상태는 Rust가 보내고, 여기서는 그리고 요청만 보낸다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const $ = (id) => document.getElementById(id);

let progress = null;

function showMessage(text) {
  $('message').textContent = text;
  $('message').hidden = !text;
}

const send = (command) => invoke('scroll_command', { command })
  .catch((error) => showMessage(String(error)));

const NOTICES = {
  lost: '겹치는 곳을 못 찾아 붙이지 않았습니다',
  end: '끝입니다. ✓를 눌러 저장하세요',
  full: '최대 높이입니다. ✓ 저장 또는 ＋ 나눠 계속',
  input: '스크롤을 보내지 못했습니다',
};

function render(next) {
  progress = next;
  $('length').textContent = `${next.height.toLocaleString()}px`;
  const full = next.notice === 'full';
  $('split').hidden = !full;
  $('next').hidden = full;
  $('next').disabled = next.busy;
  $('next').classList.toggle('busy', next.busy);
  $('next').classList.toggle('locked', !next.can_scroll);
  $('next').title = next.can_scroll ? '다음 쪽 (Space)' : '손쉬운 사용 권한 허용';
  let message = NOTICES[next.notice] ?? '';
  if (!next.can_scroll) message = '손쉬운 사용 권한이 필요합니다. 파란 버튼을 눌러 허용하세요';
  if (next.saving) message = '저장하는 중…';
  showMessage(message);
  if (next.saving) {
    for (const button of document.querySelectorAll('button')) button.disabled = true;
  }
}

function nextPage() {
  if (!progress || progress.busy) return;
  send(progress.can_scroll ? 'next' : 'permission');
}

$('next').addEventListener('click', nextPage);
$('split').addEventListener('click', () => send('split'));
$('finish').addEventListener('click', () => send('finish'));
$('cancel').addEventListener('click', () => send('cancel'));
document.addEventListener('keydown', (event) => {
  if (event.repeat || !['Escape', 'Enter', ' '].includes(event.key)) return;
  event.preventDefault();
  if (event.key === 'Escape') send('cancel');
  else if (event.key === 'Enter') send('finish');
  else if (progress?.notice !== 'full') nextPage();
});

appWindow.listen('scroll-progress', (event) => render(event.payload));
invoke('scroll_view').then((view) => render(view.progress));
