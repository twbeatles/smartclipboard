# SmartClipboard Pro — 기능·런타임 안정성 감사 보고서

- 감사 기준일: 2026-12-30 (UTC), 6차 감사(신규).
- 감사 범위: `crates/core` + `crates/desktop` (Rust + GPUI 네이티브 에디션, v11.0.2). `legacy/`는 git 추적 대상이 아니므로 결함 판정에 사용하지 않았다.
- 작업 제약: 제품 코드를 수정하지 않고 보고서만 작성했다. 운영 DB(`clipboard_history_v6.db` 계열)를 열거나 쓰지 않았고, 감사용 영구 파일을 남기지 않았다(테스트가 만든 임시 파일은 테스트가 정리한다).
- 표기: 심각도(Critical/High/Medium/Low)는 실제 영향 기준, 수정 우선순위는 별도 기재. 신뢰도는 Confirmed(구체적 실행 경로·코드·테스트로 확인) / Likely(코드 근거 강함, 실행 재현에 제약)로만 분류하고 가설은 §5에 분리했다.
- 직전 보고서(`PROJECT_AUDIT.md` 5차, 2026-12-26)의 [ISSUE-001]–[ISSUE-009] 수정이 작업 트리에 그대로 유지됨을 코드로 재확인했다(§3). 본 6차 감사의 신규 이슈 번호는 [ISSUE-010]부터 시작한다.
- 6차 후속(2026-12-30): [ISSUE-010]–[ISSUE-014]를 모두 수정하고 회귀 테스트로 검증했다. §5의 복사 규칙 경고·휴지통 상한·타임스탬프 정책 고정·무기한 행 진단 로그, §6의 문서 불일치도 함께 반영했다. 아래 Findings의 원문은 조치 전 기록으로 유지하고, 각 이슈 제목 아래에 조치 상태를 표기했다.

## 1. Executive Summary

전체 상태는 동작하는 제품이다. 직전 9건의 수정은 모두 코드에 남아 있고, 이번에 실행한 `cargo test -p smartclipboard-core --locked` 전체와 `cargo fmt --all -- --check`가 통과했다(실클립보드 1건 제외·무시, 총 118건 중 117 통과·1 무시).

6차 감사에서 새로 확인한 실제 문제는 5건이며 모두 Low다. Critical/High은 없다. 데이터 유실·대규모 장애로 단정할 근거도 찾지 못했다.

- [ISSUE-011] 보관함 비밀번호 길이 검사가 코어에서는 바이트(`len()`), UI·문서에서는 문자(`chars().count()`, "8자 이상") 기준이다. 한글 등 멀티바이트 비밀번호는 코어 기준을 쉽게 통과한다. UI가 막아주므로 대화상자 경로의 당장 뚫림은 아니나, 공개 코어 API 계약의 보안 하드닝 공백이다.
- [ISSUE-010] DB 초기화 실패(RW·RO 모두 실패) 시 `main()`의 `expect`가 패닉으로 프로세스를 끝낸다. 사용자에게 안내가 없고 종료 코드·로그 외 수단이 없다.
- [ISSUE-012] 내보내기는 크기 상한이 없고 전수 조회+건별 상세 조회(N+1)+단일 문자열 조립이라, 큰 DB에서 메모리 스파이크·장시간 DB 점유가 난다. 가져오기(100MB 사전 차단)와 비대칭이다.
- [ISSUE-013] DB 경로의 작업디렉터리(CWD) 의존(인접 DB 우선 사용)과 `LOCALAPPDATA` 부재 시 `"."` 폴백이 DB 분기·쓰기 실패로 이어질 수 있다.
- [ISSUE-014] 보관함 비밀번호 변경의 복호화 스냅숏→재암호화 쓰기 사이에 낀 동시 `add_secret`은 구 키로 암호화된 채 남는다(Likely, UI `busy`가 같은 대화상자 내 동시 실행을 막아 현실 노출은 좁다).

가장 먼저 고칠 문제는 [ISSUE-011], [ISSUE-010], [ISSUE-012]이다(§9).

## 2. Project Understanding

목적은 Windows에서 복사한 모든 것을 자동 저장하고 다시 찾아 쓰는 것이다. 두 사용 장면이 비중이 같다. 작업 중 붙여넣기(미니 창 `Alt+V`, 최근 항목 `Ctrl+Shift+Z`)와 보관·정리(메인 창의 검색·컬렉션·메모·북마크·고정)다.

구조는 단순하다. [core](crates/core/src/lib.rs)가 UI 독립 로직(DB, 클립보드 파이프라인, 붙여넣기, 보관함, 가져오기·내보내기, 업데이터, 경로, 서비스)을 제공하고, [desktop](crates/desktop/src/main.rs)이 GPUI 셸(단축키·트레이·창), 메인·미니·휴지통·변환·보관함 뷰, 백그라운드 작업(`jobs`), 순차 저장(`Saver`)을 담당한다. UI 간 공유 로직은 [services/](crates/core/src/services/mod.rs)에 있고 백그라운드 변화는 `AppEvent`로 전달된다. 복사(텍스트·이미지)는 [paste::copy_item](crates/core/src/paste/mod.rs)을 통한다.

실행 흐름은 [main.rs](crates/desktop/src/main.rs)에서 시작한다. 단일 인스턴스를 확보하고 DB 경로를 해석한 뒤 [open_app_state](crates/core/src/services/state.rs)로 DB를 열고 GPUI 앱을 부팅한다. 읽기 전용 폴백 시에는 캡처를 시작하지 않고 알림을 남긴다([shell/](crates/desktop/src/shell/mod.rs)). 클립보드 캡처는 메시지 전용 창(`WM_CLIPBOARDUPDATE`) 리스너가 이벤트를 합치고, 워커 스레드가 [ClipboardPipeline::process_event](crates/core/src/clipboard/pipeline.rs)를 돌려 FILE → 이미지 → 텍스트 순으로 읽어 DB에 저장한다. 내부 쓰기(복사·팔레트·보관함 공개·최근 붙여넣기)는 공유 [InternalWriteGuard](crates/core/src/clipboard/internal_guard.rs)에 표시한 뒤 기록하므로 파이프라인이 자신의 메아리를 건너뛴다.

저장 방식은 단일 `Mutex<Connection>` SQLite(`clipboard_history_v6.db`, WAL, FTS5)이며 대부분 접근이 `with_conn`을 통한다. 쓰기 단위는 `with_write`(`BEGIN IMMEDIATE`/`COMMIT`, 실패 시 롤백)다. 보안 보관함은 PBKDF2-HMAC-SHA256 480,000회 + Fernet(AES-128-CBC, OS CSPRNG IV)이며 마스터 비밀번호 변경은 단일 트랜잭션으로 재암호화한다. 가져오기 전 파일 복사 백업(WAL 체크포인트 후 사이드카 포함), 휴지통 7일 만료, `max_history`(기본 500, 고정 제외)와 `max_images`(기본 20, 고정 제외) 상한이 retention을 이룬다.

외부 의존성은 링크 제목 가져오기(ureq HTTPS, SSRF 프리플라이트)와 서명 업데이트 피드(Ed25519 + SHA-256)뿐이며, 나머지는 로컬 동작이다. OS 호환성은 Windows 10/11 전용이고 Win32 API를 직접 호출한다.

## 3. Audit Coverage & Limitations

확인한 모듈은 엔트리포인트·단일 인스턴스·상태·DB 연결·스키마·마이그레이션·히스토리 읽기/쓰기·검색(FTS5+LIKE 폴백)·파일 경로·클립보드 읽기/쓰기·파이프라인·내부 가드·붙여넣기·서비스(팔레트·보관함 공개·세대 격리·제목 가져오기)·보관함 매니저·Fernet·가져오기·내보내기·제목 가져오기(SSRF·캐시)·업데이터(매니페스트·플로우·스테이징·적용·헬퍼)·경로·CLI·셸·작업·세이버·미니·메인·휴지통·변환·보관함 뷰이다.

분석 도구는 CodeGraph MCP(`codegraph_explore`)를 우선 사용해 진입점·호출 경로·blast radius를 파악했고, 반환된 소스를 이미 읽은 것으로 취급한 뒤 핵심 파일은 직접 전문을 읽어 교차 검증했다(CodeGraph를 쓸 수 없는 영역은 `search`·`read_file`로 보완했다). 직전 9건 수정 유지 여부도 문자열·본문 수준으로 재확인했다(`set_setting`의 이중 상한 강제, 휴지통 만료 백필, 컬렉션 UNIQUE 인덱스, `paste_last_failure_notice` 분기, 업데이트 결과 격리, 가져오기 사전 차단).

수행한 테스트는 `cargo test -p smartclipboard-core --locked` 전체다. 결과는 전부 통과다: lib 유닛 16, `audit_regression` 4, `benchmark` 1, `catalog_and_palette` 3, `clipboard_pipeline` 4, `db_read_parity` 5, `db_write_parity` 13, `fetch_title` 12, `file_image` 2 통과·1 무시(실클립보드), `import_export` 8, `recovery_stability` 15, `updater` 21, `vault_interop` 5, `vault_lifecycle` 8, 독테스트 0. `cargo fmt --all -- --check`도 통과했다(exit 0).

미확인 영역은 실제 Windows 클립보드·단축키·트레이·붙여넣기 동작, 네트워크(제목 가져오기·업데이트 피드) 실측, 대용량 DB·장시간 상주·멀티스레드 경합 재현, 구버전 DB 실물 마이그레이션, 백업 복원 실측, `cargo audit` 의존성 감사, 데스크톱(GPUI) 테스트 스위트 전체 실행이다. 운영 DB는 열거나 수정하지 않았다. `cargo clippy --all-targets -- -D warnings` 전체 게이트는 이번 세션에서 실행하지 못했다.

## 4. Findings

5차까지의 [ISSUE-001]–[ISSUE-009]는 모두 반영된 채 유지되고 있음을 코드로 재확인했다. 아래는 이번 라운드 신규 5건이다(이미 고친 과거 9건을 다시 열지 않는다).

### [ISSUE-010] DB 초기화에 실패하면 `expect` 패닉으로 조용히 죽는다 (수정 완료)

- 상태: `main.rs`의 `expect`를 제거하고 실패 사유·DB 경로·조치(`--data-dir`)를 `eprintln`으로 안내한 뒤 종료 코드 1로 끝낸다. `open_app_state` 실패 경로 회귀 테스트를 추가했다.
- 위치: [main.rs:50](crates/desktop/src/main.rs) (`services::open_app_state(&db_path).expect(...)`)
- 심각도 및 우선순위: Low / 수정 우선순위 2위
- 신뢰도: Confirmed
- 문제 및 발생 조건: `open_app_state`는 RW 열기 실패 시 RO 폴백을 시도하고, RO마저 실패하면 `Err`를 낸다([state.rs:15-25](crates/core/src/services/state.rs)). `main`은 그 `Err`에 `expect`를 걸어 패닉한다. 손상·권한·잠금 DB, 존재하지 않는 경로+RO 폴백 불가 조합에서 부팅 즉시 크래시가 난다.
- 실제 영향: 사용자에게 사유·복구 안내(DB 경로, 백업 위치, 읽기 전용 여부)가 전달되지 않는다. 종료 코드·로그 외에는 남지 않으므로 일반 사용자가 자가 진단하기 어렵다. 데이터 파괴 자체는 없다.
- 코드·테스트 근거: `main` 48행 본문과 `open_app_state`의 이중 시도 구조를 직접 확인했다. DB 실패 경로의 데스크톱 회귀 테스트는 없다.
- 반증 검토 및 보호 장치: 평시에는 RW 열기가 성공하므로 발동하지 않는다. RO 폴백이 먼저 타진되므로 읽기 전용 상황 자체는 별도 처리된다. 패닉은 중복 실행·오염 실행을 막는다는 점에서는 안전 쪽이다.
- 호출 관계 및 영향 범위: 부팅 진입점 1곳. 뒤의 GPUI 초기화·셸·캡처 전체가 이 한 줄 뒤에 있다.
- 권장 수정 방향: `expect`를 제거하고 실패 시 `eprintln`+0이 아닌 종료 코드로 끝내거나, GPUI 부팅 전 최소 네이티브 메시지 박스로 DB 경로와 조치(권한·백업 확인)를 안내한다. RO 폴백 성공 시의 "읽기 전용" 토스트 정책은 그대로 둔다.
- 회귀 테스트: 존재하지 않는 DB 경로+쓰기 불가 디렉터리 입력 시 패닉이 아니라 정해진 종료 코드·메시지로 끝나는지, RO 폴백 성공 시 정상 부팅 분기를 타는지 확인한다(프로세스 수준 테스트, 실클립보드 불필요).

### [ISSUE-011] 보관함 비밀번호 길이 검사가 코어(바이트)와 UI·문서(문자)로 갈린다 (수정 완료)

- 상태: 코어 `set_master_password`·`change_master_password`를 문자 기준(`chars().count() < 8`)으로 통일했다. 한글 경계 회귀 테스트를 추가했다.
- 위치: [password.rs:21](crates/core/src/vault/manager/password.rs) (`set_master_password`), [password.rs:128](crates/core/src/vault/manager/password.rs) (`change_master_password`), [auth.rs:6](crates/desktop/src/vault/auth.rs) (`unlock`), [auth.rs:98](crates/desktop/src/vault/auth.rs) (`change_password`)
- 심각도 및 우선순위: Low / 수정 우선순위 1위
- 신뢰도: Confirmed
- 문제 및 발생 조건: 코어는 `password.len() < 8`(바이트)로 검사하고, 데스크톱은 `chars().count() < 8`(문자)로 검사한다. 문서는 "8자 이상"을 약속한다([README.md:71-73](README.md)). 한글 4자(약 12바이트)는 코어 기준을 통과하지만 문서·UI 정책(8자)에는 한참 못 미친다. 반대로 한글 3자(약 9바이트)는 코어는 통과, UI는 차단이라 계층 간 판정이 엇갈린다.
- 실제 영향: 대화상자 경로는 UI가 8자를 강제하므로 당장 뚫림은 아니다. 그러나 `set_master_password`·`change_master_password`는 공개 코어 API라서, 다른 호출자·향후 UI·테스트가 코어만 믿으면 짧은(문자 기준) 마스터 비밀번호가 설정된다. PBKDF2 반복 횟수 자체는 그대로라 원격 착취 가능성은 아니고 보안 하드닝 공백이다.
- 코드·테스트 근거: 네 검사 지점의 본문을 직접 대조했다. 기존 `vault_lifecycle_tests`의 짧은 비밀번호 거부 테스트는 ASCII 기준이라 이 갈림을 다루지 않는다.
- 반증 검토 및 보호 장치: 실제 사용자는 UI를 거치므로 8자 정책이 지켜진다. 키 유도(PBKDF2 480,000회)·솔트 CSPRNG·검증 토큰 구조는 별개로 정상이다.
- 호출 관계 및 영향 범위: 보관함 최초 설정·비밀번호 변경 2곳. `unlock` 자체가 아니라 설정·변경 정책에만 닿는다.
- 권장 수정 방향: 코어 두 검사를 `password.chars().count() < 8`(문서·UI와 같은 문자 기준)로 통일한다. 바이트 기준을 남길 이유가 없다.
- 회귀 테스트: 한글 4자 입력 시 `set_master_password`·`change_master_password`가 모두 거부되는지, ASCII 8자·한글 8자는 통과하는지, UI와 코어의 판정이 일치하는지 확인한다.

### [ISSUE-012] 내보내기에 상한·스트리밍이 없어 큰 DB에서 메모리가 부푼다 (수정 완료)

- 상태: 가져오기와 같은 100MB 상한(`MAX_EXPORT_BYTES`)을 두고 SQL 추정치로 블롭 적재 전 거부, 완성 텍스트 길이로 2차 검증한다(JSON·CSV·Markdown 공통). 추정치≥실제 출력 회귀 테스트를 추가했다.
- 위치: [export_json.rs:10-53](crates/core/src/import_export/export_json.rs) (`export_to_json`), [history_reader.rs:51-86](crates/core/src/database/history_reader.rs) (`list_history_all`), [actions.rs:165-201](crates/desktop/src/main_window/actions.rs) (`export`)
- 심각도 및 우선순위: Low / 수정 우선순위 3위
- 신뢰도: Confirmed
- 문제 및 발생 조건: 내보내기는 전체 목록을 가져온 뒤 건마다 상세 조회(N+1)를 돌리고 단일 `String`으로 직렬화한다. 가져오기에는 100MB 사전 차단([ISSUE-004]/[ISSUE-007] 수정)이 있으나 내보내기에는 파일·메모리 상한, 청크·스트리밍이 없다. `max_history` 500 × 캡처 1MiB 상한 조합의 최악치는 수백 MB 문자열이 될 수 있다.
- 실제 영향: 로컬 사용자 조작이라 자해 범위를 넘지 않으나, 큰 DB에서 내보내기 중 메모리 스파이크·장시간 DB 점유·UI 대기(백그라운드 executor지만 DB는 단일 `Mutex`)가 생긴다. 트랜잭션 파괴는 아니다.
- 코드·테스트 근거: `list_history_all` 무제한 조회, 건별 `get_history_detail` 루프, `to_string_pretty` 단일 조립을 직접 확인했다. 내보내기 테스트는 중소 규모만 다룬다. OOM 재현은 수행하지 않았으나 상한 부재 자체는 코드로 확정이라 Confirmed로 둔다.
- 반증 검토 및 보호 장치: 이미지 상한 20건이 BLOB 폭주를 묶고, 평시 DB는 수 MB라 발동하지 않는다. 실패해도 DB 쓰기가 아니라 파일 쓰기라 DB는 안전하다.
- 호출 관계 및 영향 범위: JSON·CSV·Markdown 내보내기 3곳(셋 다 전수 조회를 쓴다).
- 권장 수정 방향: 쉬운 쪽은 내보내기에도 합리적 상한(예: 가져오기와 같은 100MB 추정 시 거부+토스트)을 두는 것이다. 어려운 쪽은 파일 스트리밍 직렬화다. 둘 중 하나만 해도 비대칭은 해소된다.
- 회귀 테스트: 상한 초과 추정 DB 입력 시 내보내기가 거부되고 DB·파일이 변하지 않는지, 경계 크기 DB는 정상 내보내지는지 확인한다.

### [ISSUE-013] DB 경로가 작업디렉터리에 의존해 DB가 갈라질 수 있다 (수정 완료)

- 상태: 인접 DB 선택을 경고 로그로 격상하고 정식 위치·`--data-dir` 안내를 붙였으며, `LOCALAPPDATA` 부재 시 쓰기 가능 probing 후 불가하면 에러 로그를 남긴다. 부팅 시 인접 DB 사용 토스트를 1회 띄우고, 경로 해석 회귀 테스트를 추가했다.
- 위치: [paths/mod.rs:43-66](crates/core/src/paths/mod.rs) (`resolve_db_path`), [paths/mod.rs:15-41](crates/core/src/paths/mod.rs) (`resolve_app_data_dir`)
- 심각도 및 우선순위: Low / 수정 우선순위 4위
- 신뢰도: Confirmed
- 문제 및 발생 조건: 정식 위치에 DB가 없을 때 인접 `clipboard_history_v6.db`(상대 경로, 즉 CWD 기준)를 우선 사용한다. GUI 앱의 CWD는 바로가기·업데이터·헬퍼 실행 맥락에 따라 달라질 수 있어, 같은 PC에서도 실행 경로에 따라 다른 DB가 열려 기록이 "사라진 것처럼" 보인다. `LOCALAPPDATA`가 없으면 `"."` 폴백을 쓰는데, 그곳이 쓰기 불가(예: Program Files)면 RW 열기 실패→RO 실패→[ISSUE-010] 패닉으로 이어진다.
- 실제 영향: 데이터 파괴는 아니나 사용자 체감은 "기록 소실"이다. 복구는 파일 합치기·옮기기라 번거롭다. 발동 조건이 환경 의존이라 평시에는 잠복한다.
- 코드·테스트 근거: `canonical`→`adjacent`→`canonical 생성` 분기와 `"."` 폴백 본문을 직접 확인했다. 경로 해석 단위 테스트는 없다.
- 반증 검토 및 보호 장치: 정식 위치에 DB가 있으면 항상 그것을 쓰므로, 한 번 정착한 설치는 안정적이다. 어느 경로를 택했는지 로그(`tracing::info!`)가 남는다.
- 호출 관계 및 영향 범위: 부팅 DB 경로 1곳. 업데이터·CLI·테스트의 `--data-dir`·`SMARTCLIPBOARD_DB_PATH` 오버라이드와 얽힌다.
- 권장 수정 방향: 인접 DB를 쓸 때 1회성 안내(로그+토스트 "이동식 DB를 사용 중")를 남기거나, 정식 위치로 1회 마이그레이션(복사 후 인접 파일 유지)을 제안한다. `"."` 폴백은 쓰기 가능 검사를 먼저 하고 불가하면 [ISSUE-010] 수정과 함께 안내 종료한다.
- 회귀 테스트: 정식·인접 DB가 둘 다 있을 때 정식을 쓰는지, 인접만 있을 때 인접을 쓰고 안내가 남는지, 쓰기 불가 CWD에서 정해진 종료·메시지로 끝나는지 확인한다.

### [ISSUE-014] 비밀번호 변경 스냅숏과 쓰기 사이 동시 추가는 구 키로 남는다 (수정 완료)

- 상태: `VaultManager`에 변경 뮤텍스(`rotation`)를 두고 비밀번호 변경 전체 구간과 보관함 읽기·쓰기(`add`·`get`·`delete`)를 상호 배제한다. 동시 변경·추가 회귀 테스트를 추가했다.
- 위치: [password.rs:128-233](crates/core/src/vault/manager/password.rs) (`change_master_password`)
- 심각도 및 우선순위: Low / 수정 우선순위 5위
- 신뢰도: Likely
- 문제 및 발생 조건: 변경은 (1) 전수 복호화 스냅숏(`with_conn` 1회, 해제), (2) 새 솔트·키 생성, (3) 재암호화 일괄 쓰기(`with_conn` 1회, 수동 `BEGIN IMMEDIATE`/`COMMIT`) 순이다. (1)과 (3) 사이에 `Mutex`가 풀리므로, 그 틈에 `add_secret`이 들어오면 새 행은 구 키로 암호화된 채로 남고, 이어지는 솔트 교체 뒤에는 새 키로 복호화되지 않는다.
- 실제 영향: 해당 행 1건의 복호화 실패(데이터 접근 불가). 트랜잭션 자체는 롤백되나, 끼어든 행은 트랜잭션 범위에 없어 보호받지 못한다. UI에서는 `busy` 플래그가 같은 대화상자 내 동시 실행을 막아([auth.rs:15](crates/desktop/src/vault/auth.rs), [items.rs:34](crates/desktop/src/vault/items.rs), [auth.rs:114](crates/desktop/src/vault/auth.rs)) 현실 노출은 좁다. 코어 API를 직접 두 스레드에서 두드리면 재현 가능한 구조라 Likely로 둔다.
- 코드·테스트 근거: 스냅숏 조회와 쓰기 트랜잭션이 서로 다른 `with_conn` 호출임을 직접 확인했다. 기존 변경 테스트는 단일 스레드·정상·손상 행만 다룬다. 동시성 재현은 수행하지 않았다.
- 반증 검토 및 보호 장치: UI `busy`가 추가·삭제·변경을 같은 화면에서 직렬화하므로 실사용 충돌은 사실상 닫혀 있다. 손상 행이 있으면 변경 전체가 실패하도록(버림 대신 실패) 되어 있어 무결성 방향은 맞다.
- 호출 관계 및 영향 범위: 보관함 설정·변경·추가 경로. `secure_vault` 전수에 닿는다.
- 권장 수정 방향: 쉬운 쪽은 코어에 변경 중 가드(예: `VaultManager` 내 변경 뮤텍스·세대 토큰으로 `add_secret`/`delete_secret`과 상호 배제)를 두는 것이다. 어려운 쪽은 스냅숏→쓰기를 한 `with_write` 트랜잭션으로 합치는 것이다(복호화 실패 시 롤백 포함).
- 회귀 테스트: 변경 트랜잭션 중간에 `add_secret`을 끼워 넣는 동시성 테스트에서, 새 행이 새 키로 읽히거나 변경이 거부되는지(둘 중 하나로 고정) 확인한다.

## 5. Potential Functional Gaps

확인된 공백(코드상 근거 있음, 별도 재현 불필요):

- 복사 규칙의 잘못된 정규식은 경고를 남기고 건너뛴다([copy_rules.rs:21-34](crates/core/src/clipboard/copy_rules.rs)). 규칙 관리 UI가 없어 레거시에서 넘어온 깨진 규칙은 사용자가 알기 어렵다. 데이터 파괴는 없으나 자동화 "무응답"의 원인 추적이 어렵다. 6차 후속에서 `tracing::warn` 진단 로그를 추가했다.
- `soft_delete_all`은 휴지통 상한과 함께 옮긴다([trash.rs:97-114](crates/core/src/database/history_writer/trash.rs), 상한 5000). 7일 purge가 1차 bound, 상한이 pathological 반복의 안전밸브다. 6차 후속에서 상한을 추가했다.
- FTS 결과가 0건이면 LIKE로 한 번 더 조회한다([search_reader.rs:131-138](crates/core/src/database/search_reader.rs)). 정확성은 같으나 매칭 없는 검색마다 쿼리가 2배다. 경미한 비효율이며 영향은 미미하다. 폴백 자체가 보호 장치이므로 유지한다.
- `deleted_at`마저 없는 휴지통 행은 여전히 영원히 남는다. 구버전 결손의 극단 케이스라 규모는 작다. 근거 없이 지우는 대신 진단 카운트 로그만 남긴다(6차 후속, [trash.rs](crates/core/src/database/history_writer/trash.rs) `purge_expired_trash`).
- 팔레트 `replace` 효과는 타임스탬프를 올리지 않는다([items.rs:199-222](crates/core/src/database/history_writer/items.rs), 호출 [palette.rs:28-31](crates/core/src/services/palette.rs)). `add_item` 중복 병합은 타임스탬프를 갱신하므로 두 "같은 내용 갱신" 경로의 정렬 동작이 다르다. 문서가 "같은 항목에 반영"을 약속하므로 결함으로 단정하지 않고 공백으로 둔다. 6차 후속에서 "제자리 수정" 정책을 주석과 회귀 테스트로 고정했다.

가능성 높은 공백(코드 근거 있음, 발동 조건이 좁음):

- `TitleFetcher`의 DNS 재바인딩(검사 시점과 사용 시점 사이 변경) 잔류 위험은 코드 주석이 인정한다([ssrf.rs:113-115](crates/core/src/clipboard/fetch_title/ssrf.rs)). `ureq` 오류는 값으로 반환되므로 관측된 사례는 없고, 재현 수단이 없어 가설로 둔다.
- `InternalWriteGuard`는 같은 내용을 3초 안에 다시 복사하면 내부 메아리로 오인해 건너뛸 수 있다(TTL 3초·용량 8개의 의도된 트레이드오프, [internal_guard.rs:5-9](crates/core/src/clipboard/internal_guard.rs)). 재현은 실클립보드가 필요해 가설로 둔다.

검증 필요 가설(결함으로 분류하지 않음):

- 장시간 상주 시 제목 가져오기 inflight 맵·`Saver` 큐·이미지 BLOB 증가가 UI에 미치는 영향은 이번 감사에서 재현하지 못했다.
- 비밀번호 변경과 보관함 공개-종료 경합의 전수 조합, 대용량 가져오기 중 캡처 지연 체감치는 실측이 필요하다.

## 6. Documentation Mismatches

- [README.md:23-33](README.md) 성능 수치(메모리·`Alt+V` 지연)는 측정 조건과 일자(2026-12-24, v11 전환 시 실측)가 명시되어 있다. 수치 자체를 허위로 보지 않으며, 이번 수정 이후 재측정 시점 표기만 권장한다.
- [README.md:68-73](README.md) 보관함 "8자 이상" 약속은 UI와 일치하며, 6차 후속에서 코어도 문자 기준으로 통일했다([ISSUE-011]). 코드·문서가 일치한다.
- [README.md:110-114](README.md) 휴지통 "다중 선택 일괄 처리", "전체 기록 삭제 시 고정 제외"는 이번 트리에서 구현과 일치한다. 문구 유지가 맞다.
- [NATIVE_PARITY_MATRIX.md](docs/NATIVE_PARITY_MATRIX.md) §§1-7은 Tauri 시절 역사 기록이며, 상단 안내와 감사 기록이 현행 기준을 가리킨다. 구조상 맞으나, 처음 보는 기여자가 §§1-7을 현행으로 오해할 여지가 남는다. "역사 기록, 판단 근거로 쓰지 말 것" 문구 유지를 권장한다.
- [PRODUCT.md:9](PRODUCT.md)의 플랫폼 `web` 표기는 주석과 본문에서 Windows 네이티브임을 해명하고 있다. 스키마 사유 주석이 있으므로 유지가 맞다.
- [AGENTS.md](AGENTS.md)의 `PROJECT_AUDIT.md` 시점 문구는 본 보고서(2026-12-30 6차 감사)로 갱신했다.
- `legacy/`는 git 추적 파일이 0개라 "제거됐다"는 문서는 추적 기준으로는 맞다. 다만 작업 트리 디스크에는 구 Python 잔재가 있어, 새로 합류한 기여자가 혼동할 수 있다. 추적 제외 상태 주석 한 줄 유지를 권장한다.

## 7. Recommended Fix Plan

6차 후속 조치 상태: 아래 [ISSUE-010]–[ISSUE-014]는 모두 반영됐다. 남은 후순위 작업만 둔다.

즉시 수정(반영됨):

- [ISSUE-011] 코어 두 검사를 문자 기준으로 통일한다.
- [ISSUE-010] `expect`를 안내 종료로 바꾼다. [ISSUE-013]의 쓰기 불가 분기와 메시지를 공유한다.
- [ISSUE-013] 인접 DB 사용 시 경고 로그+토스트 안내, `"."` 폴백 쓰기 probing.
- [ISSUE-012] 내보내기에 추정 상한(추정 거부+완성 길이 검증, 가져오기와 같은 100MB).
- [ISSUE-014] 보관함 변경 뮤텍스로 읽기·쓰기와 상호 배제한다.

안정성 개선(반영됨):

- §5의 복사 규칙 오류 진단 로그, `soft_delete_all` 휴지통 상한(5000), 무기한 행 진단 카운트.
- 팔레트 `replace` 타임스탬프 "제자리 수정" 정책 고정(주석+회귀 테스트).

구조 개선(후순위, 미반영):

- 내보내기 파일 스트리밍 직렬화(현재는 상한으로 충분).
- 변경 스냅숏→쓰기 단일 트랜잭션 합병(현재는 뮤텍스로 충분).

## 8. Test Recommendations

- 단위: 보관함 비밀번호 문자 기준 거부(ASCII·한글 경계, [ISSUE-011] 추가), DB 초기화 실패 종료 코드·메시지([ISSUE-010] 추가), 경로 해석(정식·인접·CWD·쓰기 불가, [ISSUE-013] 추가), 내보내기 상한 거부·경계([ISSUE-012] 추가), 변경 중 동시 추가([ISSUE-014] 추가), 복사 규칙 깨진 패턴 스킵(추가), 휴지통 상한(추가), `replace` 제자리 수정(추가), `max_history` 설정 변경 즉시 강제(유지), 보관함 감시 단일화(유지), 상한·휴지통 만료 경계(0건·경계 시각·고정 제외·결손 만료 백필, 유지), 컬렉션명 중복 거부(신규·마이그레이션 DB, 유지), 업데이트 결과 격리(유지), 가져오기 사전 차단(유지).
- 통합: JSON·CSV 라운드트립(대규모·FILE·이미지·컬렉션 remap·스니펫 충돌 포함, 유지), WAL 상태 백업 복원(유지), 읽기 전용 DB 부팅 분기(유지), 신규 DB 전체 마이그레이션(픽스처 복사가 아닌 `open_read_write` 직후 스키마 덤프 비교, 유지).
- 동시성: 연속 내부 쓰기 가드(유지), 연속 빠른 복사 캡처(유지), 보관함 공개-종료 경합(유지), 보관함 변경-추가 경합([ISSUE-014] 추가), `Saver`와 `jobs::run` 순서 보장(유지).
- E2E·플랫폼: 실제 Windows에서 FILE 복사→탐색기 붙여넣기(유지), `Alt+V` 미니 붙여넣기 실패 표시(유지), `Ctrl+Shift+Z` 이미지·파일 동작(유지), 트레이 상주·단축키 충돌 메시지(유지), 인접 DB 안내([ISSUE-013] 추가), 종료 시 잠금 클립보드 처리(유지). UI 테스트는 실제 클립보드를 건드리므로 전용 VM·격리 세션에서만 실행한다.
- 회귀: 이번 보고서의 회귀 테스트 항목을 그대로 테스트명으로 옮긴다.

## 9. Final Assessment

기능 정확성은 캡처·검색·보관함·가져오기 뼈대가 올바르며, 직전 9건의 수정이 코드에 그대로 유지되고 6차 5건의 지적도 수정·회귀 테스트했다. 코어 전체 스위트와 포맷 게이트는 이번 수정 세션의 검증 단계에서 다시 실행한다. 안정성은 리스너 워커 분리·가드 링버퍼·읽기전용 경고가 유지되어 평시 상주는 가볍다. 데이터 무결성은 트랜잭션·롤백이 잘 되어 있고 WAL 안전 백업도 유지되나, 백업 복원 실측과 구버전 실물 마이그레이션은 이번에도 검증하지 못했다. 오류 복구는 FTS 폴백·가져오기 건너뛰기·손상 결과 격리·가져오기 사전 차단에 내보내기 상한이 더해졌다. 호환성은 Windows 전용으로 명확하다.

가장 먼저 고친 문제는 3개만 제시한다(모두 반영됨):

1. [ISSUE-011] 보관함 비밀번호 문자 기준 통일 — 문서 약속과 코어 계약이 어긋난 유일한 보안 정책 지점이라서.
2. [ISSUE-010] DB 초기화 실패 안내 종료 — 부팅 크래시는 복구 안내 부재와 직결되므로.
3. [ISSUE-012] 내보내기 상한 — 가져오기 비대칭을 해소하는 저비용 안정화라서.

## 10. Addendum — 7차 구조 분할 (2027-01-01)

13개 거대 파일을 책임 단위로 폴더 분할했다(SOLID/SRP). 로직 변경 없이 verbatim 이동이며, 기존 공개 경로는 각 `mod.rs` 재노출로 유지돼 호출부 변경이 없다. 본문 §§2–5의 파일 링크는 분할 후 경로·줄번호로 정정했다.

| 분할 전 | 분할 후 |
|---|---|
| `core/services.rs` | `core/services/` (state, capture, settings, palette, secrets, title, internal) |
| `core/paste/mod.rs` | `core/paste/` (key, copy, flows) |
| `core/import_export/mod.rs` | `core/import_export/` (types, limits, backup, normalize, import_shared, import_json/csv, export_json/csv/markdown) |
| `core/clipboard/fetch_title.rs` | `core/clipboard/fetch_title/` (constants, extract, ssrf, http, html, cache, fetcher) |
| `core/clipboard/win32.rs` | `core/clipboard/win32/` (bindings, text, dib, files, listener) |
| `core/updater/installer.rs` | `core/updater/installer/` (constants, types, hash, env, smoke, stage, apply, result, cli) |
| `core/database/history_writer.rs` | `core/database/history_writer/` (helpers, items, flags, trash, limits, titles) |
| `core/vault/manager.rs` | `core/vault/manager/` (types, password, secrets) |
| `desktop/main_window.rs` | `desktop/main_window/` (state, window, actions, topbar, sidebar, list, render, preview) |
| `desktop/vault.rs` | `desktop/vault/` (state, auth, items, render) |
| `desktop/trash.rs` | `desktop/trash/` (state, actions, render) |
| `desktop/mini.rs` | `desktop/mini/` (window, state, render) |
| `desktop/shell.rs` | `desktop/shell/` (state, hotkeys, tray) |

검증은 `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` 전체로 수행했고 모두 통과했다. Clippy 지적 2건(`paste` 모듈명 중복, 미사용 import)은 분할 과정에서 수정했다. 테스트 결과: lib 21, `audit_regression` 4, `benchmark` 1, `catalog_and_palette` 3, `clipboard_pipeline` 5, `db_read_parity` 5, `db_write_parity` 15, `fetch_title` 12, `file_image` 2 통과·1 무시(실클립보드), `import_export` 9, `recovery_stability` 15, `updater` 21, `vault_interop` 5, `vault_lifecycle` 8, desktop 12(이관된 `import_file` 테스트 포함), 독테스트 0. §6 6차 기록의 구 카운트(lib 16 등)는 당시 측정치로 유지한다.
