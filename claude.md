# SmartClipboard Pro - Claude 작업 가이드

> Python/PyQt6 클래식 에디션(`legacy/`)은 v11.0.1을 마지막으로 종료되어
> 저장소에서 제거됐습니다. 이 파일에 있던 Python 절차·payload·spec 규칙은
> 더 이상 유효하지 않습니다. 현행 규칙은 루트 `AGENTS.md`가 유일한 기준입니다.

## 현재 개발 표면

- Rust + GPUI (`crates/core`, `crates/desktop`), 버전은 `Cargo.toml` 기준
- 릴리즈 전용 서명 스크립트: `tools/build_update_manifest.py`
- UI 규칙·디자인: `PRODUCT.md`, `DESIGN.md`

## 필수 검증

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 릴리즈

- 태그(`v*`) 푸시가 `.github/workflows/release.yml`을 실행한다.
- 네이티브 매니페스트 서명은 `tools/build_update_manifest.py`가 담당하며,
  정식 payload 바이트와 동일함을 `tools` 스크립트 내 주석과 감사 기록이 보증한다.
- 레거시 피드(`updates/latest.json`)는 v11.0.1에서 동결됐다.
