---
version: 1
slug: "crates-desktop-src-main-rs"
primary_target: "crates/desktop/src/main.rs"
related_targets: ["crates/desktop/src/mini.rs"]
---

# 데스크톱 앱 (메인 창 + 미니 창)

- Scope: `crates/desktop`의 메인 창과 Alt+V 미니 창
- Mode: Operate
- Audience/job: 작업 중 예전에 복사한 것을 찾아 붙여넣기, 그리고 기록 정리. 비중은 같다.
- Constraints: GPUI, 한국어, 키보드 우선, 고정 항목이 항상 맨 위. 기존 5개 테마는 폐기하고 밝게/어둡게/시스템 설정으로 바꾼다.

## Direction contract

- **THESIS:** 복사한 것마다 이름표가 붙어 있다. 유형을 알 수 없는 아이콘 목록, 어두운 런처 모양을 거부한다.
- **OWN-WORLD:** 흰 바탕, 견출지 파랑 `#1f55c4` 테두리, 옅은 파랑 `#e7edf8` 면. 빨강 `#d8322f`는 지금 고른 항목의 이름표와 파괴적 동작에만 쓴다. 어두운 모드는 짙은 남색 바탕에 같은 규칙을 쓴다. 장면: 낮의 사무실에서 흰 문서 창 옆에 잠깐 띄우므로 밝은 모드가 기본이고, Windows가 어두우면 따라간다.
- **STORY:** 이름표로 종류를, 날짜로 시점을 찾고 Enter로 가져간다.
- **FIRST VIEWPORT:** 960×640. 상단 50px에 앱 이름, 검색, 수집 상태, 메뉴. 아래는 156px 옆줄(전체·고정·북마크, 유형, 컬렉션), 380px 기록(고정/오늘/어제/이전 묶음, 40px 행), 나머지는 미리보기. 복사 버튼은 미리보기 오른쪽 위.
- **FORM:** 견출지. 후보 목록 1번, 사용자가 선택한 pick 카드. seed:eb3e378478623e5f. 시그니처: 모든 행 앞의 고정 폭 이름표가 고르는 순간 파랑에서 빨강으로 바뀐다.
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"
