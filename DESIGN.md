---
name: SmartClipboard Pro
description: 복사한 것마다 이름표가 붙는 Windows 클립보드 기록 앱
colors:
  label-blue: "#1f55c4"
  label-blue-solid: "#1f55c4"
  on-solid: "#ffffff"
  selection-red: "#d8322f"
  selection-red-text: "#b9211e"
  selection-red-solid: "#d8322f"
  paper: "#ffffff"
  pale-blue: "#e7edf8"
  ink: "#14203a"
  ink-muted: "#4b5a78"
  rule-line: "#cdd8ee"
  dark-label-blue: "#8db0ff"
  dark-label-blue-solid: "#2f66d6"
  dark-on-solid: "#ffffff"
  dark-selection-red: "#f0524a"
  dark-selection-red-text: "#ff8a82"
  dark-selection-red-solid: "#c93430"
  dark-paper: "#101828"
  dark-pale-blue: "#1b2740"
  dark-ink: "#e8eefa"
  dark-ink-muted: "#a3b3d0"
  dark-rule-line: "#32425f"
typography:
  title:
    fontFamily: "Malgun Gothic"
    fontSize: "15px"
    fontWeight: 700
  reading:
    fontFamily: "Malgun Gothic"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.7
  body:
    fontFamily: "Malgun Gothic"
    fontSize: "13px"
    fontWeight: 400
  body-strong:
    fontFamily: "Malgun Gothic"
    fontSize: "13px"
    fontWeight: 700
  code:
    fontFamily: "Consolas"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.7
  meta:
    fontFamily: "Malgun Gothic"
    fontSize: "12px"
    fontWeight: 400
  group-label:
    fontFamily: "Malgun Gothic"
    fontSize: "12px"
    fontWeight: 700
  sticker:
    fontFamily: "Malgun Gothic"
    fontSize: "12px"
    fontWeight: 500
rounded:
  sticker: "5px"
  control: "6px"
  surface: "8px"
spacing:
  tight: "6px"
  sm: "8px"
  row-gap: "10px"
  md: "12px"
  bar: "14px"
  pane: "16px"
components:
  sticker:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.label-blue}"
    typography: "{typography.sticker}"
    rounded: "{rounded.sticker}"
    width: "50px"
    height: "22px"
  sticker-selected:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.selection-red-text}"
    typography: "{typography.sticker}"
    rounded: "{rounded.sticker}"
    width: "50px"
    height: "22px"
  history-row:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "40px"
  history-row-selected:
    backgroundColor: "{colors.pale-blue}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "40px"
  sidebar-entry:
    backgroundColor: "{colors.pale-blue}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "0 8px"
    height: "30px"
  sidebar-entry-active:
    backgroundColor: "{colors.label-blue-solid}"
    textColor: "{colors.on-solid}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "0 8px"
    height: "30px"
  button-primary:
    backgroundColor: "{colors.label-blue-solid}"
    textColor: "{colors.on-solid}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "28px"
  button-outline:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "28px"
  button-danger:
    backgroundColor: "{colors.selection-red-solid}"
    textColor: "{colors.on-solid}"
    rounded: "{rounded.control}"
    height: "30px"
  input:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    height: "30px"
  dialog:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    rounded: "{rounded.surface}"
  mini-window:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    width: "420px"
    height: "520px"
---

# Design System: SmartClipboard Pro

## Overview

**Creative North Star: "견출지"**

복사한 것마다 이름표가 붙어 있다. 흰 종이에 파란 테두리를 두른 문구점 견출지가 이 앱의 형태를 정한다. 목록의 모든 행은 폭이 같은 이름표로 시작하고, 그 이름표에 텍스트·링크·이미지·코드·색상·파일이 글자로 적힌다. 행을 고르면 이름표가 파랑에서 빨강으로 바뀐다. 이 변화가 앱의 서명이다.

나머지는 조용하다. 바탕은 흰색, 옆줄과 고른 행은 옅은 파랑, 구역은 가는 선으로 나눈다. 장식 대신 복사한 내용이 먼저 읽힌다. 어두운 모드는 짙은 남색 바탕에서 같은 역할과 규칙을 그대로 쓴다. 기본 설정은 Windows의 밝기를 따르는 "시스템 설정"이고, 사용자가 "밝게"나 "어둡게"로 고정할 수 있다.

이 앱은 Rust와 GPUI로 그리는 Windows 네이티브 앱이다. 값의 원본은 `crates/desktop/src/theme.rs`와 각 화면 코드다. 유형을 알 수 없는 아이콘 목록과 어두운 런처 모양은 따르지 않는다.

**Key Characteristics:**
- 모든 기록 행 앞에 붙는 50×22px 글자 이름표
- 파랑은 구조와 조작, 빨강은 고른 항목과 위험
- 그림자 없는 평면 화면, 떠 있는 표면에만 그림자
- 12~15px의 좁은 글자 단계와 40px 행
- 밝은 팔레트와 어두운 팔레트가 같은 역할 이름을 공유

## Colors

흰 종이와 견출지 파랑, 빨강 한 가지로 이루어진 팔레트다. 괄호 안은 밝은 모드 / 어두운 모드 값이다.

### Primary
- **견출지 파랑** (`label-blue` #1f55c4 / #8db0ff): 이름표 테두리와 글자, 상단 막대와 미니 창 검색 줄의 2px 밑줄, 검색·고정·북마크 아이콘, 수집 상태 점, 포커스 테두리. 선과 글자에 쓴다.
- **채운 파랑** (`label-blue-solid` #1f55c4 / #2f66d6): 주 버튼과 켜진 옆줄 항목의 면. 위에는 항상 흰 글자(`on-solid` #ffffff)를 얹는다.

### Secondary
- **고른 빨강** (`selection-red` #d8322f / #f0524a): 고른 이름표의 테두리.
- **빨강 글자** (`selection-red-text` #b9211e / #ff8a82): 고른 이름표의 글자, "영구 삭제"와 "삭제" 같은 파괴적 글자 버튼.
- **채운 빨강** (`selection-red-solid` #d8322f / #c93430): 파괴적 확인 버튼의 면. 흰 글자를 얹는다.

### Neutral
- **종이** (`paper` #ffffff / #101828): 창, 이름표 안쪽, 대화상자, 메뉴의 바탕.
- **옅은 파랑** (`pale-blue` #e7edf8 / #1b2740): 옆줄, 고른 행, 미니 창 아래 줄, 변환 결과 칸.
- **잉크** (`ink` #14203a / #e8eefa): 본문.
- **흐린 잉크** (`ink-muted` #4b5a78 / #a3b3d0): 시각, 개수, 묶음 제목, 안내 문구.
- **괘선** (`rule-line` #cdd8ee / #32425f): 1px 구분선, 입력칸과 외곽선 버튼의 테두리.

### Named Rules
**The 빨강은 고른 것 Rule.** 목록에서 빨간 이름표는 고른 행 하나뿐이다. 미리보기의 이름표는 고른 항목 자신이므로 늘 빨강이다. 그 밖에 빨강을 쓰는 의도된 자리는 파괴적 동작이다.

**The 선과 면 Rule.** 선과 글자에는 `label-blue`, 흰 글자를 얹는 면에는 `label-blue-solid`를 쓴다. 밝은 모드에서는 값이 같지만 어두운 모드에서는 다르다. 빨강도 테두리, 글자, 면을 나눠 쓴다.

**The 4.5 대 1 Rule.** 글자색과 그 바탕은 밝기 모드와 상관없이 4.5:1 이상이어야 한다. `theme.rs`의 `text_colors_meet_wcag_aa` 테스트가 기본 조합을 확인하므로 새 조합도 여기에 더한다.

## Typography

**Body Font:** Malgun Gothic (맑은 고딕)
**Label/Mono Font:** Consolas (코드와 색상 내용에만)

한국어 Windows 문서 창 옆에서 이질감 없이 읽히는 글꼴이다. 크기 차이는 작고, 위계는 굵기와 흐린 잉크로 만든다. 창 전체의 기본값은 13px이고 라이브러리의 rem은 15px이다.

### Hierarchy
- **Title** (700, 15px): 미리보기의 링크 제목. 대화상자 제목은 라이브러리 기본 굵기(600)로 같은 크기다.
- **Reading** (400, 14px, 줄 높이 1.7): 미리보기 본문. 앱에서 가장 편하게 읽혀야 하는 글이다.
- **Body** (400, 13px): 행 요약, 옆줄, 버튼, 대화상자.
- **Body strong** (700, 13px): 앱 이름, 빈 목록 제목, 변환 묶음 제목.
- **Code** (400, 13px, 줄 높이 1.7): CODE와 COLOR 미리보기.
- **Meta** (400, 12px): 시각, 개수, 태그, 단축키 안내.
- **Group label** (700, 12px): "고정", "오늘", "어제", "이전"과 옆줄의 "유형", "컬렉션".
- **Sticker** (500, 12px): 이름표 글자.

### Named Rules
**The 12px 바닥 Rule.** 글자는 12px보다 작아지지 않는다. 한글 획이 뭉치지 않는 가장 작은 단계다.

## Layout

메인 창은 1000×660px로 열리고 820×480px까지 줄어든다. 위에는 50px 상단 막대가 있고, 앱 이름, 검색, 수집 상태, 메뉴, 창 버튼이 차례로 놓인다. 아래는 세 칸이다. 옆줄 156px과 기록 380px은 고정이고 미리보기가 남는 폭을 모두 가져간다. 폭에 따라 칸이 바뀌는 중단점은 없다.

기록은 고정 항목이 먼저 오고 오늘, 어제, 이전으로 묶인다. 검색 중에는 관련도 순서를 지키기 위해 날짜로 묶지 않고 "검색 결과 N개" 제목 하나만 둔다. 행은 40px, 옆줄 항목은 30px이다. 행 안의 이름표와 요약, 시각 사이는 10px이다.

미리보기는 좌우 16px 여백에 52px 머리 줄, 스크롤되는 내용, 메모와 컬렉션이 있는 바닥 줄로 나뉜다. "복사"는 머리 줄 오른쪽 끝에 있다.

미니 창은 420×520px 고정이며 커서가 있는 화면 가운데에 뜬다. 46px 검색 줄, 40px 행 목록, 30px 단축키 줄로 이루어진다. 대화상자 폭은 휴지통이 560px, 변환과 보안 보관함이 480px이다.

### Named Rules
**The 같은 세로줄 Rule.** 이름표는 유형과 상관없이 50px이라 요약 글이 항상 같은 자리에서 시작한다. 이름표를 글자 길이에 맞춰 늘이거나 줄이지 않는다.

## Elevation & Depth

화면에 붙어 있는 것에는 그림자가 없다. 깊이는 `paper`와 `pale-blue`의 면 차이, 1px 괘선, 상단의 2px 파란 줄로 나타낸다. 그림자는 화면 위에 잠깐 뜨는 표면에만 있고, 모두 컴포넌트 라이브러리(gpui-component 1.1.0)의 기본값이다.

### Shadow Vocabulary
- **대화상자** (`0 20px 25px -5px rgba(0,0,0,.1), 0 8px 10px -6px rgba(0,0,0,.1)`): 휴지통, 변환, 보안 보관함, 확인 창. 뒤는 검정 5%(어두운 모드 20%)로 덮는다.
- **메뉴** (`0 4px 3px -1px rgba(0,0,0,.1), 0 2px 2px -2px rgba(0,0,0,.1)`와 1px 고리): 드롭다운 메뉴.
- **알림** (`0 10px 7.5px -3px rgba(0,0,0,.1), 0 4px 3px -4px rgba(0,0,0,.1)`): 오른쪽 아래 320px 알림.

### Named Rules
**The 붙은 것은 평평하게 Rule.** 행, 이름표, 버튼, 세 칸에는 그림자를 주지 않는다.

## Shapes

모서리는 살짝만 둥글다. 이름표와 이미지 미리보기는 5px, 행·옆줄·버튼·입력칸은 6px, 대화상자와 알림은 8px이다. 이름표 테두리는 1.5px로 보통 괘선(1px)보다 두꺼워 견출지로 읽힌다. 색상 미리보기는 폭 전체에 120px 높이의 사각형이다.

수집 상태 점만 완전한 원(8px)이다. 수집 중이면 채우고, 일시정지나 프라이버시 모드면 테두리만 남긴다.

포커스 자리는 투명한 2px 테두리로 미리 잡아 둔다. 그래서 키보드 포커스가 와도 내용이 움직이지 않는다.

## Components

### 이름표 (Signature)
견출지 한 장. 작지만 목록에서 가장 먼저 눈에 들어온다.
- **Shape:** 50×22px, 5px 모서리, 1.5px 테두리, 가운데 정렬
- **Default:** `paper` 바탕에 `label-blue` 테두리와 글자
- **Selected:** 바탕은 그대로, 테두리는 `selection-red`, 글자는 `selection-red-text`
- **Text:** 텍스트, 링크, 이미지, 코드, 색상, 파일. 아이콘으로 바꾸지 않는다.
- 메인 목록, 미니 창, 휴지통, 미리보기가 같은 함수(`widgets::sticker`)를 쓴다.

### 기록 행
- **Shape:** 높이 40px, 6px 모서리. 이름표, 한 줄 요약, 북마크·고정 아이콘(12px, 파랑), 상대 시각 순서
- **Hover:** 메인 목록은 `pale-blue` 50%. 미니 창은 포인터가 간 행이 곧바로 선택된다.
- **Selected:** `pale-blue` 바탕과 빨간 이름표
- **Focus:** 메인 목록에서 키보드로 움직일 때만 2px `label-blue` 테두리

### Buttons
차분하고 조밀하다. 한 화면에 채운 버튼은 가장 중요한 동작 하나다.
- **Shape:** 6px 모서리. 미리보기 머리 줄은 28px, 그 밖의 기본 높이는 30px
- **Primary:** `label-blue-solid` 바탕에 흰 글자. Hover는 90%, 누름은 80% 불투명도
- **Outline:** 1px `rule-line` 테두리. 밝은 모드 바탕은 `paper`, 어두운 모드는 괘선 색을 옅게 섞는다. 고정과 북마크처럼 켜고 끄는 버튼은 켜지면 바탕이 짙어진다.
- **Ghost:** 테두리와 바탕이 없다. 수집 상태, 메뉴, 목록 안의 "영구 삭제"에 쓴다.
- **Danger:** `selection-red-solid` 바탕에 흰 글자. Hover와 누름은 밝기를 0.92배, 0.84배로 낮춘다.
- **Focus:** `label-blue` 테두리와 바깥 3px 고리(50%)
- **Disabled:** 글자와 바탕이 흐려진다. 자리는 유지한다.

### Inputs / Fields
- **Style:** 30px 높이, 6px 모서리, 1px `rule-line` 테두리. 상단 검색칸은 32px이고 앞에 파란 돋보기가 있다.
- **Focus:** 버튼과 같은 파란 테두리와 3px 고리
- **미니 창 검색:** 테두리 없이 46px 줄 전체를 쓰고, 아래 2px 파란 줄이 경계가 된다.

### Navigation
- **옆줄 항목:** 30px 높이, 6px 모서리, 왼쪽에 이름, 오른쪽에 개수(12px, `ink-muted`)
- **Hover:** `rule-line` 60%
- **Active:** `label-blue-solid` 바탕에 흰 글자와 흰 개수
- **Focus:** 꺼진 항목은 2px `label-blue`, 켜진 항목은 파란 면 위에서 보이도록 2px `ink` 테두리

### 수집 상태
8px 점과 "수집 중", "일시정지", "프라이버시 모드" 글자. 메인 창에서는 항상 보이고 눌러서 바꾼다. 미니 창은 수집이 멈췄을 때만 아래 줄 오른쪽에 보여 준다.

### 대화상자와 알림
- **대화상자:** 8px 모서리, 1px `rule-line` 테두리, `paper` 바탕. 250ms로 나타난다.
- **확인 창:** 취소는 외곽선, 확인은 주 버튼이고 파괴적이면 빨간 버튼이다. 버튼에 "설치", "영구 삭제"처럼 할 일을 적는다.
- **알림:** 폭 320px, 오른쪽 아래, 아래 여백 70px로 미리보기 바닥 줄을 피한다. 새 알림이 앞의 것을 대신한다.

## Do's and Don'ts

### Do:
- **Do** 복사한 항목이 나오는 모든 목록에서 행을 50×22px 이름표로 시작한다.
- **Do** 색은 `Palette::get(cx)`의 역할로 가져오고, 밝은 값과 어두운 값을 함께 정한다.
- **Do** 수집 상태를 점의 채움과 글자로 함께 알린다.
- **Do** 새 포커스 테두리는 투명한 2px 자리를 먼저 두고 색만 바꾼다.
- **Do** 상대 시각, 개수, 안내에는 12px `ink-muted`를 쓴다.

### Don't:
- **Don't** 유형을 아이콘만으로 나타내지 않는다.
- **Don't** 강조나 장식을 위해 빨강을 쓰지 않는다.
- **Don't** 어두운 모드의 `dark-label-blue` #8db0ff 면에 흰 글자를 얹지 않는다. 채운 면은 #2f66d6이다.
- **Don't** 화면에 붙은 행, 이름표, 칸에 그림자를 주지 않는다.
- **Don't** 12px보다 작은 글자를 쓰지 않는다.
