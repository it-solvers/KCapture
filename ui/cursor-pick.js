// 영상에 넣을 커서의 모양·색·크기를 고르는 부분. 설정 화면과 녹화 준비 화면이 함께 쓴다.
// 모양의 좌표와 색은 녹화 크레이트(shapes.rs)와 같다.
'use strict';

const CursorPick = (() => {
  const SHAPES = [['system', '기본 모양'], ['arrow', '화살표'], ['halo', '화살표+강조 원'], ['dot', '동그라미']];
  // [값, 이름, 칠하는 색, 테두리 색]
  const COLORS = [['black', '검정', '#111111', '#ffffff'], ['white', '흰색', '#ffffff', '#111111'], ['yellow', '노랑', '#facc15', '#111111'], ['red', '빨강', '#ef4444', '#ffffff'], ['blue', '파랑', '#2563eb', '#ffffff']];
  const SIZES = [[100, '1배'], [150, '1.5배'], [200, '2배'], [300, '3배'], [400, '4배']];
  const ARROW = 'M3 2L17 10.5 10.8 12.1 14.4 18.3 11.8 19.8 8.2 13.5 4.6 18Z';

  function node(tag, props = {}, ...children) {
    const made = document.createElement(tag);
    Object.assign(made, props);
    made.append(...children);
    return made;
  }

  function group(options, current, key, change, disabled) {
    return node('div', { className: 'pick-row' }, ...options.map(([value, text, color]) => {
      const button = node('button', {
        type: 'button', className: value === current ? 'on' : '', disabled: Boolean(disabled),
        ariaPressed: String(value === current), title: text, onclick: () => change(key, value),
      });
      if (color) {
        button.classList.add('swatch');
        button.style.setProperty('--swatch', color);
        button.ariaLabel = text;
      } else {
        button.textContent = text;
      }
      return button;
    }));
  }

  // 고른 모양의 미리 보기. 밝은 바탕과 어두운 바탕에 함께 보여 준다.
  function preview(video) {
    const system = video.cursor_shape === 'system';
    const chosen = COLORS.find(([id]) => id === (system ? 'black' : video.cursor_color));
    const [, , fill, edge] = chosen;
    const halo = video.cursor_shape === 'halo' ? `<circle cx="3" cy="2" r="17" fill="${fill}" opacity=".3"/>` : '';
    const body = video.cursor_shape === 'dot'
      ? `<circle cx="3" cy="2" r="7" fill="${fill}" fill-opacity=".85" stroke="${edge}" stroke-width="1.5"/>`
      : `<path d="${ARROW}" fill="${fill}" stroke="${edge}" stroke-width="1.5" stroke-linejoin="round"/>`;
    const side = (66 * video.cursor_size) / 100;
    // 큰 크기에서도 잘리지 않게 모양의 가운데를 맞춘다.
    const [x, y] = video.cursor_shape === 'dot' || video.cursor_shape === 'halo' ? [3, 2] : [10, 11];
    const picture = `<svg width="${side}" height="${side}" viewBox="${x - 33} ${y - 33} 66 66" aria-hidden="true">${halo}${body}</svg>`;
    const box = node('div', { className: 'pick-preview' });
    box.innerHTML = `<span class="light">${picture}</span><span class="dark">${picture}</span>`;
    return box;
  }

  function note(video, hidden) {
    if (hidden) {
      return video.show_clicks
        ? '영상에 커서를 넣지 않습니다. 클릭 효과가 켜져 있어 클릭한 곳에는 원이 보입니다(설정에서 끕니다)'
        : '영상에 커서를 넣지 않습니다. 내 화면에서는 원래 커서가 보입니다';
    }
    return video.cursor_shape === 'system' ? '기본 모양은 상황에 따라 바뀌며 색은 바꾸지 않습니다' : '녹화를 준비하거나 녹화하는 동안 영역 안에서 이 커서가 보입니다';
  }

  // `video`는 영상 설정, `change(key, value)`는 설정 하나를 바꾼다. `hideable`이면 모양과 함께
  // "안 보이게"를 고를 수 있다. 설정 화면은 따로 있는 켜기·끄기를 쓴다.
  function build(video, change, { hideable = false } = {}) {
    const system = video.cursor_shape === 'system';
    const hidden = hideable && !video.show_cursor;
    const shapes = hideable ? [...SHAPES, ['hidden', '안 보이게']] : SHAPES;
    const pickShape = (key, value) => {
      if (value === 'hidden') {
        change('show_cursor', false);
        return;
      }
      if (hidden) change('show_cursor', true);
      change(key, value);
    };
    return node('div', { className: 'cursor-pick' },
      group(shapes, hidden ? 'hidden' : video.cursor_shape, 'cursor_shape', pickShape),
      group(COLORS, system || hidden ? null : video.cursor_color, 'cursor_color', change, system || hidden),
      group(SIZES, hidden ? null : video.cursor_size, 'cursor_size', change, hidden),
      ...(hidden ? [] : [preview(video)]),
      node('div', { className: 'pick-note', textContent: note(video, hidden) }));
  }

  return { build };
})();
