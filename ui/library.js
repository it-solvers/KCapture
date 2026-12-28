// 캡처 목록 화면. 파일 작업은 Rust가 하고, 화면은 파일 이름만 보낸다.
'use strict';

const { invoke } = window.__TAURI__.core;
const appWindow = window.__TAURI__.webviewWindow.getCurrentWebviewWindow();
const $ = (id) => document.getElementById(id);

const TABS = [['all', '전체'], ['shot', '스크린샷'], ['scroll', '스크롤 캡처'], ['video', '영상']];
const KIND = { shot: '스크린샷', scroll: '스크롤', video: '영상' };

let library = { items: [], folder: '' };
let tab = 'all';
let newest = true;
const checked = new Set();
let dialogAction = null;

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined) continue;
    if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else node[key] = value;
  }
  node.append(...children.filter(Boolean));
  return node;
}

function showMessage(text, info = false) {
  $('message').textContent = text;
  $('message').className = info ? 'info' : '';
  $('message').hidden = !text;
}

function sizeText(bytes) {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)}GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)}MB`;
  return `${Math.max(1, Math.round(bytes / 1024))}KB`;
}

// 영상 길이. 예: 3:05, 1:02:07
function lengthText(seconds) {
  const two = (n) => String(n).padStart(2, '0');
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  return hours ? `${hours}:${two(minutes)}:${two(seconds % 60)}` : `${minutes}:${two(seconds % 60)}`;
}

async function reload() {
  try {
    library = await invoke('library_list');
  } catch (error) {
    showMessage(String(error));
    return;
  }
  const names = new Set(library.items.map((i) => i.name));
  for (const name of checked) if (!names.has(name)) checked.delete(name);
  render();
}

// 파일 작업을 하고 목록을 새로 읽는다. 없어진 파일은 이때 목록에서 빠진다.
async function act(command, args, done) {
  closeMenu();
  showMessage('');
  try {
    await invoke(command, args);
    if (done) showMessage(done, true);
  } catch (error) {
    showMessage(String(error));
  }
  await reload();
}

const open = (item) => act('library_open', { name: item.name });
const reveal = (item) => act('library_reveal', { name: item.name });

function visible() {
  const query = $('search').value.trim().toLocaleLowerCase();
  const items = library.items.filter((i) => (tab === 'all' || i.kind === tab)
    && i.name.toLocaleLowerCase().includes(query));
  return newest ? items : items.slice().reverse();
}

function dateText(date) {
  if (date === library.today) return '오늘';
  if (date === library.yesterday) return '어제';
  return date;
}

function row(item) {
  const meta = [KIND[item.kind], item.dimensions && item.dimensions.join('×'), item.seconds != null && lengthText(item.seconds), sizeText(item.size), item.time]
    .filter(Boolean).join(' · ');
  const box = el('input', {
    type: 'checkbox', checked: checked.has(item.name), ariaLabel: `${item.name} 선택`,
    onchange: (event) => {
      if (event.target.checked) checked.add(item.name);
      else checked.delete(item.name);
      render();
    },
  });
  const button = (text, run, className) => el('button', { type: 'button', textContent: text, className, onclick: run });
  return el('div', {
    className: checked.has(item.name) ? 'row checked' : 'row',
    oncontextmenu: (event) => { event.preventDefault(); openMenu(item, event.clientX, event.clientY); },
    ondblclick: (event) => { if (!event.target.closest('button, input')) open(item); },
  },
  box,
  el('div', { className: `thumb ${item.kind}`, textContent: item.kind === 'video' ? 'MP4' : '' }),
  el('div', { className: 'info-cell' },
    el('div', { className: 'name', textContent: item.name, title: item.name }),
    el('div', { className: 'meta', textContent: meta })),
  el('div', { className: 'actions' },
    button('열기', () => open(item)),
    button('폴더에서 보기', () => reveal(item)),
    button('휴지통으로 이동', () => confirmTrash([item.name]), 'danger')));
}

function emptyView() {
  if (library.items.length) {
    return el('div', { className: 'empty', textContent: '조건에 맞는 파일이 없습니다.' });
  }
  return el('div', { className: 'empty' },
    el('div', { className: 'frame' }),
    el('b', { textContent: '아직 캡처한 파일이 없습니다' }),
    el('div', { textContent: `단축키 ${library.capture_key ?? ''}로 영역을 선택해 캡처하거나 ${window.WIN ? '작업 표시줄' : window.LINUX ? '상단 표시줄' : '메뉴 막대'}의 K캡처 아이콘에서 시작하세요` }),
    el('div', { className: 'actions' },
      el('button', { type: 'button', className: 'primary', textContent: '영역 선택 캡처 시작', onclick: () => invoke('library_capture').catch((e) => showMessage(String(e))) }),
      el('button', { type: 'button', className: 'secondary', textContent: '영상 녹화 시작', onclick: () => invoke('library_record').catch((e) => showMessage(String(e))) })));
}

function render() {
  $('tabs').replaceChildren(...TABS.map(([id, name]) => {
    const count = id === 'all' ? library.items.length : library.items.filter((i) => i.kind === id).length;
    return el('button', {
      type: 'button', className: id === tab ? 'on' : '',
      onclick: () => { tab = id; render(); },
    }, el('span', { textContent: name }), el('small', { textContent: String(count) }));
  }));
  $('folder').textContent = library.folder;
  $('sort').textContent = newest ? '최신순 ▾' : '오래된순 ▾';
  $('selection').hidden = checked.size === 0;
  $('selected').textContent = `${checked.size}개 선택됨`;

  const items = visible();
  const children = [];
  let last = null;
  for (const item of items) {
    if (item.date !== last) {
      children.push(el('div', { className: 'group', textContent: dateText(item.date) }));
      last = item.date;
    }
    children.push(row(item));
  }
  const scroll = $('list').scrollTop;
  $('list').replaceChildren(...(items.length ? children : [emptyView()]));
  $('list').scrollTop = scroll;
}

function closeMenu() { $('menu').hidden = true; }

function openMenu(item, x, y) {
  const entry = (text, run, className) => el('button', {
    type: 'button', role: 'menuitem', textContent: text, className, onclick: () => { closeMenu(); run(); },
  });
  const menu = $('menu');
  menu.replaceChildren(...[
    entry('열기', () => open(item)),
    entry('폴더에서 보기', () => reveal(item)),
    item.kind !== 'video' && entry('클립보드에 복사', () => act('library_copy', { name: item.name }, '클립보드에 복사했습니다')),
    entry('이름 바꾸기', () => askName(item)),
    entry('휴지통으로 이동', () => confirmTrash([item.name]), 'danger'),
  ].filter(Boolean));
  menu.hidden = false;
  menu.style.left = `${Math.max(4, Math.min(x, window.innerWidth - menu.offsetWidth - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, window.innerHeight - menu.offsetHeight - 4))}px`;
}

function closeDialog() {
  $('dialog').hidden = true;
  dialogAction = null;
}

function openDialog({ title, text, input, ok, okClass, action }) {
  closeMenu();
  $('dialog-title').textContent = title;
  $('dialog-text').textContent = text;
  $('dialog-input').hidden = input === undefined;
  $('dialog-input').value = input ?? '';
  $('dialog-ok').textContent = ok;
  $('dialog-ok').className = `btn ${okClass}`;
  dialogAction = action;
  $('dialog').hidden = false;
  // 삭제 확인은 취소에 먼저 포커스를 둔다.
  (input === undefined ? $('dialog-cancel') : $('dialog-input')).focus();
}

function confirmTrash(names) {
  const items = library.items.filter((i) => names.includes(i.name));
  if (!items.length) return;
  const total = items.reduce((sum, i) => sum + i.size, 0);
  openDialog({
    title: items.length === 1 ? `"${items[0].name}"을(를) 휴지통으로 옮길까요?` : `선택한 ${items.length}개를 휴지통으로 옮길까요?`,
    text: `파일은 휴지통으로 옮겨지며, 휴지통에서 되돌릴 수 있습니다. 용량은 ${sizeText(total)}입니다.`,
    ok: '휴지통으로 이동',
    okClass: 'danger',
    action: () => act('library_trash', { names: items.map((i) => i.name) }, '휴지통으로 옮겼습니다'),
  });
}

function askName(item) {
  const dot = item.name.lastIndexOf('.');
  openDialog({
    title: '이름 바꾸기',
    text: `확장자(${item.name.slice(dot)})는 그대로 유지됩니다.`,
    input: item.name.slice(0, dot),
    ok: '바꾸기',
    okClass: 'confirm',
    action: () => {
      const newName = $('dialog-input').value;
      return act('library_rename', { name: item.name, newName });
    },
  });
  $('dialog-input').select();
}

function runDialog() {
  // 입력값을 읽은 뒤에 닫는다.
  const action = dialogAction;
  if (!action) return;
  action();
  closeDialog();
}

$('search').addEventListener('input', render);
$('sort').addEventListener('click', () => { newest = !newest; render(); });
$('selected-reveal').addEventListener('click', () => act('library_reveal', { name: [...checked][0] }));
$('selected-trash').addEventListener('click', () => confirmTrash([...checked]));
$('dialog-cancel').addEventListener('click', closeDialog);
$('dialog-ok').addEventListener('click', runDialog);
$('dialog-input').addEventListener('keydown', (event) => {
  if (event.key === 'Enter' && !event.isComposing) runDialog();
});
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape') return;
  if (!$('menu').hidden) closeMenu();
  else closeDialog();
});
document.addEventListener('pointerdown', (event) => { if (!event.target.closest('#menu')) closeMenu(); });
document.addEventListener('contextmenu', (event) => {
  if (event.target.tagName !== 'INPUT') event.preventDefault();
});
window.addEventListener('focus', reload);
appWindow.listen('library-changed', reload);

reload();
