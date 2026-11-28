// 녹화를 시작하기 전에 커서를 고른다. 고른 값은 설정에 저장돼 다음에도 쓴다.
'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

function show(view) {
  $('pick').replaceChildren(CursorPick.build(view.settings.video, (key, value) => {
    invoke('settings_change', { change: { key, value } }).then(show).catch(console.error);
  }, { hideable: true }));
}

$('close').addEventListener('click', () => invoke('record_cursor').catch(console.error));
invoke('settings_view').then(show).catch(console.error);
