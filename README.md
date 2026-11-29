<p align="center"><img src="crates/app/icons/icon.png" width="128" alt="K캡처 아이콘"></p>

<h1 align="center">K캡처 (KCapture)</h1>

<p align="center"><b>화면·스크롤·동영상</b> — 인터넷 없이 쓰는 맥·윈도우 캡처 앱</p>

<p align="center"><a href="https://github.com/it-solvers/KCapture/releases/latest"><b>⬇️ 최신 버전 내려받기</b></a></p>

화면 캡처, 긴 화면을 한 장으로 담는 스크롤 캡처, 소리를 포함한 영상 녹화를 한 앱에서 합니다. 모든 처리는 내 컴퓨터 안에서만 이루어지며, 앱이 스스로 인터넷에 연결하지 않습니다.

## 기능

| 기능 | 내용 |
|---|---|
| 영역 선택 캡처 | 끌어서 고른 부분을 저장. 옮기기, 크기 조정, 방향키 1픽셀 이동 |
| 전체 화면 캡처 | 모니터가 여러 개면 골라서 저장 |
| 고정 크기 캡처 | 원하는 픽셀 크기의 틀. 자주 쓰는 크기 저장 |
| 스크롤 캡처 | "다음 쪽"을 누를 때마다 내려가며 긴 이미지 한 장으로 이어 붙임 |
| 영상 녹화 | MP4 저장, 컴퓨터 소리와 마이크, 일시정지, 큰 마우스 커서와 클릭 효과, 5초 카운트다운 |
| 캡처 목록 | 저장한 파일을 모아 보기, 검색, 이름 바꾸기, 휴지통으로 이동 |
| 설정 | 저장 폴더, 파일 이름 규칙, 단축키, 영상 화질과 프레임 속도 |

스크린샷은 PNG 또는 JPEG로 저장하고 클립보드에도 복사합니다.

## 필요한 환경

| | macOS | Windows |
|---|---|---|
| 버전 | 13 이상, **Apple 칩(M1 이후) 맥** | 10(버전 1903) 이상, 64비트 |
| 마이크 녹음 | macOS 15 이상 | 지원 |
| 설치 파일 | `KCapture-버전-arm64.dmg` | `KCapture-버전-windows-x64-setup.exe` |

내려받을 때는 내 컴퓨터에 맞는 **설치 파일 하나만** 받으면 됩니다.

## 설치 (Windows)

1. [릴리스 페이지](https://github.com/it-solvers/KCapture/releases/latest)에서 `KCapture-버전-windows-x64-setup.exe`를 내려받아 두 번 누릅니다.
2. "Windows의 PC 보호" 창이 나오면 **추가 정보 → 실행**을 누릅니다(정식 코드 서명을 받지 않았습니다).
3. 설치한 뒤 시작 메뉴에서 **K캡처**를 실행합니다. 작업 표시줄 오른쪽 아래(또는 `^` 안)에 아이콘이 생깁니다.

단축키는 `Alt`+`Shift`+`1`~`6`, `L`이며 아래 사용법의 `⌥ ⇧` 자리에 `Alt` `Shift`를 씁니다. 윈도우판은 가상 컴퓨터의 Windows 11(Arm)에서 시험했고, **Windows 10과 실제 인텔·AMD PC에서는 시험하지 못했습니다.** 녹화 중에는 화면에 원래 커서가 함께 보입니다.

## 설치 (macOS)

1. [릴리스 페이지](https://github.com/it-solvers/KCapture/releases/latest)에서 `KCapture-버전-arm64.dmg`를 내려받습니다.
2. 파일을 두 번 눌러 열고, **KCapture**를 **Applications**(응용 프로그램) 폴더로 끌어 놓습니다.

### 처음 실행이 막힐 때

이 앱은 Apple의 정식 서명·공증(신원 확인 절차)을 받지 않아, 처음 실행하면 macOS가 막을 수 있습니다. 한 번만 허용하면 됩니다.

1. 응용 프로그램 폴더에서 KCapture를 두 번 누르고, 경고 창에서 **완료**(또는 닫기)를 누릅니다.
2. Apple 메뉴 → **시스템 설정** → **개인정보 보호 및 보안**으로 갑니다.
3. 아래쪽의 KCapture 안내 옆 **그래도 열기**를 누르고 맥 암호를 입력합니다.

macOS 13·14에서는 `control` 키를 누른 채 앱을 눌러 **열기**를 고르는 방법도 있습니다. 창의 문구는 macOS 버전에 따라 다를 수 있습니다.

실행하면 화면 위 **메뉴 막대**에 K캡처 아이콘이 생깁니다. Dock(화면 아래 앱 모음)에는 나타나지 않습니다.

## 권한 허용

**시스템 설정 → 개인정보 보호 및 보안**에서 KCapture를 켭니다.

| 권한 | 필요한 때 | 설정 항목 |
|---|---|---|
| 화면 녹화 (필수) | 모든 캡처와 녹화 | 화면 및 시스템 오디오 녹음 |
| 손쉬운 사용 | 스크롤 캡처 | 손쉬운 사용 |
| 마이크 (선택) | 내 목소리 녹음 | 마이크 |

화면 녹화 권한은 켠 뒤 **K캡처를 종료하고 다시 실행**해야 적용될 수 있습니다.

## 사용법

| 단축키 | 하는 일 |
|---|---|
| `⌥ ⇧ 1` | 영역 선택 캡처 |
| `⌥ ⇧ 2` | 전체 화면 캡처 |
| `⌥ ⇧ 3` | 고정 크기 캡처 |
| `⌥ ⇧ 4` | 스크롤 캡처 시작·끝내기 |
| `⌥ ⇧ 5` | 영상 녹화 시작·정지 |
| `⌥ ⇧ 6` | 녹화 일시정지·계속 |
| `⌥ ⇧ L` | 캡처 목록 |

`⌥`는 Option, `⇧`는 Shift 키입니다. 단축키는 설정에서 바꿀 수 있습니다.

- **스크린샷:** 단축키 → 마우스 왼쪽 버튼을 누른 채 영역 고르기 → `Space` 또는 `Enter`
- **스크롤 캡처:** `⌥⇧4` → 영역 고르기 → `Space`를 누를 때마다 내려감 → ✓ 버튼으로 저장
- **첫 녹화:** `⌥⇧5` → 녹화할 영역 고르기 → `⌥⇧5`(또는 ● 버튼) → 5초 뒤 녹화 → `⌥⇧5`로 끝내고 저장
- **취소:** `Esc`

저장 위치는 **사진 폴더 안의 `K캡처` 폴더**입니다. 더 자세한 사용법과 문제 해결 방법은 설치 파일 안의 "K캡처 사용 안내.html"에 있습니다.

## 알려진 한계

- **저작권 보호(DRM, Digital Rights Management) 영상**(넷플릭스 등)은 검게 캡처·녹화됩니다. 운영체제와 브라우저의 제한이며 K캡처는 우회하지 않습니다.
- 4K(3840×2160)보다 큰 영역은 최대 30프레임으로 녹화합니다.
- 스크롤 캡처는 세로 방향만 됩니다. 움직이는 광고·영상이 있거나 스크롤하며 내용이 바뀌는 페이지는 이어 붙인 결과가 어긋날 수 있습니다.
- 녹화 중 커서를 바꿔 그리는 기능은 macOS의 비공개 기능을 써서, macOS가 바뀌면 동작하지 않을 수 있습니다.
- 다른 맥에서의 설치와 macOS 13·14에서의 동작은 시험하지 못했습니다.

문제가 있으면 [Issues](https://github.com/it-solvers/KCapture/issues)에 알려 주세요. 오류 기록은 `~/Library/Logs/KCapture/kcapture.log`에 남으며 자동으로 보내지 않습니다.

## 소스에서 만들기

필요한 것: Rust(2024 edition 지원 버전), Xcode, Python 3, `pkgconf`(`brew install pkgconf`)

```sh
git clone https://github.com/it-solvers/KCapture.git
cd KCapture
sh make_app.sh   # target/KCapture.app
sh make_dmg.sh   # 설치 파일(.dmg)
sh make_installer.sh  # 윈도우 설치 파일(.exe), 맥에서 만듦
sh check.sh      # 형식, clippy, 테스트
```

처음 만들 때는 FFmpeg와 x264의 소스를 내려받아 빌드하므로 인터넷 연결과 몇 분의 시간이 필요합니다. "KCapture Dev"라는 자체 서명 인증서가 없으면 임시 서명을 씁니다.

윈도우 설치 파일에는 `brew install mingw-w64 nasm makensis`와 `rustup target add x86_64-pc-windows-gnu`가 더 필요합니다.

기술 구성: Rust, Tauri 2, ScreenCaptureKit(애플의 화면 캡처 프레임워크), Windows Graphics Capture·WASAPI(윈도우의 화면·소리 API), FFmpeg(별도 프로그램으로 실행)

## 라이선스

Copyright 2026 아이티해결단(이혁)

[PolyForm Noncommercial 1.0.0](LICENSE) — 소스를 공개하며 **비상업적 사용만** 허용합니다(source-available).

- K캡처는 개인 복습용을 전제로 합니다. 캡처·녹화한 내용의 저작권 책임은 사용자에게 있으며, 보증 없이 있는 그대로 제공합니다.
- 함께 들어 있는 **FFmpeg**와 **x264**는 GPL(GNU General Public License)을 따릅니다. 해당 소스와 빌드 명령은 [릴리스 페이지](https://github.com/it-solvers/KCapture/releases)에 함께 올립니다.
- 사용한 Rust 라이브러리의 목록과 라이선스는 앱의 **설정 → 정보 → 목록 보기**에서 볼 수 있습니다.
