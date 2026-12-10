# VeloPad Markdown & Mermaid 데모

`⇧⌘M` (또는 툴바의 **눈 모양 미리보기 아이콘**)을 누르면 좌측 편집기와 우측 **실시간 렌더링 미리보기**를 나란히 볼 수 있습니다.

## 1. 서식, 체크리스트 & GFM 표

- **굵게(Bold)**, *기울임(Italic)*, ~~취소선(Strikethrough)~~, `인라인 코드`
- [x] 마크다운 실시간 렌더링 (`pulldown-cmark`)
- [x] 네이티브 Rust 벡터 Mermaid 다이어그램 렌더링
- [ ] HTML 내보내기 테스트 (`HTML` 버튼 클릭)

> Notepad++ 호환 테마(`DarkModeDefault`, `Dracula`, `Obsidian`, `Default Light` 등)에 맞춰 미리보기와 다이어그램 색상이 자동으로 조화를 이룹니다.

| 기능 | 단축키 | 상태 |
| :--- | :--- | :--- |
| 마크다운/Mermaid 미리보기 | `⇧⌘M` | 지원 |
| 찾기 / 바꾸기 | `⌘F` / `⌘H` | 지원 |
| 스타일 설정 (XML 테마) | `설정 → 스타일 설정` | 지원 |

## 2. 구문 강조 코드 블록

```rust
fn main() {
    let editor = "VeloPad";
    println!("Hello from {} on macOS!", editor);
}
```

## 3. Mermaid Flowchart

```mermaid
flowchart LR
    A([Finder 파일 열기]) --> B[VeloPad 탭 로드]
    B --> C{마크다운 / Mermaid?}
    C -->|Yes| D[실시간 미리보기 렌더링]
    C -->|No| E[(구문 강조 코드 편집)]
```

## 4. Mermaid Sequence Diagram

```mermaid
sequenceDiagram
    participant U as 사용자
    participant F as macOS Finder
    participant M as VeloPad
    U->>F: 파일 더블클릭
    F->>M: application:openURLs:
    M-->>U: 새 탭으로 즉시 열기
```

## 5. Mermaid Pie Chart

```mermaid
pie title VeloPad 코드 구성
    "Rust Core & UI" : 78
    "Mermaid & Theme Engine" : 17
    "macOS Objective-C Bridge" : 5
```
