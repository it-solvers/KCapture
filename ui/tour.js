// 화면 안내 투어 4단계. 다음·건너뛰기·Esc로 넘긴다.
'use strict';

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let view = { icon: null, hotkeys: [] };
let index = 0;

const key = (i) => view.hotkeys[i]?.[1] ?? '';

// 메뉴 막대(윈도우는 작업 표시줄) 아이콘의 위치. 알 수 없으면 맥은 오른쪽 위, 윈도우는 오른쪽 아래로 가정한다.
function iconRect() {
  const guess = window.WIN ? [window.innerWidth - 220, window.innerHeight - 44, 32, 40] : [window.innerWidth - 220, 0, 32, 24];
  const [x, y, w, h] = view.icon ?? guess;
  return { left: x, top: y, width: w, height: h };
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

// 실제 메뉴는 프로그램이 열 수 없어, 같은 항목의 그림을 아이콘 아래에 그린다.
function drawMenu(highlight) {
  const icon = iconRect();
  const menu = element('div', 'menu');
  const rows = [[0, '영역 선택 캡처'], [3, '스크롤 캡처'], [4, '영상 녹화'], [5, '캡처 목록 열기']];
  const nodes = rows.map(([i, name]) => {
    const row = element('div', highlight.includes(i) ? 'on' : '');
    row.append(element('span', '', name), element('span', '', key(i)));
    return row;
  });
  menu.append(...nodes);
  menu.style.left = `${Math.max(8, Math.min(icon.left + icon.width / 2 - 115, window.innerWidth - 238))}px`;
  $('stage').replaceChildren(menu);
  // 아이콘이 화면 아래쪽에 있으면 메뉴를 위에 그린다.
  const below = icon.top + icon.height + 6;
  menu.style.top = `${below + menu.offsetHeight > window.innerHeight ? icon.top - menu.offsetHeight - 6 : below}px`;
  const lit = nodes.filter((_, n) => highlight.includes(rows[n][0]));
  const first = lit[0].getBoundingClientRect();
  const last = lit[lit.length - 1].getBoundingClientRect();
  return { left: first.left, top: first.top, width: first.width, height: last.bottom - first.top };
}

function drawSample() {
  const rect = { left: window.innerWidth / 2 - 260, top: window.innerHeight / 2 - 90, width: 220, height: 120 };
  const sample = element('div', 'sample');
  Object.assign(sample.style, { left: `${rect.left}px`, top: `${rect.top}px`, width: `${rect.width}px`, height: `${rect.height}px` });
  sample.append(element('span', '', '220 × 120'));
  $('stage').replaceChildren(sample);
  return rect;
}

const STEPS = [
  {
    title: () => 'K캡처는 여기에 있습니다',
    text: () => `창을 닫아도 앱은 계속 실행됩니다. 아이콘을 누르면 모든 기능이 나옵니다.${window.WIN ? ' 아이콘이 안 보이면 작업 표시줄의 ^ 안에 있습니다.' : ''}`,
    target: () => {
      $('stage').replaceChildren();
      const r = iconRect();
      return { left: r.left - 4, top: r.top + 1, width: r.width + 8, height: Math.max(20, r.height - 2) };
    },
  },
  {
    title: () => `${key(0)}을 누르고 끌어 보세요`,
    text: () => '화면에서 끌어 영역을 정하면 크기가 표시됩니다. Esc로 취소합니다.',
    target: drawSample,
  },
  {
    title: () => `${key(3)} 스크롤 캡처, ${key(4)} 영상 녹화`,
    text: () => '스크롤 캡처는 영역을 정하고 Space로 내려가며 찍은 뒤 ✓로 끝냅니다. 녹화는 영역을 정한 뒤 녹화 시작을 누르고, 같은 키로 끝냅니다.',
    target: () => drawMenu([3, 4]),
  },
  {
    title: () => '저장한 파일은 여기서 봅니다',
    text: () => `${key(5)} 또는 이 메뉴로 열어 이미지·영상을 한눈에 확인합니다.`,
    target: () => drawMenu([5]),
  },
];

function show() {
  const step = STEPS[index];
  const rect = step.target();
  Object.assign($('spot').style, { left: `${rect.left}px`, top: `${rect.top}px`, width: `${rect.width}px`, height: `${rect.height}px` });
  $('spot').hidden = false;
  $('bubble').hidden = false;
  $('count').textContent = `${index + 1} / ${STEPS.length}`;
  $('title').textContent = step.title();
  $('text').textContent = step.text();
  $('next').textContent = index === STEPS.length - 1 ? '끝내기' : '다음';
  // 말풍선은 강조 부분의 오른쪽, 자리가 없으면 왼쪽, 아이콘 단계는 아래에 둔다.
  const { offsetWidth: w, offsetHeight: h } = $('bubble');
  let left = rect.left + rect.width + 20;
  let top = rect.top;
  if (index === 0) {
    left = rect.left + rect.width / 2 - w / 2;
    top = rect.top + rect.height + 22;
    if (top + h > window.innerHeight) top = rect.top - h - 22;
  }
  else if (index >= 2) left = rect.left - w - 28;
  $('bubble').style.left = `${Math.max(8, Math.min(left, window.innerWidth - w - 8))}px`;
  $('bubble').style.top = `${Math.max(8, Math.min(top, window.innerHeight - h - 8))}px`;
  $('next').focus();
}

const finish = () => invoke('onboarding_go', { state: 'done' }).catch((e) => { $('text').textContent = String(e); });

$('next').addEventListener('click', () => {
  if (index === STEPS.length - 1) finish();
  else { index += 1; show(); }
});
$('skip').addEventListener('click', finish);
document.addEventListener('keydown', (event) => { if (event.key === 'Escape') finish(); });
window.addEventListener('resize', () => show());

invoke('tour_view').then((value) => { view = value; show(); })
  .catch((error) => { show(); $('text').textContent = String(error); });
