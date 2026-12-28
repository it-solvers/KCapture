// 설정 화면. 값 확인과 저장은 Rust가 하고, 화면은 돌려받은 값을 그린다.
'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const TABS = [['save', '저장'], ['keys', '단축키'], ['video', '영상'], ['scroll', '스크롤 캡처'], ['about', '정보']];
let tab = 'save';
let view = null;
let capturing = null;

function showMessage(text) {
  $('message').textContent = text;
  $('message').hidden = !text;
}

// 태그, 속성, 자식을 받아 요소를 만든다. 글자는 항상 textContent로 넣는다.
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined) continue;
    if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else node[key] = value;
  }
  node.append(...children.filter((c) => c !== null && c !== ''));
  return node;
}

async function request(command, args) {
  try {
    view = await invoke(command, args);
    showMessage('');
  } catch (error) {
    showMessage(String(error));
  }
  render();
}

const change = (key, value) => request('settings_change', { change: { key, value } });

function row(name, desc, ...controls) {
  return el('div', { className: 'row' },
    el('div', { className: 'what' }, el('div', { className: 'name', textContent: name }),
      typeof desc === 'string' ? (desc ? el('div', { className: 'desc', textContent: desc }) : null) : desc),
    el('div', { className: 'control' }, ...controls));
}

function segment(current, options, pick) {
  return el('div', { className: 'segment' }, ...options.map(([value, text]) => el('button', {
    type: 'button', textContent: text, className: value === current ? 'on' : '',
    ariaPressed: String(value === current), onclick: () => pick(value),
  })));
}

function toggle(name, on, key) {
  return el('button', {
    type: 'button', className: on ? 'toggle on' : 'toggle', role: 'switch',
    ariaChecked: String(on), ariaLabel: name, onclick: () => change(key, !on),
  });
}

const toggleRow = (name, desc, on, key) => row(name, desc, toggle(name, on, key));

// 마이크 켜기·끄기. 지원하지 않는 macOS에서는 누를 수 없다.
function microphoneRow(on) {
  const supported = view.microphone_supported;
  const control = toggle('마이크 녹음', on && supported, 'microphone');
  control.disabled = !supported;
  const where = window.WIN ? 'Windows 설정의 시스템 > 소리 > 입력' : window.LINUX ? '설정 > 소리 > 입력' : '시스템 설정의 사운드 > 입력';
  let desc = `내 목소리를 함께 녹음합니다. ${where}에서 고른 마이크를 쓰며, 스피커 소리가 다시 들어가지 않게 헤드폰을 권합니다`;
  if (!supported) desc = '마이크 녹음은 macOS 15 이상에서 쓸 수 있습니다';
  else if (on && !view.microphone_allowed) desc = '마이크 권한을 허용해야 녹음됩니다. 껐다가 다시 켜면 허용 안내나 시스템 설정이 열립니다';
  return row('마이크 녹음', desc, control);
}

// 숫자 칸. 입력을 마치면(Enter 또는 다른 곳 클릭) 저장한다.
function number(name, value, max, key, disabled) {
  return el('input', {
    className: 'num', inputMode: 'numeric', value: String(value), disabled, ariaLabel: name,
    onchange: (event) => {
      const parsed = Number(event.target.value.replaceAll(',', '').trim());
      if (!Number.isInteger(parsed) || parsed < 0 || parsed > max) {
        showMessage(`${name}: 0부터 ${max} 사이의 숫자를 입력하세요`);
        event.target.value = String(value);
        return;
      }
      change(key, parsed);
    },
  });
}

const unit = (text) => el('span', { textContent: text });

function saveTab({ save }) {
  return [
    row('저장 폴더', '스크린샷, 스크롤 캡처, 영상이 모두 이 폴더에 저장됩니다',
      el('span', { className: 'path', textContent: view.folder }),
      el('button', { type: 'button', className: 'btn', textContent: '변경', onclick: () => request('settings_pick_folder') })),
    row('파일명 규칙', `미리보기: ${view.preview}`, el('input', {
      className: 'wide', value: save.file_name_pattern, ariaLabel: '파일명 규칙', spellcheck: false,
      onchange: (event) => change('file_name_pattern', event.target.value),
    })),
    row('스크린샷 형식', 'PNG는 글자가 선명하고, JPEG는 파일이 작습니다',
      segment(save.image_format, [['png', 'PNG'], ['jpeg', 'JPEG']], (v) => change('image_format', v))),
    row('JPEG 화질', 'JPEG를 고른 경우에만 적용됩니다',
      number('JPEG 화질', save.jpeg_quality, 100, 'jpeg_quality', save.image_format !== 'jpeg'), unit('%')),
    toggleRow('캡처 후 클립보드에 복사', '', save.copy_to_clipboard, 'copy_to_clipboard'),
    toggleRow('저장 후 알림 표시', '저장하면 화면 가운데에 잠깐 표시됩니다', save.notify_after_save, 'notify_after_save'),
  ];
}

function keysTab() {
  const rows = view.hotkeys.map((key) => {
    const waiting = capturing === key.target;
    return row(key.name,
      key.warning ? el('div', { className: 'desc warn', textContent: key.warning }) : '',
      el('kbd', {
        className: waiting ? 'waiting' : key.warning ? 'warn' : '',
        textContent: waiting ? '키 조합을 누르세요 (Esc 취소)' : key.label,
      }),
      el('button', { type: 'button', className: 'btn', textContent: '변경', onclick: () => startCapture(key.target) }));
  });
  return [...rows, el('div', { className: 'foot', textContent: '변경을 누른 뒤 원하는 키 조합을 누르면 바뀝니다. 기본값은 제안입니다.' })];
}

function videoTab({ video }) {
  return [
    row('프레임 속도', '초당 장면 수. 숫자가 클수록 부드럽지만 파일이 커집니다. 4K보다 큰 영역은 최대 30으로 녹화합니다',
      segment(video.frame_rate, [[15, '15'], [30, '30'], [60, '60']], (v) => change('frame_rate', v))),
    row('화질', '강의 복습용은 보통을 권장합니다',
      segment(video.quality, [['low', '낮음'], ['medium', '보통'], ['high', '높음']], (v) => change('quality', v))),
    toggleRow('시스템 소리 녹음', '컴퓨터에서 나는 강의 영상의 소리를 함께 저장합니다', video.system_audio, 'system_audio'),
    microphoneRow(video.microphone),
    toggleRow('마우스 커서 포함', '영상에는 커서를 눈에 잘 띄도록 크게 넣습니다', video.show_cursor, 'show_cursor'),
    ...(video.show_cursor ? [row('커서 모양·색·크기', '', CursorPick.build(video, change))] : []),
    toggleRow('클릭 효과 표시', '마우스를 누를 때 커서 주위에 원이 퍼집니다. 사용 설명 영상에 유용합니다', video.show_clicks, 'show_clicks'),
    toggleRow('시작 전 5초 카운트다운', '"녹화 시작"을 누른 뒤 5초를 세고 녹화합니다. 그동안 영상을 재생할 준비를 하세요', video.countdown, 'countdown'),
    el('div', { className: 'notice', textContent: '저작권 보호(DRM) 영상(넷플릭스 등)은 검게 녹화됩니다. 이는 운영체제와 브라우저의 제한이며 K캡처는 이를 우회하지 않습니다.' }),
  ];
}

function fixedRow(name, desc, value, key) {
  const manual = value !== undefined && value !== null;
  return row(name, desc,
    segment(manual ? 'manual' : 'auto', [['auto', '자동'], ['manual', '직접']],
      (v) => change(key, v === 'auto' ? null : value ?? 0)),
    number(name, value ?? 0, 100000, key, !manual), unit('px'));
}

function scrollTab({ scroll }) {
  return [
    row('최대 높이', '넘으면 멈춥니다. ✓ 버튼으로 저장하거나 ＋ 버튼으로 나눠 계속합니다',
      number('최대 높이', scroll.max_height, 1000000, 'max_height'), unit('픽셀')),
    fixedRow(`위쪽 고정 영역(${window.WIN ? '제목 막대' : window.LINUX ? '상단 표시줄' : '메뉴 막대'} 등)`, '스크롤해도 움직이지 않는 부분입니다. 자동 감지가 틀리면 직접 입력하세요', scroll.fixed_top, 'fixed_top'),
    fixedRow('아래쪽 고정 영역', '', scroll.fixed_bottom, 'fixed_bottom'),
    row('화면이 멈출 때까지 최대 대기', '시간이 지나면 그대로 진행합니다',
      number('최대 대기', scroll.settle_timeout_secs, 600, 'settle_timeout_secs'), unit('초')),
    row('한 번에 스크롤하는 양', '"다음 쪽"을 한 번 누를 때 내려가는 양입니다', unit('영역 높이의 60%')),
  ];
}

function aboutTab() {
  return [
    el('div', { className: 'about' }, el('b', { textContent: 'K캡처' }),
      el('div', { className: 'desc', textContent: `화면·스크롤·동영상 · 버전 ${view.version}` }),
      el('div', { className: 'desc', textContent: '© 2026 아이티해결단(이혁)' })),
    row('소스 코드와 새 버전', '업데이트를 자동으로 확인하지 않습니다. 새 버전은 GitHub Releases에서 직접 받습니다',
      el('span', { className: 'path', textContent: 'github.com/it-solvers/KCapture' })),
    row('라이선스', '이 프로그램은 비상업적 용도로 무료로 쓸 수 있습니다', unit('PolyForm Noncommercial 1.0.0')),
    row('함께 들어 있는 프로그램', 'FFmpeg(영상 변환 도구)와 x264(영상 압축 도구)를 별도 프로그램으로 실행합니다. 소스 위치와 라이선스(GPL, 소스 공개 의무), 함께 쓰는 Rust 라이브러리 목록을 볼 수 있습니다',
      el('button', { type: 'button', className: 'btn', textContent: '목록 보기', onclick: () => invoke('settings_licenses').catch((e) => showMessage(String(e))) })),
    row('개인 정보', '화면 내용은 이 컴퓨터 밖으로 나가지 않으며 로그에도 남기지 않습니다', unit('네트워크 통신 없음')),
    row('화면 안내', '처음 실행 때 본 화면 안내를 다시 봅니다',
      el('button', { type: 'button', className: 'btn', textContent: '다시 보기', onclick: () => invoke('tour_replay').catch((e) => showMessage(String(e))) })),
  ];
}

function render() {
  $('tabs').replaceChildren(...TABS.map(([id, name]) => el('button', {
    type: 'button', textContent: name, className: id === tab ? 'on' : '',
    onclick: () => { stopCapture(); tab = id; showMessage(''); render(); },
  })));
  $('title').textContent = TABS.find(([id]) => id === tab)[1];
  if (!view) return;
  const build = { save: saveTab, keys: keysTab, video: videoTab, scroll: scrollTab, about: aboutTab }[tab];
  $('body').replaceChildren(...build(view.settings));
}

function startCapture(target) {
  capturing = target;
  document.activeElement.blur();
  request('settings_capture_key', { active: true });
}

function stopCapture() {
  if (!capturing) return;
  capturing = null;
  request('settings_capture_key', { active: false });
}

// 키보드의 물리 키 이름(code)으로 조합 문자열을 만든다. Option을 누르면 글자(key)가 달라지기 때문이다.
function shortcutOf(event) {
  if (/^(Alt|Shift|Control|Meta)/.test(event.code)) return null;
  const parts = [];
  if (event.ctrlKey) parts.push('Control');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  if (event.metaKey) parts.push('Super');
  parts.push(event.code.replace(/^(Digit|Key)/, ''));
  return parts.join('+');
}

document.addEventListener('keydown', (event) => {
  if (!capturing) {
    if (event.key === 'Enter' && event.target.tagName === 'INPUT') event.target.blur();
    return;
  }
  event.preventDefault();
  if (event.key === 'Escape') {
    stopCapture();
    return;
  }
  const shortcut = shortcutOf(event);
  if (!shortcut) return;
  const target = capturing;
  capturing = null;
  // 저장에 실패해도 풀어 둔 단축키를 다시 등록한다.
  invoke('settings_change', { change: { key: 'hotkey', value: { target, shortcut } } })
    .then((next) => { view = next; showMessage(''); render(); })
    .catch(async (error) => {
      await request('settings_capture_key', { active: false });
      showMessage(String(error));
    });
});
window.addEventListener('blur', stopCapture);
// 다른 곳(영역 선택 화면 등)에서 바꾼 값을 다시 읽는다.
window.addEventListener('focus', () => { if (!capturing) request('settings_view'); });

render();
request('settings_view');
