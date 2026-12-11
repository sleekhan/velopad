# VeloPad

[English](README.md) | **한국어 (Korean)**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: macOS](https://img.shields.io/badge/Platform-macOS%20(Apple%20Silicon%20%7C%20Intel)-black.svg)](#설치-installation)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

**VeloPad**는 **Rust**(`eframe` + `egui`)로 처음부터 작성된 빠르고 가벼운 네이티브 macOS 텍스트·코드·마크다운 에디터입니다.

Apple Silicon(`arm64`) 및 Intel(`x86_64`) macOS를 모두 지원하며, **Finder 연동(연결 프로그램 / 더블클릭 / Services / 드래그 앤 드롭)**, **Confluence 스타일 마크다운 WYSIWYG 에디터**, **좌우·상하 자유 다중 창 분할(2×2 격자 포함)**, **XML 테마 포맷 호환(Notepad++ `stylers.xml` / `themes/*.xml` 형식 지원)**, **Crash-Safe 자동 세션 복구**, **Markdown & Mermaid 실시간 프리뷰**, **GitHub Releases 자동 업데이트**, **한글(CJK) IME 입력**을 기본 제공합니다.

---

## 주요 기능 (Features)

- **Confluence 스타일 마크다운 WYSIWYG 에디터 (`⇧⌘E`)**
  - 마크다운 원본 태그 없이 순수 시각적 블록 형태로 편집: 제목(`H1`~`H6`), 인라인 서식(**굵게** `⌘B`, *기울임* `⌘I`, ~~취소선~~ `⇧⌘X`, `인라인 코드`, 링크 `⌘K`), 글머리 기호/번호 매기기 목록, 클릭 가능한 할 일 체크리스트, 구분선 지원.
  - **Confluence Callout 패널**: `Info(ℹ)`, `Tip(✔)`, `Warning(⚠)`, `Note(✎)` 컬러 패널을 시각적으로 편집하며 표준 `> [!INFO]` / `> [!TIP]` / `> [!WARNING]` / `> [!NOTE]` 마크다운으로 저장.
  - **인터랙티브 표 · 코드 카드 · Mermaid · 인라인 이미지**: 표 셀 직접 편집(`+ Row` / `+ Column`), 언어 선택 및 구문 강조 코드 블록, 실시간 Mermaid 다이어그램 렌더링, 로컬(`PNG`/`JPEG`/`TIFF`) 및 URL 이미지 삽입(`+ Image` / `/image`) 및 본문 인라인 표시 지원.
  - **크로스 블록 다중 줄 선택 & 자연스러운 탐색**: 마우스 드래그 또는 `Shift+↑/↓`로 여러 블록에 걸쳐 선택, `⌘A` 전체 선택, `⌘C`/`⌘X`/`⌘V`/`Backspace` 다중 블록 일괄 편집, 선택 영역 일괄 서식 적용, 방향키(`↑`/`↓`/`←`/`→`) 블록 간 이동, `/` 슬래시 커맨드, 마크다운 자동 변환 규칙(`# `, `- `, `1. `, `[] `, `> `, ```` ``` ````, `---`) 및 한글 IME 호환 지원.
- **멀티 탭 & 좌우·상하 다중 창 분할 (`⌘\` / `⇧⌘\`)**
  - 무제한 탭, 핀 고정, 읽기 전용 잠금, 탭 드래그 순서 변경, `Move to Other View` / `Clone to Other View` 실시간 동기화 편집, 수직 스크롤 동기화.
  - **재귀 다중 창 분할**: 원하는 창에서 **좌우 분할(`⌘\`)**과 **상하 분할(`⇧⌘\`)**을 자유롭게 중첩할 수 있으며, 모든 분할 경계선을 **드래그로 리사이즈**(더블클릭 시 `50/50` 초기화)하고 각 창 탭 바 우측에서 바로 분할/닫기가 가능합니다.
  - **분할 레이아웃 프리셋**: 단일 창(`1`), 좌우 2분할(`1×2`), 상하 2분할(`2×1`), 좌중우 3분할(`1×3`), 좌 1 + 우 상하 2(`3`), 상 1 + 하 좌우 2(`3`), `2×2` 격자(`4`), 분할 방향 전환(좌우 ↔ 상하), 분할 비율 균등화 제공.
- **세션 자동 복구 & Crash-Safe 자동 백업**
  - 미저장 임시 문서(`new 1`, `new 2`...)와 편집 중인 파일을 원자적 쓰기(`.tmp` → `fsync` → `rename`)로 `~/Library/Application Support/VeloPad/backup/`에 자동 스냅샷 저장.
  - 강제 종료나 재실행 후에도 다중 분할 창 구성·탭·편집 내용·커서 위치·북마크 자동 복원.
- **구문 강조 & XML 테마 엔진 (`Style Configurator`)**
  - `syntect` 기반 50+ 언어 구문 강조, 확장자/Shebang 자동 감지, 구문 강조 HTML 내보내기 및 **인쇄(`⌘P`)**.
  - 12종 내장 컬러 테마(`DarkModeDefault`, `Default`, `Obsidian`, `Monokai`, `Dracula`, `VS2015-Dark`, `Nord`, `Solarized`, `Solarized-light`, `Zenburn`, `Bespin`, `Deep Black`) 및 Notepad++ 호환 XML 테마 가져오기/내보내기.
  - Smart Highlighting, 현재 줄 강조, 들여쓰기 가이드, 사용자 설정 가능한 줄 간격(`Preferences → Line Spacing`), 세로 여백 가이드라인(Edge Guide).
- **Markdown & Mermaid 실시간 분할 프리뷰 (`⇧⌘M`)**
  - CommonMark + GFM(표, 체크리스트, 중첩 목록 들여쓰기, 코드 블록 구문 강조) 및 네이티브 벡터 Mermaid 다이어그램(Flowchart, Sequence, Class/ER, State, Pie) 렌더링, HTML 내보내기.
- **강력한 찾기 / 바꾸기 / 파일에서 찾기 / 마크**
  - 일반 / 확장(`\n`, `\r`, `\t`, `\0`, `\xNN`) / 정규표현식(Regex), 열린 모든 문서 일괄 치환, **Find in Files / Replace in Files**(와일드카드 필터 및 하단 결과 도크), **Mark** 영구 강조, 1st~5th Style Token, 증분 검색.
- **편집 / 줄 작업 / 열 편집기 / 북마크 & 코드 폴딩**
  - 대소문자 변환 6종, 줄 복제(`⌘D`), 줄 이동(`⇧⌘↑`/`↓`), 줄 합치기(`⌘J`), 중복/빈 줄 제거, 10종 줄 정렬, 언어별 주석 토글(`⌘/`), 자동 완성(`^Space`), **Column Editor (`⌥C`)**, 북마크(`⌘F2`, `F2`, `⇧F2`), 괄호 매칭(`⌘B`), 코드 폴딩.
- **인코딩 & 줄바꿈(EOL) & 다국어 UI**
  - UTF-8, UTF-8-BOM, UTF-16 LE/BE, **EUC-KR(CP949)**, Shift-JIS, EUC-JP, GBK, GB18030, Big5 자동 감지 및 변환, `CRLF`/`LF`/`CR` 원클릭 전환.
  - English / 한국어 / 日本語 / 中文 UI 지원.
- **사이드바, 매크로, 내장 도구 & 자동 업데이트**
  - Folder as Workspace, Document Map(미니맵), Function List, Document List(다중 창 지원), Clipboard History, Character Panel(ASCII), 실시간 로그 추적(`tail -f`).
  - 매크로 녹화/재생(`⇧⌘P`)/영구 저장, `Run (F5)` 외부 명령 실행, Compare / Diff 비교기, Hex Viewer, JSON/XML 포매터, Base64/URL/HEX 변환, MD5/SHA-256 해시, GitHub Releases 기반 앱 자동 업데이트 확인 및 설치.

---

## 설치 (Installation)

### 1. GitHub Releases에서 DMG 다운로드 (권장)

1. [Releases](../../releases) 페이지에서 사용 중인 Mac 아키텍처에 맞는 DMG를 다운로드합니다.
   - Apple Silicon (M1 / M2 / M3 / M4): `VeloPad-<version>-arm64.dmg`
   - Intel Mac: `VeloPad-<version>-x86_64.dmg`
2. DMG를 열고 `VeloPad.app`을 `Applications` 폴더로 드래그합니다.
3. Apple 공증(Notarization) 없이 Ad-hoc 서명된 오픈소스 빌드이므로, 처음 실행 시 macOS Gatekeeper 경고가 표시되면 터미널에서 아래 명령을 한 번 실행하세요.

```bash
xattr -cr /Applications/VeloPad.app
```

### 2. macOS Finder 연동

`VeloPad.app`을 `/Applications`에 설치하면 Finder에서 바로 사용할 수 있습니다.

1. **연결 프로그램**: Finder에서 파일 우클릭 → **다음으로 열기(Open With)** → **VeloPad**
2. **기본 앱 지정**: Finder에서 파일 선택 → `⌘I` (정보 가져오기) → **다음으로 열기: VeloPad** → **모두 변경**
3. **Services 메뉴**: Finder에서 파일/폴더 우클릭 → **서비스** → **Open in VeloPad** (폴더는 *Folder as Workspace*로 열림)
4. **드래그 앤 드롭**: 파일/폴더를 VeloPad Dock 아이콘이나 창에 드래그
5. **터미널 연동**: `open -a VeloPad <파일경로>`

---

## 소스에서 빌드하기 (Build from Source)

### macOS 네이티브 빌드

요구 사항: Rust (stable), Python 3 + `pillow`

```bash
# 테스트 실행
cargo test

# 릴리즈 빌드
cargo build --release
```

### Docker로 크로스 컴파일 & DMG 생성

호스트에 Rust가 없어도 Docker(`osxcross` + MacOSX 14.5 SDK)로 `.app` 번들을 빌드하고 단위 테스트를 실행할 수 있습니다.

```bash
# Apple Silicon (arm64) 빌드 및 dist/VeloPad.app 생성
make build

# Intel Mac (x86_64) 빌드
make build-intel

# 배포용 DMG 생성 (dist/VeloPad-1.0.0-arm64.dmg + .sha256)
make dmg

# /Applications/VeloPad.app 설치 및 Finder 등록
make install

# Docker 내부 단위 테스트 실행
make test
```

---

## GitHub Actions 자동 배포 (Release Automation)

이 저장소에는 두 개의 GitHub Actions 워크플로가 포함되어 있습니다.

- **CI** ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)): `main` 브랜치 push 및 Pull Request마다 macOS 러너에서 `cargo test`를 자동 실행합니다.
- **Release macOS DMG** ([`.github/workflows/release.yml`](.github/workflows/release.yml)): Apple Silicon(`arm64`)과 Intel(`x86_64`)용 `.dmg` 및 `.sha256` 파일을 자동 빌드하고 검증합니다.

### 새 버전 배포 방법

```bash
# 1) 버전 태그 생성 및 푸시 (v* 패턴)
git tag v1.0.0
git push origin v1.0.0
```

태그를 푸시하면 GitHub Actions가 자동으로:
1. `aarch64-apple-darwin` 테스트 및 릴리즈 빌드 → `VeloPad-<version>-arm64.dmg` (+ `.sha256`) 생성
2. `x86_64-apple-darwin` 릴리즈 빌드 → `VeloPad-<version>-x86_64.dmg` (+ `.sha256`) 생성
3. 두 아키텍처의 DMG와 체크섬을 첨부한 **GitHub Release**를 자동 생성합니다.

> 태그 없이 테스트용 DMG만 빌드하려면 GitHub 저장소의 **Actions → Release macOS DMG → Run workflow**에서 수동 실행할 수 있습니다.

---

## 프로젝트 구조 (Project Structure)

```text
.
├── .github/workflows/         # GitHub Actions CI 및 macOS DMG 릴리즈 워크플로
├── docker/                    # osxcross 기반 macOS 크로스 컴파일 Dockerfile
├── macos/                     # Info.plist 및 앱 아이콘 리소스
├── scripts/                   # Docker 빌드, macOS 설치, DMG 패키징 스크립트
├── README.md                  # 영문 문서 (기본)
├── README.ko.md               # 한글 문서
└── src/
    ├── main.rs                # 진입점 (macOS Finder 핸들러 및 임베디드 아이콘)
    ├── lib.rs                 # 라이브러리 크레이트 루트
    ├── core/                  # GUI 독립적 핵심 엔진 (문서, 인코딩, 검색, 다중 분할 레이아웃, WYSIWYG, Mermaid, 매크로, 도구, 업데이터)
    ├── storage/               # 환경설정, 단축키 맵, Crash-Safe 다중 창 세션 자동 백업
    ├── theme/                 # XML 테마 엔진(Notepad++ XML 포맷 호환), syntect 구문 강조, HTML/인쇄 출력
    ├── platform/              # macOS 네이티브 Objective-C / Rust FFI 브리지
    ├── i18n/                  # 다국어 로컬라이제이션 (English/한국어/日本語/中文)
    └── ui/                    # GUI 계층 (eframe + egui: 에디터, WYSIWYG, 프리뷰, 패널, 아이콘, 폰트)
```

---

## 기여하기 (Contributing)

버그 리포트, 기능 제안, Pull Request를 환영합니다.

1. 이 저장소를 Fork하고 새 브랜치를 생성합니다. (`git checkout -b feat/my-feature`)
2. 변경 사항을 구현하고 단위 테스트가 모두 통과하는지 확인합니다. (`cargo test` 또는 `make test`)
3. 커밋 후 브랜치를 푸시하고 Pull Request를 생성합니다.

---

## 라이선스 및 상표권 고지 (License & Trademarks)

이 프로젝트는 **MIT License** 하에 배포되는 독립적인 오픈소스 프로젝트입니다. 자세한 내용은 [LICENSE](LICENSE) 파일을 참고하세요.

- VeloPad는 Rust로 처음부터 독자적으로 작성되었으며, 타 에디터의 소스 코드나 리소스를 포함하지 않습니다.
- 문서에 언급된 **Notepad++**, **Confluence** 등 모든 제3자 제품명 및 상표는 각 소유자의 자산이며, XML 테마 파일 형식 호환성이나 편집 UX 설명을 위한 목적으로만 언급되었습니다. VeloPad는 해당 프로젝트와 제휴·후원·공식 승인 관계가 아닙니다.
