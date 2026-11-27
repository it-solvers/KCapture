'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const show = (error) => { $('message').textContent = String(error); };

$('ok').addEventListener('click', () => invoke('close_window'));
$('retry').addEventListener('click', () => invoke('retry_save').catch(show));
$('elsewhere').addEventListener('click', () => invoke('save_elsewhere').catch(show));
$('copy').addEventListener('click', () => invoke('copy_failed')
  .then(() => { $('copy').textContent = '복사했습니다'; })
  .catch(show));

invoke('notice_info').then((info) => {
  $('title').textContent = info.title;
  $('message').textContent = info.message;
  $('save-actions').hidden = !info.save_failed;
  $('ok-actions').hidden = info.save_failed;
}).catch(show);
