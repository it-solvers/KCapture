// 윈도우에서는 html에 win 표시를 붙여 windows.css의 모양과 윈도우 말투를 쓴다.
'use strict';

window.WIN = navigator.userAgent.includes('Windows');
window.LINUX = navigator.userAgent.includes('Linux');
// 윈도우와 리눅스(X11)는 화면 녹화 권한을 따로 허용받지 않는다.
window.NO_PERMISSION = window.WIN || window.LINUX;
if (window.WIN) document.documentElement.classList.add('win');
