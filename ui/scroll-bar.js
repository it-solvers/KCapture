// 영역에 붙는 조작 막대. 상태는 Rust가 보내고, 여기서는 그리고 요청만 보낸다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const $ = (id) => document.getElementById(id);

let progress = null;

const send = (command) => invoke('scroll_command', { command })
  .catch((error) => { $('message').textContent = String(error); });

const HINT = '"다음 쪽"을 누를 때마다 내려가며 이어 붙입니다';
const NOTICES = {
  lost: '겹치는 부분을 찾지 못해 붙이지 않았습니다. 여기까지 저장하려면 "캡처 완료"를 누르세요',
  end: '더 이어 붙일 것이 없습니다. 끝까지 왔다면 "캡처 완료"를 누르세요',
  full: '최대 높이에 닿았습니다. 여기까지 저장하거나, 나눠 저장하며 계속할 수 있습니다',
  input: '스크롤을 보내지 못했습니다. 여기까지 저장하거나 취소해 주세요',
};

function render(next) {
  progress = next;
  $('length').textContent = `${next.height.toLocaleString()}px`;
  $('max').textContent = next.max_height ? ` / ${next.max_height.toLocaleString()}` : ' (나눠 저장)';
  const full = next.notice === 'full';
  $('split').hidden = !full;
  $('next').hidden = full;
  if (!next.can_scroll) {
    $('next').innerHTML = '';
    $('next').textContent = '"다음 쪽" 권한 허용';
    $('next').disabled = false;
  } else {
    $('next').innerHTML = next.busy ? '내려가는 중…' : '⏬ 다음 쪽 <small>Space</small>';
    $('next').disabled = next.busy;
  }
  let message = NOTICES[next.notice] ?? HINT;
  if (!next.can_scroll && next.notice === 'none') {
    message = '스크롤 캡처에는 손쉬운 사용 권한이 필요합니다. 허용한 뒤 "다음 쪽"을 누르세요';
  }
  if (next.saving) message = '저장하는 중입니다…';
  $('message').textContent = message;
  $('message').className = next.notice === 'none' && next.can_scroll ? '' : 'warn';
  for (const button of document.querySelectorAll('button')) {
    if (next.saving) button.disabled = true;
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
