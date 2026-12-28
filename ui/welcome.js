// 처음 실행 안내: 1 저장 위치, 2 단축키, 3 권한. 권한 안내 뒤에 화면 안내로 이어진다.
'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let view = null;
let step = 1;

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else node[key] = value;
  }
  node.append(...children.filter(Boolean));
  return node;
}

function showMessage(text) {
  $('message').textContent = text;
  $('message').hidden = !text;
}

const button = (textContent, onclick, className = '') => el('button', { type: 'button', textContent, onclick, className });

async function reload() {
  try {
    view = await invoke('welcome_view');
    if (view.state === 'permission') step = window.NO_PERMISSION ? 2 : 3;
    render();
  } catch (error) {
    showMessage(String(error));
  }
}

async function go(state) {
  try {
    await invoke('onboarding_go', { state });
    if (state === 'permission') await reload();
  } catch (error) {
    showMessage(String(error));
  }
}

async function pickFolder() {
  try {
    await invoke('settings_pick_folder');
    await reload();
  } catch (error) {
    showMessage(String(error));
  }
}

const open = (name) => invoke('permission_open', { name }).catch((e) => showMessage(String(e)));

function intro() {
  const items = [
    ['저장 위치 정하기', '기본값은 사진 폴더 안의 K캡처 폴더입니다.'],
    ['단축키 확인하기', '캡처·녹화 단축키를 안내합니다. 나중에 설정에서 바꿀 수 있습니다.'],
  ];
  // 윈도우는 화면 캡처를 따로 허용받지 않아 권한 화면 없이 두 단계로 끝낸다.
  if (!window.NO_PERMISSION) items.push(['화면 녹화 권한 허용하기', '시스템 설정에서 허용한 뒤 앱을 다시 시작해야 할 수 있습니다.']);
  const detail = step === 1
    ? el('div', { className: 'box' }, el('span', { textContent: `저장 위치: ${view.folder}` }), button('변경', pickFolder))
    : el('div', { className: 'keys' }, ...view.hotkeys.map(([name, key]) => el('div', { className: 'key' },
      el('span', { textContent: name }), el('kbd', { textContent: key }))));
  return [
    el('div', { className: 'step-label', textContent: `처음 실행 안내 · ${step} / ${items.length}` }),
    el('h1', { textContent: 'K캡처에 오신 것을 환영합니다' }),
    el('p', { textContent: `화면 캡처, 스크롤 캡처, 영상 녹화를 인터넷 없이 쓸 수 있습니다. 시작 전에 ${window.NO_PERMISSION ? '두' : '세'} 가지만 확인합니다.` }),
    ...items.map(([name, desc], i) => el('div', { className: 'item' },
      el('div', { className: i + 1 === step ? 'number on' : 'number', textContent: String(i + 1) }),
      el('div', { className: 'grow' }, el('div', { className: 'name', textContent: name }), el('div', { className: 'desc', textContent: desc })))),
    detail,
    el('div', { className: 'footer' },
      button('건너뛰기', () => go('done')),
      el('span', { className: 'spacer' }),
      button(window.NO_PERMISSION && step === 2 ? '시작하기' : '다음', () => {
        if (step === 1) { step = 2; render(); } else go(window.NO_PERMISSION ? 'tour' : 'permission');
      }, 'primary')),
  ];
}

function permissionCard(number, name, granted, optional, desc, grantedDesc, kind) {
  const badge = granted ? ['badge ok', '허용됨'] : optional ? ['badge', kind === 'accessibility' ? '스크롤 캡처에 필요' : '선택'] : ['badge need', '허용 필요'];
  return el('div', { className: 'card' },
    el('div', { className: 'number', textContent: String(number) }),
    el('div', { className: 'grow' },
      el('div', { className: 'name' }, el('span', { textContent: name }), el('span', { className: badge[0], textContent: badge[1] })),
      el('div', { className: 'desc', textContent: granted ? grantedDesc : desc }),
      granted ? null : button('시스템 설정 열기', () => open(kind), optional ? '' : 'primary')));
}

function permission() {
  const p = view.permissions;
  return [
    el('div', { className: 'step-label', textContent: '처음 실행 안내 · 3 / 3' }),
    el('h1', { textContent: p.screen ? '준비가 거의 끝났습니다' : 'K캡처를 시작하기 전에' }),
    el('p', { textContent: p.screen ? '화면 녹화 권한은 앱을 다시 시작해야 적용될 수 있습니다.' : '화면을 캡처하려면 macOS가 허용을 요구합니다. 모든 처리는 이 컴퓨터 안에서만 이루어지며 인터넷으로 보내지 않습니다.' }),
    permissionCard(1, '화면 녹화 권한', p.screen, false, '스크린샷과 영상 녹화에 꼭 필요합니다. 시스템 설정에서 KCapture(K캡처)를 켜 주세요.', '허용되었습니다.', 'screen'),
    permissionCard(2, '손쉬운 사용 권한', p.accessibility, true, '스크롤 캡처에서 마우스 휠 입력을 대신 보낼 때 필요합니다. 허용하지 않으면 스크롤 캡처를 쓸 수 없습니다.', '스크롤 캡처를 쓸 수 있습니다.', 'accessibility'),
    permissionCard(3, '마이크 권한', p.microphone, true, '마이크 소리를 영상에 넣을 때만 필요합니다. 시스템 소리 녹음에는 필요하지 않습니다.', '마이크 소리를 영상에 넣을 수 있습니다.', 'microphone'),
    el('div', { className: 'small', textContent: 'K캡처는 개인 복습용을 전제로 합니다. 캡처·녹화한 내용의 저작권 책임은 사용자에게 있습니다.' }),
    el('div', { className: 'footer' },
      el('span', { className: 'spacer', textContent: '허용한 뒤에는 앱을 다시 시작해야 할 수 있습니다.' }),
      button('나중에', () => go('tour')),
      p.screen ? null : button('다시 확인', async () => {
        await reload();
        if (!view.permissions.screen) showMessage('아직 허용이 확인되지 않았습니다. 이미 켰다면 "지금 다시 시작"을 눌러 주세요.');
      }),
      button('지금 다시 시작', () => invoke('app_restart').catch((e) => showMessage(String(e))), 'dark')),
  ];
}

function render() {
  $('page').replaceChildren(...(step === 3 ? permission() : intro()));
}

// 시스템 설정에서 돌아오면 권한 상태를 다시 확인한다.
window.addEventListener('focus', () => { showMessage(''); reload(); });
reload();
