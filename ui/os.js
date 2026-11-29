// 윈도우에서는 html에 win 표시를 붙여 windows.css의 모양과 윈도우 말투를 쓴다.
'use strict';

window.WIN = navigator.userAgent.includes('Windows');
if (window.WIN) document.documentElement.classList.add('win');
