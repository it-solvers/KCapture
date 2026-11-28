'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const show = (error) => { $('message').textContent = String(error); };

$('ok').addEventListener('click', () => invoke('close_window'));
// 영상은 옮겨 저장하는 데 시간이 걸릴 수 있어, 끝날 때까지 다시 누르지 못하게 한다.
function run(command) {
  const buttons = [...document.querySelectorAll('button')];
  buttons.forEach((b) => { b.disabled = true; });
  invoke(command).catch(show).finally(() => buttons.forEach((b) => { b.disabled = false; }));
}

$('retry').addEventListener('click', () => run('retry_save'));
$('elsewhere').addEventListener('click', () => run('save_elsewhere'));
$('video-retry').addEventListener('click', () => run('retry_save'));
$('video-elsewhere').addEventListener('click', () => run('save_elsewhere'));
$('reveal').addEventListener('click', () => invoke('reveal_unsaved').catch(show));
$('copy').addEventListener('click', () => invoke('copy_failed')
  .then(() => { $('copy').textContent = '복사했습니다'; })
  .catch(show));

invoke('notice_info').then((info) => {
  $('title').textContent = info.title;
  $('message').textContent = info.message;
  $('save-actions').hidden = info.kind !== 'image';
  $('video-actions').hidden = info.kind !== 'video';
  $('ok-actions').hidden = info.kind !== 'message';
}).catch(show);
