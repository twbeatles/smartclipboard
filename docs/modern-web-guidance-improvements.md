# Modern Web Guidance 적용 기록 (2026-12-17)

> 이 문서가 다루는 React UI는 2026-12-24에 GPUI로 교체되며 제거됐습니다. 기록으로만 남깁니다.

범위: `src/` + `index.html` (Tauri 웹뷰. `legacy/` 파이썬 구현은 범위 밖).
기준: `modern-web-guidance` 스킬(`legacy-scan src --json` + 가이드 원문).
스캔 6건 → 재스캔 0건.

## 반영 내용

- IME Enter 가드 4건: `AppMenu.tsx`(컬렉션 추가), `Preview.tsx`(메모 확정), `VaultDialog.tsx` 2건(잠금 해제·항목 추가)
  - `nativeEvent` 캐스트로 타입 통과 (`@types/react`에 `isComposing`이 없어서)
- 스크롤바 표준화: `scrollbar-width`/`scrollbar-color` 추가, webkit 규칙은 폴백 블록으로 이동
- 공용 `Modal.tsx`: 바깥 클릭 닫힘을 눌렀다 뗐다 둘 다 바깥일 때만 동작하게 교정 (텍스트 드래그 오작동 방지), `aria-modal` + 스크롤 체이닝 방지 추가

## 적용하지 않은 것

- `color-scheme` 동기화: 테마가 다브랜드 팔레트라 단일 라이트/다크 토글 가이드와 맞지 않아 제외

## 검증

- `npm run typecheck` 통과, `npm run build` 성공 (테스트 스크립트 없음)
