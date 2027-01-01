# SmartClipboard Native Migration Parity Matrix

이 문서는 기존 Python/PyQt6 구현(`smartclipboard_app`, `smartclipboard_core`)과 Rust + Tauri 2 네이티브 구현(`native/`) 간의 기능 동등성(Parity) 및 마일스톤별 검증 상태를 추적합니다.

최종 갱신일: 2026-12-30  
대상 버전: SmartClipboard Pro v11.0.2  
작업 브랜치: `feature/rust-tauri-migration`

> 2026-12-24 안내: UI는 Tauri/React에서 GPUI 네이티브(`crates/desktop`)로 전환됐다.
> 아래의 Tauri·npm·`App.tsx` 서술은 전환 전 기록이며, 현행 검증은 `cargo fmt --check` /
> `cargo clippy --all-targets -- -D warnings` / `cargo test`를 따른다. 최신 감사 상태는 루트 `PROJECT_AUDIT.md` 참조.
> 2026-12-26 안내(3차 감사): 아래 §§1-7의 마일스톤·검증 수단·소스 경로 표기는 Tauri 시절의
> 역사 기록으로 유지한다. 현행 구조·검증 게이트와 다를 수 있으므로, 구현 판단의 근거로 쓰지 말고
> `AGENTS.md`와 루트 `PROJECT_AUDIT.md` §§11-13(3차·5차·6차 수정 기록)을 따른다.
> 2026-12-30 안내(6차 감사): §§1-7은 계속 역사 기록이다. 6차 5건·공백·문서 불일치 수정은 아래 §13을 따른다.

---

## 1. 마일스톤별 진행 및 검증 현황

| Milestone | 영역 | 상태 | 검증 수단 | 비고 |
|---|---|:---:|---|---|
| **Milestone A** | Baseline & Parity Fixtures | **COMPLETED** | `generate_fixtures.py`, `generate_vault_vectors.py`, `benchmark_baseline.py` | 합성 DB v6 및 Fernet 골든 벡터 구축 완료 |
| **Milestone B** | Tauri 2 Skeleton & Tray | **COMPLETED** | `npm run build`, `cargo check`, 5대 테마 CSS 변수 | React 19 + Tailwind CSS + Tray + Single Instance |
| **Milestone C** | DB Read-only & FTS5 Parity | **COMPLETED** | `cargo test --test db_read_parity_tests`, `test_cross_parity.py` | FTS5 한글/영어/코드 검색 100% 일치 |
| **Milestone D** | DB Write Parity & Merge | **COMPLETED** | `cargo test --test db_write_parity_tests` | `add_item`, `replace_text_item_or_merge`, FTS 트리거 자동 동기화 |
| **Milestone E** | Win32 Clipboard Listener | **COMPLETED** | `cargo test --test clipboard_pipeline_tests` | `WM_CLIPBOARDUPDATE`, 디바운스, 내부 복사 가드, 복사 규칙, 텍스트 자동 분류 |
| **Milestone F** | File/Image & Paste Last | **COMPLETED** | `cargo test --test file_image_tests` | `CF_HDROP` 정규화/시그니처, DIB->PNG 변환, `SendInput` Ctrl+V |
| **Milestone G** | Full Vault Lifecycle | **COMPLETED** | `cargo test --test vault_lifecycle_tests`, `vault_interop_tests` | PBKDF2 480k, 언락/락, 원자적 비밀번호 변경 및 전체 재암호화 |
| **Milestone H** | Catalogs & Action Palette | **COMPLETED** | `cargo test --test catalog_and_palette_tests` | 컬렉션/스니펫/휴지통 CRUD, 수동 Action Palette 엔진 |
| **Milestone I** | Import/Export & Packaging | **COMPLETED** | `cargo test --test import_export_tests` | JSON/CSV 라운드트립, 앱 데이터 경로 리졸버, Clippy 0 warnings |

---

## 2. 기능 동등성 매트릭스 (Feature Parity Matrix)

### 2.1 클립보드 수집 및 파이프라인
| 기능 | Python 소스 위치 | Native 소스 위치 | Parity 상태 | 테스트 검증 |
|---|---|---|:---:|---|
| **텍스트 수집** | `features/clipboard/pipeline.py` | `clipboard/win32/` (text), `clipboard/pipeline.rs` | **100%** | `test_text_classifier_parity` |
| **Win32 OS 리스너** | `features/clipboard/controller.py` | `clipboard/win32/` (listener, `WM_CLIPBOARDUPDATE`) | **100%** | `test_internal_write_guard` |
| **내부 복사 가드** | `ui/clipboard_guard.py` | `clipboard/internal_guard.rs` | **100%** | `test_internal_write_guard` |
| **파일 경로 수집** | `core/file_paths.py` | `clipboard/file_reader.rs`, `database/file_paths.rs` | **100%** | `test_file_signature_and_normalize_parity` |
| **이미지 DIB 수집** | `features/clipboard/pipeline.py` | `clipboard/image_reader.rs` (PNG 변환) | **100%** | `test_dib_to_png_conversion` |
| **복사 규칙 엔진** | `core/db_parts/automation/rules.py` | `clipboard/copy_rules.rs` | **100%** | `test_copy_rules_engine` |
| **텍스트 자동 분류** | `core/actions.py` | `clipboard/classifier.rs` | **100%** | `test_text_classifier_parity` |
| **Paste Last** | `features/clipboard/services.py` | `paste/` (key `SendInput` Ctrl+V, flows) | **100%** | `paste_last_command` IPC |

### 2.2 데이터베이스 및 저장소
| 기능 | Python 소스 위치 | Native 소스 위치 | Parity 상태 | 테스트 검증 |
|---|---|---|:---:|---|
| **스키마 호환성** | `core/database.py` (v6) | `database/connection.rs` | **100%** | `test_history_list_ordering_and_fields` |
| **히스토리 조회** | `core/db_parts/history/queries.py`| `database/history_reader.rs` | **100%** | `test_history_list_ordering_and_fields` |
| **FTS5 전문 검색** | `core/db_parts/search/` | `database/search_reader.rs` | **100%** | `test_fts5_search_korean_and_english` |
| **항목 추가 및 중복 병합**| `core/db_parts/history/write.py` | `database/history_writer/` (items) | **100%** | `test_text_add_and_deduplication`, `test_file_add_and_signature_deduplication` |
| **텍스트 수정 및 병합** | `core/db_parts/history/write.py` | `database/history_writer/` (items) | **100%** | `test_replace_text_or_merge` |
| **고정 / 북마크 / 사용횟수** | `core/db_parts/history/metadata.py`| `database/history_writer/` (flags) | **100%** | `test_type_and_bookmark_filters` |
| **휴지통 (Soft Delete)** | `core/db_parts/retention/trash.py`| `database/history_writer/` (trash) | **100%** | `test_soft_delete_and_restore` |
| **컬렉션 & 스니펫 CRUD**| `core/db_parts/catalog/` | `database/catalog_writer.rs` | **100%** | `test_collection_crud_and_cascade_null`, `test_snippet_crud` |

### 2.3 보안 및 Vault
| 기능 | Python 소스 위치 | Native 소스 위치 | Parity 상태 | 테스트 검증 |
|---|---|---|:---:|---|
| **PBKDF2-HMAC-SHA256** | `features/vault/crypto.py` | `vault/fernet.rs` | **100%** | `test_pbkdf2_key_derivation_parity` |
| **Fernet 암복호화** | `cryptography.fernet.Fernet` | `vault/fernet.rs` | **100%** | `test_python_encrypted_samples_decrypt_in_rust` |
| **마스터 비밀번호 설정/검증**| `features/vault/service.py` | `vault/manager/` (password) | **100%** | `test_vault_setup_and_unlock` |
| **원자적 비밀번호 변경** | `features/vault/service.py` | `vault/manager/` (password) | **100%** | `test_vault_change_password_and_reencryption` |

### 2.4 유틸리티 & 마이그레이션
| 기능 | Python 소스 위치 | Native 소스 위치 | Parity 상태 | 테스트 검증 |
|---|---|---|:---:|---|
| **Action Palette 엔진** | `core/action_palette/` | `action_palette/mod.rs` | **100%** | `test_action_palette_execution` |
| **JSON Export / Import** | `features/import_export/json_codec.py`| `import_export/` (export_json, import_json) | **100%** | `test_json_export_and_import_roundtrip` |
| **CSV Export** | `features/import_export/csv_codec.py`| `import_export/` (export_csv, import_csv) | **100%** | `test_csv_export` |
| **데이터 디렉터리 리졸버** | `core/app_paths.py` | `paths/mod.rs` | **100%** | `test_paths_resolution` |

---

## 3. 검증 통과 요약

- **Rust 테스트**: 전체 그린 (G-3 업데이터 18건 + G-4 fetch_title 12건 포함; vault/pipeline/parity 스위트 포함)
- **Rust Clippy**: `cargo clippy --all-targets -- -D warnings` 클린 (CI 게이트와 동일 조건)
- **Frontend 빌드**: 변경 후 재확인 필요 (`npm run build`)
- **Python 회귀 테스트**: 230개 전체 통과 (`pytest`, 레거시 기준)
- **Python 정적 분석**: 0 errors, 1 warning (`pyright`, 레거시 기준)

> 2026-09-20 기능 감사 후속 조치(Follow-up 2 포함)는 로컬에서 검증했다.
> `cargo test` 전체 그린, `cargo clippy --all-targets -- -D warnings` 클린, `tsc --noEmit` 클린.
> `npx tauri build` 전체 패키징은 CI(`ci.yml`)에서 확인한다.

## 4. 감사 후속 조치 (2026-09-20, `PROJECT_AUDIT.md` 대응)

| 감사 이슈 | 상태 | 비고 |
|---|---|---|
| ISSUE-001 paste-last 가드·순서 | ✅ 수정 | guard 공유(AppState) + 최근복사 쿼리 + 쓰기 후 표시 |
| ISSUE-002 비밀번호 변경 원자성 | ✅ 수정 | BEGIN/COMMIT+ROLLBACK, 손상 행 전체 실패, INSERT OR REPLACE, 새 비밀번호 8자, 재초기화 거부 |
| ISSUE-003 Fernet 결정적 IV | ✅ 수정 | `getrandom` CSPRNG 사용 |
| ISSUE-004 unlock 실패 리셋 | ✅ 수정 | 실패 분기 `self.lock()` |
| ISSUE-005 복원 컬렉션·FILE 손실 | ✅ 수정 | dangling → NULL, `deleted_history`에 file 컬럼 + 마이그레이션 |
| ISSUE-006 JSON 크로스호환 단절 | ✅ 수정 | `items`/`history` 이중 읽기, remap, 백업, FILE 서명, CSV import·Markdown export 추가 |
| ISSUE-007 마이그레이션·DB 경로 | ✅ 수정 | `PRAGMA user_version` + `migrate_schema()`, 경로 리졸버 일원화 |
| ISSUE-008 이미지 라벨·가드 | ✅ 수정 | 실측 dims, IMAGE 분기 guard 검사 |
| ISSUE-009 쓰기 거짓 성공 | ✅ 수정 | 실패 시 `false` + 원본 보존 순서 |
| ISSUE-010 보존 미집행 | ✅ 수정 | `purge_expired_trash` + `max_history` + 기동 purge + 캡처 후 enforce |
| G-1 쓰기 IPC 부재 | ✅ 수정 | 32개 신규 command 등록 (히스토리/컬렉션/스니펫/설정/팔레트/IO/Vault) |
| G-2 단축키·미니윈도우 | ✅ 수정 | Alt+V / Ctrl+Shift+Z 등록 + 실패 시 UI 이벤트 |
| G-3 네이티브 자동 업데이트 | ✅ 수정 | `updater/` 검증·스테이징·적용 + CLI + 커맨드 5개 + UI, 릴리즈 서명 발행. 2026-10-21 rename 기반 원자적 교체로 보완(WinError 5 회피): 설치본 rename → 스테이지드 rename, 낡은 백업 덮어쓰기, 두 이동 사이 중단 시 백업 복구, 헬퍼·`--smoke` 자식 부트로더 환경변수 제거 |
| G-4 URL 제목 자동화 | ✅ 수정 | SSRF 차단·HTML 제한 읽기·256개/24h 캐시 + 파이프라인 연동 |
| G-5 tray 상태 이원화 | ✅ 수정 | IPC + emit + settings 영속 + 기동 복원 |
| G-6 CSV import·Markdown | ✅ 수정 | 구현됨 |
| G-7 스니펫 충돌 검증 | ✅ 수정 | 스니펫 간 중복 거부 (앱·글로벌 핫키 대조는 UI 범위) |
| G-8 FTS 하드 실패 | ✅ 수정 | LIKE 폴백 |

여전히 남은 것: CSP 정책 확정(G-10), 평문 zeroize(G-9), `claude.md` 전면 갱신. G-3/G-4는 Follow-up 2에서 해소했다.

---

## 5. 릴리즈 파이프라인 메모 (2026-09-20)

- v10.8 `Release` 실패 2건 수정: spec 아이콘 탐색, GUI 바이너리 스모크 체크(Native `Start-Process -Wait`, Legacy `--smoke-file` 마커), `package-smoke.yml` 경로(`legacy/python`) 갱신.
- 매 push 실행되는 `release-guard` 잡이 `check_release_prereqs.py`로 릴리즈 전제조건(아이콘·버전 정합·스모크 패턴)을 검사.
- 버전 정합 규칙: `Config.VERSION`은 `Cargo`/`package.json`과 short-form(`10.8` == `10.8.0`) 일치, `tauri.conf.json`은 Cargo와 완전 일치.

---

## 6. 품질·보안 감사 후속 (2026-09-25, `PROJECT_AUDIT.md` §11 참조)

| 항목 | 상태 | 내용 |
|---|---|---|
| fmt 미준수 8파일 | ✅ 수정 | `cargo fmt --all`, CI `fmt --check` 게이트 추가 |
| CF_HDROP 고정 버퍼 | ✅ 수정 | 2-pass 조회 + 32k 상한 + TOCTOU 클램프 (`file_reader.rs`) |
| NUL 무제한 스캔 | ✅ 수정 | `GlobalSize` 바운드 + `utf16_nul_len` 단위 테스트 4건 (`clipboard/win32/bindings.rs`) |
| CI audit 게이트 | ✅ 수정 | `cargo-audit` 설치 + `cargo audit` 잡 추가 |
| audit 경고 7건 | ⏳ 업스트림 대기 | Tauri 경유 transitive, 제거 경로 없음 |
| 테스트 79건 | ✅ 통과 | 신규 4건 포함 전 스위트 그린 |

여전히 남은 것: CSP 정책 확정(G-10), 평문 zeroize(G-9), `claude.md` 전면 갱신, audit 경고 7건 업스트림 추적, 줄바꿈 규정(LF 현실 vs CRLF 문서) 정리.

---

## 7. v10.9 네이티브 UI/UX 리팩토링 (2026-10-05)

| 항목 | 내용 |
|---|---|
| 화면 구조 | 사이드바·9버튼 툴바 제거 → 검색 + 유형 칩 + 목록/미리보기. 보조 기능은 `⋯` 메뉴. `App.tsx`를 `src/components/`·`src/lib/`로 분리 |
| 흐름 수정 | `history_changed` 구독(목록 자동 갱신), invoke 인자 camelCase 정합(휴지통 복원/영구삭제·팔레트·보관함 비밀번호 변경), 검색 디바운스 + 응답 순번 검사 |
| 신규 IPC | `history_copy`(write_guard 경유 복사), `history_paste`(미니 창 → 이전 창 붙여넣기), `history_set_collection` |
| 창/트레이 | 메인 창 닫기 = 트레이 숨김, 트레이 좌클릭 복원, 미니 창 blur 시 숨김, 설정 메뉴는 `open_settings` 이벤트 |
| 팔레트 | 액션별 `effect`(`replace`/`copy`/`view`): SHA-256은 클립보드만, 통계는 표시만 |
| 보안 보관함 | 다이얼로그를 닫으면 백엔드도 잠금 |
| 업데이터 보완 | 실행 중 exe 덮어쓰기(WinError 5) 대신 rename 2단계 교체. 낡은 백업 덮어쓰기, 중단 시 백업 복구, 헬퍼·`--smoke`·재기동 자식 부트로더 환경변수 제거. 레거시(`update_installer.py`)·네이티브(`updater/installer/`) 동일 적용 + 회귀 테스트 |
| 검증 | `cargo clippy`·`cargo test` 전 스위트 통과(신규 `test_set_collection_assign_and_detach` 포함), `npm run build` 통과 |

미검증: 실제 Tauri 앱에서의 미니 창 붙여넣기·트레이·창 닫기 동작은 수동 확인 필요.

**CI 경량화 (2026-10-05)**: `ci.yml`을 main push/PR 한정 + 문서 변경 제외 + 동시 실행 취소로 줄이고, native 1잡 + legacy 1잡(Python 3.13, release-guard 포함)으로 통합. 매 push의 `cargo install cargo-audit`와 `tauri build`는 제거(릴리즈 워크플로가 빌드 담당). 의존성 감사는 필요 시 수동 `cargo audit`.

---

## 8. UI 스택 전환: Tauri/React → GPUI (2026-12-24)

설계와 실측은 `docs/gpui-ui-stack-design.md` 참조. 위 1~7절의 `src-tauri/`, `src/`, `npm` 경로는 당시 기록이다. 현재 코어는 `crates/core`, UI는 `crates/desktop`에 있다.

| 항목 | 내용 |
|---|---|
| 붙여넣기 버그 | `SendInput` 구조체 크기가 틀려(48바이트) `Alt+V` 붙여넣기와 `Ctrl+Shift+Z`가 항상 실패했다. 40바이트로 고치고 컴파일 시점에 크기를 검사한다 |
| 이미지 복사 | 브라우저 클립보드 대신 `CF_DIB`로 직접 쓴다. 미니 창에서도 이미지를 붙여넣을 수 있다 |
| 테마 | 5종 → 시스템 설정/밝게/어둡게. 저장된 `Light`는 밝게, `Dark`·`Purple`·`Midnight`는 어둡게, 기본값이던 `Ocean`은 시스템 설정으로 읽는다 |
| 트레이 | 프라이버시·일시정지 항목에 체크 표시, 전환 상태를 설정에 저장 |
| 사이드바 | 전체/고정/북마크/유형/컬렉션별 전체 개수 표시(`history_counts`) |
| 메모리 | 트레이 대기 138.3MB → 21.9MB, 메인 창 표시 139.1MB → 24.2MB, 프로세스 8개 → 1개 |
| `Alt+V` | 창 표시까지 중앙값 26.2ms → 6.6ms |
| 누른 키와의 충돌 | `Ctrl+Shift+Z`를 누른 채 붙여넣으면 Shift가 섞이므로, Ctrl+V 전에 눌린 Shift/Alt/Win을 먼저 뗀다 |
| 변환 | 클립보드를 DB보다 먼저 쓴다. 클립보드 쓰기에 실패하면 원본이 바뀌지 않는다 |
| 업데이트 | 설치 뒤 새 버전을 자동으로 다시 실행하고(이전에는 안내만 하고 종료), 완료 알림에 버전을 표시한다 |
| 새 DB의 색인 트리거 | 네이티브가 만든 DB의 `history_ad`/`history_au`가 일반 FTS5 표에 쓸 수 없는 `'delete'` 명령을 써서 모든 UPDATE/DELETE가 실패했다. Python과 같은 정의로 바꾸고, 잘못된 트리거는 DB를 열 때 교체한다(`drop_broken_triggers`) |

---

## 9. 2026-12-24 기능·런타임 안정성 감사 및 수정 기록

상세는 루트 `PROJECT_AUDIT.md`(1차 감사 + 수정 + 2차 감사) 참조. 아래는 코드 수정이 수반된 항목만 요약한다.

| 감사 지적 | 수정 내용 | 검증 |
|---|---|---|
| FILE 복사·붙여넣기가 경로 텍스트로 기록됨 | `CF_HDROP` 쓰기(`build_hdrop_buffer`·`write_clipboard_files`) 신설, `copy_item`·`paste_last` FILE 분기 + 부분 복원 | HDROP 레이아웃 단위 테스트, 전 스위트 통과 |
| DB 읽기·쓰기 실패 시 조용한 읽기 전용 전환 | `db_readonly` 플래그 + 셸 경고·캡처 중단 | 코드 교차 검증, 전 스위트 통과 |
| 보관함 비밀 30초 삭제 실패·종료 미처리 | 잠금 재시도 + `armed_clipboard` + 종료 시 정리 | 코드 교차 검증, 전 스위트 통과 |
| WAL 상태 파일 복사 백업 | 체크포인트 + 사이드카 복사 | 코드 교차 검증, 가져오기 테스트 통과 |
| 보관함 `unwrap`·Fernet `expect` 패닉 | `AppError` 반환으로 교체 | 독성 뮤텍스 회귀 테스트, clippy 통과 |
| 리스너가 메시지 펌프 차단 | 워커 스레드 분리·버스트 합침 | 코드 교차 검증, 전 스위트 통과 |
| 단일 슬롯 내부 가드 | 8건 링버퍼로 교체 | 연속 쓰기 테스트 3건 통과 |
| DB 경로 죽은 분기·침묵 폴백 | 분기 삭제·선택 로그 | `test_paths_resolution` 통과 |
| `max_history` 축소 미적용 | 부팅 정리 + `set_setting` 연동 | 상한 회귀 테스트 통과 |
| 내보내기 10,000건 잘림 | JSON·CSV·Markdown 모두 무제한 조회 | 10,500건 내보내기 테스트 통과 |

신규 테스트 6건(`internal_guard` 3, 보관함 독성 1, `audit_regression_tests` 2). `cargo fmt --check`·`cargo clippy -- -D warnings`·`cargo test`(109건) 모두 통과.
실클립보드 붙여넣기·30초 타이머·연속 복사·백업 복원은 격리 Windows 수동 확인 대상이다.

3차 sweep(삭제 여파 검증 겸 추가 감사)에서 2건을 더 고쳤다. 가져오기 비표준 시각은
앱 표준 형식·RFC 3339(로컬 wall-clock)·날짜만(자정) 순으로 정규화하고 나머지는 가져오기
시각으로 찍으며, LIKE 폴백은 `%`·`_`·`\`를 이스케이프한다. 회귀 테스트 2건 추가,
`cargo fmt --check`·`cargo clippy -- -D warnings`·`cargo test`(111건) 모두 통과.

## 10. 레거시 에디션 종료 및 저장소 정리

Python/PyQt6 클래식 에디션은 v11.0.1을 마지막으로 종료됐다. `legacy/` 215개 추적 파일,
`pyrightconfig.json`·`ruff.toml`·`package-smoke.yml`, Tauri 시절 산출물(`node_modules/`, `dist/`,
`build/`, 빈 `src-tauri/`)을 제거하고, 레거시 CI·릴리즈 잡을 삭제했다.
네이티브 릴리즈 서명에 필요한 매니페스트 생성기만 `tools/build_update_manifest.py`로
독립시켜 이전 서명과 바이트 동일함을 검증했다. `updates/latest.json`은 v11.0.1에서 동결된다.

## 11. 2026-12-26 3차 감사 수정 기록

루트 `PROJECT_AUDIT.md`(3차 감사, 10건)의 코드 수정 사항을 요약한다. §§1-7은 Tauri 시절 역사 기록으로 유지되며, 아래는 GPUI 현행 구조 기준이다.

| 감사 지적 | 수정 내용 | 검증 |
|---|---|---|
| 신규 DB 스키마 분기 | `init_schema`·`migrate_schema`에 UNIQUE 1종+성능 인덱스 5종 추가(관대한 적용), `update_snippet`·컬렉션 중복 앱 검사, 가져오기 스니펫 충돌 스킵 | 빈 DB 회귀 테스트 4건 통과 |
| 보관함 연속 공개 경합 | `ArmedClipboard` 세대 번호 + 스레드 세대 확인·`until` 실효 검사, 종료 잠금 경고 | 세대 격리 단위 테스트 2건 통과 |
| 이미지 상한 미구현 | `enforce_image_limit`(최신 20개·고정 제외·`max_images` 설정)을 캡처·부팅·설정 변경 경로에 연결 | 이미지 상한 회귀 테스트 통과 |
| 1MiB 초과 침묵 | `AppEvent::CaptureSkipped` 신설·셸 알림 연결 | 방출 단위 테스트 통과 |
| 최근 붙여넣기 IMAGE 제외 | `latest_paste_candidate` 포함 + `paste_last` DIB 분기 | 후보 조회 회귀 테스트 통과 |
| 일괄 삭제 공백 | `soft_delete_all` 신설, 휴지통 다중 선택·선택 복원/삭제·모두 비우기, 메뉴 "전체 기록 삭제…" | 일괄 이동 회귀 테스트 통과 |
| 유휴 자동잠금 화면 미반영 | 보관함 다이얼로그 30초 폴링·만료 시 `relock` | 컴파일·기존 스위트 통과(뷰 하네스 없음) |
| 결과 파일 선삭제 | 파싱 성공 후에만 삭제 | 손상 파일 보존 회귀 테스트 통과 |
| 가져오기 스킵 미표시 | `(history, snippets, skipped)` 3-튜플 + 토스트 분해 표시 | 충돌 스킵 회귀 테스트 통과 |

## 12. 2026-12-26 5차 감사(2차 수정 라운드) 수정 기록

루트 `PROJECT_AUDIT.md`(5차 감사, 4차 6건 + 신규 3건)의 코드 수정 사항을 요약한다. §§1-7은 Tauri 시절 역사 기록으로 유지되며, 아래는 GPUI 현행 구조 기준이다.

| 감사 지적 | 수정 내용 | 검증 |
|---|---|---|
| `max_images` 설정 미적용 | `set_setting`에서 `max_images` 변경 시 `enforce_image_limit` 호출 | 설정 즉시 강제 회귀 테스트 통과 |
| 보관함 감시 중복·지연 | 세대 번호 단일 감시 + 5초 폴링·잠금 후 종료 | 컴파일·기존 스위트 통과(뷰 하네스 없음) |
| 손상 결과 침묵 | `update_notice_for` 매핑 + 셸 1회 알림 | 매핑 회귀 테스트 통과 |
| 가져오기 크기 무제한 | `MAX_IMPORT_BYTES`(100MB) + 코어 진입점 2곳 검사 | 경계·초과 거부 회귀 테스트 통과 |
| 컬렉션 UNIQUE 미소급 | `ensure_parity_indexes`에 `idx_collections_name_unique` 추가 | 신규·마이그레이션 DB 회귀 테스트 통과 |
| 전역 붙여넣기 침묵 | `paste_last_failure_notice` + 셸 알림 연결 | 문구 매핑 단위 테스트 통과 |
| 가져오기 사전 차단 없음 | `import_file`에서 `metadata` 사전 검사 후 읽기 | 100MB 초과 실파일 거부 테스트 통과 |
| 손상 결과 반복 알림 | 첫 알림 후 `.corrupt` 격리 | 격리 회귀 테스트 통과 |
| 만료 없는 휴지통 잔류 | purge 시 `deleted_at + 7일` 백필 | 백필 회귀 테스트 통과 |

## 13. 2026-12-30 6차 감사 수정 기록

루트 `PROJECT_AUDIT.md`(6차 감사, 신규 5건)의 코드 수정 사항을 요약한다. §§1-7은 Tauri 시절 역사 기록으로 유지되며, 아래는 GPUI 현행 구조 기준이다.

| 감사 지적 | 수정 내용 | 검증 |
|---|---|---|
| DB 초기화 실패 시 `expect` 패닉 | 안내 메시지+종료 코드 1로 종료, 읽기 전용 폴백 유지 | 실패 경로 회귀 테스트 통과 |
| 보관함 비밀번호 바이트/문자 검사 불일치 | 코어 두 검사를 문자 기준(`chars().count()`)으로 통일 | 한글 경계 회귀 테스트 통과 |
| 내보내기 상한 없음 | `MAX_EXPORT_BYTES`(100MB) + SQL 추정치 사전 거부·완성 길이 2차 검증(JSON·CSV·Markdown 공통) | 추정치 하한 회귀 테스트 통과 |
| DB 경로 작업디렉터리 의존 | 인접 DB 경고 로그+정식 위치 안내, 쓰기 불가 CWD 에러 로그, 부팅 시 인접 사용 토스트 1회 | 경로 해석 회귀 테스트 통과 |
| 비밀번호 변경-추가 동시성 | `VaultManager` 변경 뮤텍스로 변경 전체 구간과 읽기·쓰기 상호 배제 | 동시 변경·추가 회귀 테스트 통과 |
| 깨진 복사 규칙 침묵 | 무효 패턴 경고 로그 후 스킵 | 스킵 회귀 테스트 통과 |
| `soft_delete_all` 휴지통 무제한 | 5000행 안전밸브 상한(7일 purge는 유지) | 상한 회귀 테스트 통과 |
| 팔레트 수정 정렬 정책 미기록 | "제자리 수정" 주석+타임스탬프 보존 고정 | 위치 유지 회귀 테스트 통과 |
| 식별 불가 휴지통 행 | 삭제 대신 진단 카운트 로그 | 기존 purge 테스트 통과 |

신규·수정 테스트 9건(보관함 문자 1·동시성 1, DB 실패 1, 경로 2, 내보내기 상한 1, 복사 규칙 1, 휴지통 상한 1, 제자리 수정 1). `cargo fmt --check`·`cargo clippy --all-targets --locked -- -D warnings`·`cargo test -p smartclipboard-core --locked`(127건 통과·1건 무시) 모두 통과.
