# SmartClipboard Pro - Gemini 작업 가이드

> Python/PyQt6 클래식 에디션(`legacy/`)은 v11.0.1을 마지막으로 종료되어
> 저장소에서 제거됐습니다. 현행 규칙은 루트 `AGENTS.md`가 유일한 기준입니다.

## 프로젝트 현황

- **메인 코어**: Rust + GPUI (`crates/core/`, `crates/desktop/`)
- **DB 스키마**: 기존 SQLite WAL `clipboard_history_v6.db` 바이너리 100% 호환
- **테스트 스위트**: `crates/core/tests/` 및 각 크레이트 단위 테스트
- **릴리즈 도구**: `tools/build_update_manifest.py` (서명 매니페스트 생성)

## 검증 커맨드

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Native Architecture Notes

- UI는 GPUI 네이티브이며 코어는 `crates/core`, UI는 `crates/desktop`에 있습니다(`docs/gpui-ui-stack-design.md`).
- 기존 SQLite WAL `clipboard_history_v6.db` 스키마와 100% 무변경 상호운용됩니다.
- Windows 네이티브 `WM_CLIPBOARDUPDATE` 이벤트 리스너를 사용하여 폴링 없는 초저지연 클립보드 감시가 수행됩니다.
- PBKDF2-HMAC-SHA256 (480,000 iter) 및 Fernet (AES-128-CBC + HMAC-SHA256) 암호화 레이어를 사용합니다.
- 레거시 피드(`updates/latest.json`)는 v11.0.1에서 동결됐습니다.
