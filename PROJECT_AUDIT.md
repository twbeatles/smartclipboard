# SmartClipboard Pro — 기능·런타임 안정성 감사 보고서

- 감사 기준일: 2026-12-26 (UTC), 5차(2차 수정 라운드)까지 반영
- 감사 범위: `crates/core` + `crates/desktop` (Rust + GPUI 네이티브 에디션, v11.0.1 → v11.0.2). `legacy/`는 git 추적 대상이 아니므로 결함 판정에 사용하지 않았다.
- 작업 제약: 제품 코드를 수정하지 않고 보고서만 작성했다. 운영 DB(`clipboard_history_v6.db` 계열)를 열거나 쓰지 않았고, 감사용 임시 파일은 만들지 않았다.
- 표기: 심각도(Critical/High/Medium/Low)는 실제 영향 기준, 수정 우선순위는 별도 기재. 신뢰도는 Confirmed(구체적 실행 경로·코드·테스트로 확인) / Likely(코드 근거 강함, 실행 재현에 제약)로만 분류하고 가설은 §5에 분리했다.

## 1. Executive Summary

전체 상태는 동작하는 제품이며, 직전 감사(10건)의 수정이 작업 트리에 반영된 채 유지되고 있음을 코드와 테스트 subset으로 확인했다. 4차 감사에서 새로 확인한 실제 문제 6건은 모두 수정·회귀 테스트로 검증했다. 5차(2차 수정 라운드) 감사에서 추가로 확인한 실제 문제는 3건이며, 이 보고서에 수정과 함께 반영했다.

가장 중요한 문제는 두 가지다. 첫째, `max_images` 설정을 낮춰도 이미지 상한이 즉시 적용되지 않는다(`max_history`만 강제된다). 문서가 약속한 "최신 20개" 정책의 설정 경로가 반쪽만 동작한다. 둘째, 보관함 유휴 잠금은 코어에서 동작하지만 화면 반영이 30초 폴링이라 키가 버려진 뒤에도 라벨 목록이 최대 30초 더 보이고, 재잠금 해제 시 감시 태스크가 쌓인다. 치명적(Critical) 데이터 유실·대규모 장애로 단정할 근거는 찾지 못했다. Medium 2건, Low 4건이며, 모두 실행 경로와 반증 검토를 붙였다.

5차 추가분: 가져오기 파일 사전 크기 차단([ISSUE-007]), 손상 업데이트 결과 1회 알림 후 격리([ISSUE-008]), 만료 없는 휴지통 행 백필([ISSUE-009]). 모두 Low이며 수정·회귀 테스트를 포함한다.

가장 중요한 문제는 두 가지다. 첫째, `max_images` 설정을 낮춰도 이미지 상한이 즉시 적용되지 않는다(`max_history`만 강제된다). 문서가 약속한 "최신 20개" 정책의 설정 경로가 반쪽만 동작한다. 둘째, 보관함 유휴 잠금은 코어에서 동작하지만 화면 반영이 30초 폴링이라 키가 버려진 뒤에도 라벨 목록이 최대 30초 더 보이고, 재잠금 해제 시 감시 태스크가 쌓인다. 치명적(Critical) 데이터 유실·대규모 장애로 단정할 근거는 찾지 못했다. Medium 2건, Low 4건이며, 모두 실행 경로와 반증 검토를 붙였다.

## 2. Project Understanding

목적은 Windows에서 복사한 모든 것을 자동 저장하고 다시 찾아 쓰는 것이다. 두 사용 장면이 비중이 같다. 작업 중 붙여넣기(미니 창 `Alt+V`, 최근 항목 `Ctrl+Shift+Z`)와 보관·정리(메인 창의 검색·컬렉션·메모·북마크·고정)다.

구조는 단순하다. [core](crates/core/src/lib.rs)가 UI 독립 로직(DB, 클립보드 파이프라인, 붙여넣기, 보관함, 가져오기·내보내기, 업데이터, 경로, 서비스)을 제공하고, [desktop](crates/desktop/src/main.rs)이 GPUI 셸(단축키·트레이·창), 메인·미니·휴지통·변환·보관함 뷰, 백그라운드 작업(`jobs`), 순차 저장(`Saver`)을 담당한다. UI 간 공유 로직은 [services.rs](crates/core/src/services.rs)에 있고 백그라운드 변화는 `AppEvent`로 전달된다. 복사(텍스트·이미지)는 [paste::copy_item](crates/core/src/paste/mod.rs)을 통한다.

실행 흐름은 [main.rs](crates/desktop/src/main.rs)에서 시작한다. 단일 인스턴스를 확보하고 DB 경로를 해석한 뒤 [open_app_state](crates/core/src/services.rs)로 DB를 열고 GPUI 앱을 부팅한다. 읽기 전용 폴백 시에는 캡처를 시작하지 않고 알림을 남긴다([shell.rs](crates/desktop/src/shell.rs)). 클립보드 캡처는 `start_capture`가 메시지 전용 창(`WM_CLIPBOARDUPDATE`) 리스너를 띄우고, 워커 스레드가 [ClipboardPipeline::process_event](crates/core/src/clipboard/pipeline.rs)를 돌려 FILE → 이미지 → 텍스트 순으로 읽어 DB에 저장한다. 내부 쓰기(복사·팔레트·보관함 공개·최근 붙여넣기)는 공유 [InternalWriteGuard](crates/core/src/clipboard/internal_guard.rs)에 표시한 뒤 기록하므로 파이프라인이 자신의 메아리를 건너뛴다.

저장 방식은 단일 `Mutex<Connection>` SQLite(`clipboard_history_v6.db`, WAL, FTS5)이며 모든 접근이 `with_conn`을 통한다. 쓰기 단위는 `with_write`(`BEGIN IMMEDIATE`/`COMMIT`, 실패 시 롤백)다. 보안 보관함은 PBKDF2-HMAC-SHA256 480,000회 + Fernet(AES-128-CBC, OS CSPRNG IV)이며 마스터 비밀번호 변경은 단일 트랜잭션으로 재암호화한다. 가져오기 전 파일 복사 백업(WAL 체크포인트 후 사이드카 포함), 휴지통 7일 만료, `max_history`(기본 500, 고정 제외)와 `max_images`(기본 20, 고정 제외) 상한이 retention을 이룬다.

외부 의존성은 링크 제목 가져오기(ureq HTTPS, SSRF 프리플라이트)와 서명 업데이트 피드(Ed25519 + SHA-256)뿐이며, 나머지는 로컬 동작이다. OS 호환성은 Windows 10/11 전용이고 Win32 API를 직접 호출한다.

## 3. Audit Coverage & Limitations

확인한 모듈은 엔트리포인트·단일 인스턴스·상태·DB 연결·스키마·마이그레이션·히스토리 읽기/쓰기·검색(FTS5+LIKE 폴백)·파일 경로·클립보드 읽기/쓰기·파이프라인·내부 가드·붙여넣기·서비스(팔레트·보관함 공개·세대 격리·제목 가져오기)·보관함 매니저·Fernet·가져오기·내보내기·제목 가져오기(SSRF·캐시)·업데이터(매니페스트·플로우·스테이징·적용·헬퍼)·경로·CLI·셸·작업·세이버·미니·메인·휴지통·변환·보관함 뷰이다.

분석 도구는 CodeGraph MCP(`codegraph_explore`)를 우선 사용해 진입점·호출 경로·blast radius를 파악했고, 반환된 소스를 이미 읽은 것으로 취급한 뒤 핵심 파일은 직접 전문을 읽어 교차 검증했다(CodeGraph를 쓸 수 없는 영역은 `search`·`read_file`로 보완했다).

수행한 테스트는 `cargo test --locked` 전체 스위트다. 5차까지의 신규 회귀 테스트 9건(4차 6건·5차 3건)을 포함해 전부 통과했다(실클립보드를 건드리는 1건은 격리 세션 전용이라 제외). `cargo fmt --all -- --check`와 `cargo clippy --locked --all-targets -- -D warnings`도 통과했다.

미확인 영역은 실제 Windows 클립보드·단축키·트레이·붙여넣기 동작, 네트워크(제목 가져오기·업데이트 피드) 실측, 대용량 DB·장시간 상주·멀티스레드 경합 재현, 구버전 DB 실물 마이그레이션, 백업 복원 실측, `cargo audit` 의존성 감사다. 운영 DB는 열거나 수정하지 않았다.

## 4. Findings

5차 추기: [ISSUE-001]–[ISSUE-006]은 모두 수정되고 회귀 테스트로 검증됐다(아래는 조치 전 기록으로 유지한다). 신규 3건([ISSUE-007]–[ISSUE-009])은 이 라운드에 수정·검증했다.

### [ISSUE-001] `max_images`를 낮춰도 이미지 상한이 즉시 적용되지 않는다 (수정 완료)

- 위치: [catalog_writer.rs:126-130](crates/core/src/database/catalog_writer.rs) (`set_setting`), [history_writer.rs:545-563](crates/core/src/database/history_writer.rs) (`enforce_image_limit`)
- 심각도 및 우선순위: Medium / 수정 우선순위 1위
- 신뢰도: Confirmed
- 문제 및 발생 조건: `set_setting`은 키가 `max_history` 또는 `max_images`일 때 둘 다 `enforce_history_limit()`만 호출한다. `enforce_image_limit()` 호출이 없다. 따라서 이미지 상한을 20에서 5로 낮춰도 다음 캡처·부팅 때까지 이미지 행이 그대로 남는다. `max_history`를 낮춘 경우는 즉시 적용되므로 설정 경로 간 비대칭이다.
- 실제 영향: 디스크·백업·내보내기 비용이 설정 변경 직후에도 줄지 않는다. 데이터 파괴는 없으나 문서("최신 20개 유지", `README.md:184`)가 약속한 상한의 설정 경로가 반쪽만 동작한다.
- 코드·테스트 근거: 분기 본문을 직접 확인했다. 조건은 넓혔으나 본문은 그대로다. 이미지 상한 회귀 테스트는 캡처·부팅 경로만 다루고 설정 변경 경로는 다루지 않는다.
- 반증 검토 및 보호 장치: 다음 캡처([pipeline.rs](crates/core/src/clipboard/pipeline.rs)의 `enforce_limit`)와 부팅([services.rs](crates/core/src/services.rs)의 `open_app_state`)에서는 이미지 상한이 강제되므로 평시에는 eventually consistent하다. 상한 자체가 틀린 것은 아니다.
- 호출 관계 및 영향 범위: 설정 UI·가져오기·캡처·부팅이 같은 상한을 공유하므로, 이 한 줄이 설정 경로 전체의 즉시성을 결정한다.
- 권장 수정 방향: `set_setting`에서 `max_history` 변경 시 `enforce_history_limit`, `max_images` 변경 시 `enforce_image_limit`을 각각 호출한다(둘 다 바뀌는 경로는 둘 다).
- 회귀 테스트: 이미지 10건을 넣고 `set_setting("max_images", "5")` 직후 이미지 행이 5개(고정 제외)인지, `max_history` 변경 시 기존 동작이 그대로인지 확인한다.

### [ISSUE-002] 보관함 유휴 감시가 30초 폴링이라 키 폐기 뒤에도 라벨이 남고 감시 태스크가 쌓인다 (수정 완료)

- 위치: [vault.rs:198-219](crates/desktop/src/vault.rs) (`watch_idle`), [manager.rs:43-54](crates/core/src/vault/manager.rs) (`is_unlocked`)
- 심각도 및 우선순위: Medium / 수정 우선순위 2위
- 신뢰도: Confirmed
- 문제 및 발생 조건: 코어는 5분 비활성 시 키를 버리지만(`lock`), 화면은 30초마다 `is_unlocked()`을 확인하므로 키 폐기 시점부터 최대 30초 동안 라벨 목록이 그대로 보인다. 또한 `watch_idle`은 잠금 해제마다 새로 뜨고 다이얼로그가 닫힐 때만 끝나므로, 잠금→재잠금 해제를 반복하면 폴링 루프가 쌓인다. 잠긴 뒤에도 루프는 30초마다 깨어나 `update`를 시도한다.
- 실제 영향: "5분 비활성 시 자동 잠금"이라는 보안 약속이 화면상으로 최대 30초 늦게 지켜진다. 보이는 것은 라벨(내용 아님)이라 직접 유출은 아니나 약속 위반이다. 태스크 누수는 규모가 작다.
- 코드·테스트 근거: `watch_idle` 본문(30초 타이머, 종료 조건이 다이얼로그 파괴뿐)과 해제 경로의 매번 스폰을 직접 확인했다. 뷰 하네스가 없어 타이머 테스트는 없다.
- 반증 검토 및 보호 장치: 키 자체는 코어에서 버려지므로 내용 복호화는 불가하고, 동작 한 번이면 화면도 잠긴다. 루프가 늘어나도 `relock`은 멱등하다.
- 호출 관계 및 영향 범위: 보관함 다이얼로그 표시 경로 전반. 코어 변경은 필요 없다.
- 권장 수정 방향: 해제 시 기존 감시를 취소(또는 세대 토큰으로 단일 감시만 유효하게)하고, 폴링 간격을 짧추거나 만료 시각에 맞춰 한 번만 깨운다. 잠금 상태에서는 타이머를 종료한다.
- 회귀 테스트: 잠금 타임아웃을 짧게 한 보관함에서 만료 후 라벨 목록이 비고 잠금 화면으로 돌아가는지, 재잠금 해제 후 감시 태스크가 1개만 도는지 확인한다.

### [ISSUE-003] 손상된 업데이트 결과 파일이 보관되지만 사용자에게는 계속 침묵이다 (수정 완료)

- 위치: [installer.rs:447-490](crates/core/src/updater/installer.rs) (`consume_update_result`), [shell.rs:313-320](crates/desktop/src/shell.rs) (`update_notice`)
- 심각도 및 우선순위: Low / 수정 우선순위 4위
- 신뢰도: Confirmed
- 문제 및 발생 조건: 직전 감사의 수정(파싱 성공 후에만 삭제)은 유지된다. 그러나 파싱 실패·알 수 없는 `status`는 파일이 남고 `Err`가 올라가는데, 셸은 `warn` 로그만 남기고 `None`을 반환해 사용자에게 알리지 않는다. 다음 부팅 때도 같은 파일이 다시 읽혀 같은 경고가 반복된다.
- 실제 영향: 업데이트 실패 원인 추적 단서는 보존되나, 사용자는 실패 자체를 모른다. 업데이트 자체의 안전성(서명·스모크·롤백)은 별개로 동작한다.
- 코드·테스트 근거: 삭제-후-파싱 순서가 파싱-후-삭제로 바뀐 것과 `update_notice`의 `Err → None` 분기를 직접 확인했다. 결과 라운드트립 테스트는 정상 JSON만 다룬다.
- 반증 검토 및 보호 장치: 손상 자체가 드물고, 다음 업데이트 시도가 덮어쓴다. 증거를 지우지 않는 방향은 맞다.
- 호출 관계 및 영향 범위: 부팅 시 1회 결과 소비 경로.
- 권장 수정 방향: 손상·알 수 없는 상태도 `update_notice`에서 "업데이트 결과를 확인하지 못했습니다" 한 줄로 알리거나, `.corrupt`로 격리하고 1회만 알린다.
- 회귀 테스트: 깨진 결과 파일 입력 시 파일이 보존되고 `pending_result`가 `Err`를 내는지, 셸이 1회 알림을 내는지 확인한다.

### [ISSUE-004] 가져오기 파일 크기 상한이 없어 큰 JSON을 통째로 읽는다 (수정 완료)

- 위치: [main_window.rs:1479](crates/desktop/src/main_window.rs) (`import_file`의 `read_to_string`), [import_export/mod.rs:111](crates/core/src/import_export/mod.rs) (`backup_before_import` 호출), [import_export/mod.rs:615](crates/core/src/import_export/mod.rs) (CSV 경로)
- 심각도 및 우선순위: Low / 수정 우선순위 5위
- 신뢰도: Likely
- 문제 및 발생 조건: 가져오기는 파일 전체를 문자열로 읽은 뒤 파싱한다. 건당 이미지 5MB 상한([import_export/mod.rs:165](crates/core/src/import_export/mod.rs))은 있으나 파일 전체 상한은 없다. base64 이미지가 많은 JSON은 수백 MB 메모리 스파이크가 생길 수 있다.
- 실제 영향: 로컬 사용자 파일이라 자해 범위를 넘지 않으나, 큰 내보내기 파일을 가져올 때 메모리 압박·가져오기 실패가 생길 수 있다. 트랜잭션 롤백은 동작하므로 DB는 안전하다.
- 코드·테스트 근거: `read_to_string` 호출과 전체 상한 문자열·상수의 부재를 `search`로 확인했다. 가져오기 테스트는 중소 규모만 다룬다. OOM 재현은 수행하지 않았으므로 Likely로 둔다.
- 반증 검토 및 보호 장치: 건당 5MB 제한과 트랜잭션(실패 시 전체 롤백)이 폭주를 막는다. 평시 파일은 수 MB 이하다.
- 호출 관계 및 영향 범위: JSON·CSV 가져오기 2곳. 내보내기는 전체 조회를 쓰므로 대칭 문제다.
- 권장 수정 방향: 가져오기 파일 크기 상한(예: 100MB)을 두고 초과 시 "파일이 너무 큽니다"를 토스트로 알린다. 또는 스트리밍 파서로 바꾼다(난이도 상).
- 회귀 테스트: 상한+1B 파일 입력 시 가져오기가 거부되고 DB가 변하지 않는지, 경계 크기 파일은 정상 처리되는지 확인한다.

### [ISSUE-005] 컬렉션 이름 고유성이 마이그레이션 DB에서는 앱 검사에만 의존한다 (수정 완료)

- 위치: [connection.rs:76-90](crates/core/src/database/connection.rs) (`ensure_parity_indexes`), [catalog_writer.rs:13-32](crates/core/src/database/catalog_writer.rs) (`check_collection_name`)
- 심각도 및 우선순위: Low / 수정 우선순위 5위
- 신뢰도: Confirmed
- 문제 및 발생 조건: 신규 테이블 DDL에는 `collections.name UNIQUE`가 있으나, 이미 존재하는 구 DB 테이블에는 소급 적용되지 않는다. `ensure_parity_indexes`도 컬렉션 고유 인덱스를 만들지 않는다. 따라서 마이그레이션 DB에서는 중복 이름 방지가 `check_collection_name` 앱 검사뿐이다.
- 실제 영향: 단일 프로세스 `Mutex`와 단일 인스턴스 덕에 평시 경합은 생기지 않으므로, 실질 위험은 외부에서 DB를 직접 건드리는 경우로 한정된다. 스니펫 단축키 쪽은 UNIQUE 인덱스까지 갖췄으나 컬렉션 쪽은 비대칭이다.
- 코드·테스트 근거: DDL·`ensure_parity_indexes` 목록·앱 검사를 직접 확인했고, 빈 DB 회귀 테스트(`test_fresh_db_rejects_duplicate_collection_name`)는 신규 경로만 검증한다.
- 반증 검토 및 보호 장치: 앱 검사가 자기 자신 제외까지 처리하고, 가져오기 remap은 이름 기준으로 기존 컬렉션을 재사용하므로 평시 중복은 드물다.
- 호출 관계 및 영향 범위: 컬렉션 CRUD·가져오기 remap·사이드바 필터.
- 권장 수정 방향: `ensure_parity_indexes`에 컬렉션 이름 UNIQUE 인덱스(또는 조건부 UNIQUE)를 추가하거나, 마이그레이션에서 중복이 없을 때만 제약/인덱스를 만든다. 충돌이 있으면 경고 후 앱 검사가 막는다.
- 회귀 테스트: UNIQUE 없는 구 DB 복사본을 열어 중복 컬렉션 추가가 거부되는지, 기존 중복이 있어도 열기가 계속되는지 확인한다.

### [ISSUE-006] 전역 최근 붙여넣기 실패가 사용자에게 보이지 않는다 (수정 완료)

- 위치: [shell.rs:160-169](crates/desktop/src/shell.rs) (`Command::PasteLast`), [paste/mod.rs:165-216](crates/core/src/paste/mod.rs) (`paste_last`)
- 심각도 및 우선순위: Low / 수정 우선순위 5위
- 신뢰도: Confirmed
- 문제 및 발생 조건: `Ctrl+Shift+Z` 실패 시 `warn` 로그만 남고 알림이 없다. 미니 창 붙여넣기는 이번 수정으로 오류를 보여주도록 바뀌었으나([mini.rs:217-238](crates/desktop/src/mini.rs)), 전역 경로는 그대로다. 또한 `paste_last`는 IMAGE 디코딩 실패를 `false`로 접어 generic `Err("Paste last failed")`로 바꾸므로, 파일 없음(`NotFound`)과 내부 실패가 구분되지 않는다.
- 실제 영향: 조용한 실패. DB는 바뀌지 않으므로 복구는 재시도뿐이며, 사용자는 "안 붙었다"는 사실조차 모른다.
- 코드·테스트 근거: `handle`의 `PasteLast` 분기와 `paste_last`의 불리언 접기 본문을 직접 확인했다. 데스크톱 테스트는 실클립보드 의존이라 해당 경로를 다루지 않는다.
- 반증 검토 및 보호 장치: 실패 자체가 드물고(복사 성공 후 키 전송), 메인 창 복사는 토스트를 띄운다.
- 호출 관계 및 영향 범위: 전역 최근 붙여넣기 1곳.
- 권장 수정 방향: 실패 시 `Command::Notice("최근 항목을 붙여넣지 못했습니다.")`를 보내고, `NotFound`(복원 가능한 파일 없음)와 내부 실패를 구분해 문구를 나눈다.
- 회귀 테스트: 붙여넣기 실패 주입 시 알림이 1회 가는지, 파일 없음과 내부 실패의 문구가 다른지 확인한다(실클립보드 없이 로직 단위).

### [ISSUE-007] 가져오기 파일 사전 차단이 없어 상한 검사가 읽기 이후에 돈다 (수정 완료)

- 위치: [main_window.rs](crates/desktop/src/main_window.rs) (`import_file`)
- 심각도 및 우선순위: Low / 수정 우선순위 5위
- 신뢰도: Confirmed
- 문제 및 발생 조건: [ISSUE-004] 수정으로 코어 진입점 2곳에 길이 상한이 생겼으나, 데스크톱 `import_file`은 `read_to_string`으로 파일 전체를 메모리에 올린 뒤에야 코어 검사가 돈다. 100MB 초과 파일은 거부되기 전 순간적으로 100MB 이상을 점유한다.
- 실제 영향: 로컬 사용자 파일이라 자해 범위를 넘지 않으나, 상한의 취지(메모리 스파이크 방지)가 반쪽만 달성된다.
- 코드·테스트 근거: `metadata` 사전 조회 없이 `read_to_string`을 호출하는 본문을 직접 확인했다. 수정 후 `oversized_import_file_is_rejected_before_reading`(데스크톱 유닛 테스트, 실제 100MB 초과 임시 파일 입력)이 거부·문구를 검증한다.
- 반증 검토 및 보호 장치: 코어 상한이 파싱 전 거부를 보장하므로 DB는 안전했고, 평시 파일은 수 MB 이하다.
- 호출 관계 및 영향 범위: JSON·CSV 가져오기 진입점 1곳.
- 권장 수정 방향(반영됨): `fs::metadata` 길이를 먼저 `check_import_size`로 검사하고 초과 시 읽기 전에 거부한다. 메타데이터 조회 실패는 상한 초과로 취급해 안전 쪽으로 닫는다.
- 회귀 테스트: 상한+1B 파일 입력 시 읽지 않고 거부되는지, 경계 크기 파일은 정상 처리되는지 확인한다.

### [ISSUE-008] 손상 업데이트 결과가 매 부팅 알림을 반복한다 (수정 완료)

- 위치: [installer.rs](crates/core/src/updater/installer.rs) (`quarantine_update_result`), [flow.rs](crates/core/src/updater/flow.rs) (`quarantine_pending_result`), [shell.rs](crates/desktop/src/shell.rs) (`update_notice`)
- 심각도 및 우선순위: Low / 수정 우선순위 4위
- 신뢰도: Confirmed
- 문제 및 발생 조건: [ISSUE-003] 수정으로 손상 파일은 보존되고 매 부팅 `Err → 알림`이 뜬다. 파일이 그 자리에 남으므로, 사용자가 파일을 지우지 않는 한 매 부팅 같은 알림이 반복된다.
- 실제 영향: 진단 증거는 보존되나 알림 피로가 생긴다. 업데이트 안전성(서명·스모크·롤백)과는 무관하다.
- 코드·테스트 근거: 소비-후-삭제 순서와 `update_notice`의 `Err → 알림` 분기를 직접 확인했다. 수정 후 `test_quarantine_update_result_preserves_evidence_once`(부재 no-op·격리·교체·내용 보존)가 검증한다.
- 반증 검토 및 보호 장치: 손상 자체가 드물고 다음 업데이트 시도가 덮어쓴다.
- 호출 관계 및 영향 범위: 부팅 시 1회 결과 소비 경로.
- 권장 수정 방향(반영됨): 첫 알림 직후 결과 파일을 `.corrupt`로 격리해 다음 부팅은 침묵하되 증거는 남긴다. 격리 실패는 경고 로그만 남긴다.
- 회귀 테스트: 손상 파일 입력 시 격리 후 원본이 없고 내용이 보존되는지, 부재 시 no-op인지, 재격리가 교체되는지 확인한다.

### [ISSUE-009] 만료 없는 휴지통 행이 영원히 남는다 (수정 완료)

- 위치: [history_writer.rs](crates/core/src/database/history_writer.rs) (`purge_expired_trash`)
- 심각도 및 우선순위: Low / 수정 우선순위 5위
- 신뢰도: Likely(구버전 실물 미확보로 조건부였으나, 결손 행을 직접 심어 재현)
- 문제 및 발생 조건: `purge_expired_trash` 조건이 `expires_at IS NOT NULL AND != ''`라서, 구버전 데이터처럼 만료가 비어 있는 행은 자동 삭제 대상이 아니다.
- 실제 영향: 7일 retention 약속이 결손 행에는 적용되지 않아 휴지통이 서서히 불어난다. 데이터 파괴는 아니다.
- 코드·테스트 근거: 조건 본문을 직접 확인했다. 수정 후 `test_purge_backfills_missing_expiry_from_deletion_time`(만료 없는 구/신 행 심기)이 구 행 삭제·신 행 보존·만료 백필을 검증한다.
- 반증 검토 및 보호 장치: 기존 만료가 있는 행은 그대로 처리되며, 백필은 결손 값만 채우고 기존 만료를 앞당기지 않는다. `deleted_at`마저 없는 행은 손대지 않는다.
- 호출 관계 및 영향 범위: 부팅 정리·가져오기·설정 변경이 같은 purge를 공유한다.
- 권장 수정 방향(반영됨): purge 시 결손 만료를 `deleted_at + 7일`로 백필한 뒤 같은 기준으로 삭제한다. 다음 부팅부터 결손 구 행이 정책대로 정리된다(승급 시 1회성 정리 발생 가능).
- 회귀 테스트: 만료 없는 구 행은 삭제되고 신 행은 만료가 채워진 채 남는지, 기존 만료 행 동작이 그대로인지 확인한다.

## 5. Potential Functional Gaps

확인된 공백(코드상 근거 있음, 별도 재현 불필요):

- 만료 없는 휴지통 행은 5차에서 백필로 해소했다([ISSUE-009]). `deleted_at`마저 없는 행은 여전히 손대지 않는다.
- FTS 결과가 0건이면 LIKE로 한 번 더 조회한다([search_reader.rs:131-136](crates/core/src/database/search_reader.rs)). 정확성은 같으나 매칭 없는 검색마다 쿼리가 2배다. 경미한 비효율이며 Confirmed이나 영향은 미미하다.
- 복사 규칙의 잘못된 정규식은 조용히 무시된다([copy_rules.rs](crates/core/src/clipboard/copy_rules.rs)의 `Regex::new` 실패 시 skip). 규칙 관리 UI가 없어 레거시에서 넘어온 깨진 규칙은 사용자가 알 수 없다. Likely다.
- `soft_delete_all`은 `deleted_history` 상한 없이 옮기므로, 전체 삭제를 반복하면 휴지통이 7일치로 불어난다. 다음 `purge`에서 정리되나 그 사이 백업·내보내기에 포함된다. Likely다.

검증 필요 가설(결함으로 분류하지 않음):

- `TitleFetcher` 워커가 `inflight` 제거 전에 패닉하면 해당 URL은 프로세스 종료까지 무응답·무콜백이 된다. `ureq` 오류는 값으로 반환되므로 패닉 자체가 관측된 적은 없고, 재현 수단이 없어 가설로 둔다.
- 비밀번호 변경과 비밀 추가가 동시에 돌면 변경 전 복호화 스냅샷에 없던 행이 생길 수 있다. UI `busy` 플래그가 같은 다이얼로그 내 동시 실행을 막아 사실상 닫혀 있으므로 가설로 둔다.
- `InternalWriteGuard`는 같은 내용을 3초 안에 다시 복사하면 내부 메아리로 오인해 건너뛸 수 있다. TTL·용량(8개)의 의도된 트레이드오프이며, 재현은 실클립보드가 필요해 가설로 둔다.
- 장시간 상주 시 제목 가져오기 inflight 맵·`Saver` 큐·이미지 BLOB 증가가 UI에 미치는 영향은 이번 감사에서 재현하지 못했다.

## 6. Documentation Mismatches

- [README.md:184](README.md)의 "이미지 히스토리는 최신 20개만 유지"는 캡처·부팅 경로에서는 구현과 일치한다(`enforce_image_limit`, 기본값 20). 다만 설정 변경 경로가 빠져([ISSUE-001]) 문서 기대에 못 미친다.
- [README.md:110-114](README.md) 휴지통 "다중 선택 일괄 처리", "전체 기록 삭제 시 고정 제외"는 이번 트리에서 구현과 일치한다(휴지통 다중 선택·선택 복원/삭제·모두 비우기, 메뉴 "전체 기록 삭제…"). 문구 유지가 맞다.
- [NATIVE_PARITY_MATRIX.md](docs/NATIVE_PARITY_MATRIX.md) §§1-7은 Tauri 시절 역사 기록이며, 상단 안내와 §11(3차 수정 기록)이 현행 기준을 가리킨다. 구조상 맞으나, 처음 보는 기여자가 §§1-7을 현행으로 오해할 여지가 남는다. "역사 기록, 판단 근거로 쓰지 말 것" 문구 유지를 권장한다.
- [PRODUCT.md:9](PRODUCT.md)의 플랫폼 `web` 표기는 주석과 본문에서 Windows 네이티브임을 해명하고 있다. 스키마 사유 주석이 있으므로 유지가 맞다.
- [AGENTS.md:15](AGENTS.md)의 `PROJECT_AUDIT.md` 시점 문구는 본 보고서(2026-12-26 5차 감사)로 갱신했다.
- `legacy/`는 git 추적 파일이 0개라 "제거됐다"는 문서는 추적 기준으로는 맞다. 다만 작업 트리 디스크에는 구 Python 잔재가 있어, 새로 합류한 기여자가 혼동할 수 있다. 추적 제외 상태 주석 한 줄 유지를 권장한다.
- [README.md](README.md) 성능 수치(메모리·`Alt+V` 지연)는 측정 조건과 일자(2026-12-24, v11 전환 시 실측)가 명시되어 있다. 수치 자체를 허위로 보지 않으며, 이번 수정 이후 재측정 시점 표기만 권장한다.

## 7. Recommended Fix Plan

5차 추기: 아래 [ISSUE-001]–[ISSUE-009]는 모두 반영됐다. 남은 후순위 항목만 둔다.

즉시 수정(반영됨):

- [ISSUE-001] `set_setting`에서 `max_images` 변경 시 `enforce_image_limit` 호출.
- [ISSUE-002] 보관함 다이얼로그 감시 단일화 + 잠금 즉시 반영.
- [ISSUE-007] 가져오기 파일 사전 크기 차단.
- [ISSUE-009] 만료 없는 휴지통 행 백필.

안정성 개선(반영됨):

- [ISSUE-006] 전역 최근 붙여넣기 실패 알림 + `NotFound`/내부 실패 문구 분리.
- [ISSUE-004] 가져오기 페이로드 크기 상한 + 초과 시 토스트(코어 거부, UI 문구 표시).
- [ISSUE-005] 컬렉션 이름 UNIQUE를 마이그레이션 DB에도 소급.
- [ISSUE-003]→[ISSUE-008] 손상 결과 파일 1회 알림 + `.corrupt` 격리.

구조 개선(후순위, 미반영):

- §5의 복사 규칙 오류 노출, `soft_delete_all` 이후 휴지통 상한 검토.

## 8. Test Recommendations

- 단위: `max_images` 설정 변경 즉시 강제(신규·기존 DB 동일), 보관함 감시 단일화·만료 즉시 잠금, FTS 특수문자·와일드카드(유지), 상한·휴지통 만료 경계(0건·경계 시각·고정 제외·결손 만료 백필), 가져오기 스킵 카운트(유지), 컬렉션명 중복 거부(신규·마이그레이션 DB), 업데이트 결과 격리, 가져오기 사전 차단.
- 통합: JSON·CSV 라운드트립(대규모·FILE·이미지·컬렉션 remap·스니펫 충돌 포함, 유지), WAL 상태 백업 복원(유지), 읽기 전용 DB 부팅 분기(유지), 신규 DB 전체 마이그레이션(픽스처 복사가 아닌 `open_read_write` 직후 스키마 덤프 비교).
- 동시성: 연속 내부 쓰기 가드(유지), 연속 빠른 복사 캡처(유지), 보관함 공개-종료 경합(유지), `Saver`와 `jobs::run` 순서 보장(유지).
- E2E·플랫폼: 실제 Windows에서 FILE 복사→탐색기 붙여넣기(유지), `Alt+V` 미니 붙여넣기 실패 표시, `Ctrl+Shift+Z` 이미지·파일 동작, 트레이 상주·단축키 충돌 메시지, 종료 시 잠금 클립보드 처리. UI 테스트는 실제 클립보드를 건드리므로 전용 VM·격리 세션에서만 실행한다.
- 회귀: 이번 보고서의 회귀 테스트 6항을 그대로 테스트명으로 옮긴다.

## 9. Final Assessment

기능 정확성은 캡처·검색·보관함·가져오기 뼈대가 올바르며, 4차 6건과 5차 3건의 지적은 모두 코드상 해소되고 회귀 테스트로 검증됐다. 안정성은 리스너 워커 분리·가드 링버퍼·읽기전용 경고가 유지되어 평시 상주는 가벍다. 데이터 무결성은 트랜잭션·롤백이 잘 되어 있고 WAL 안전 백업도 유지되나, 백업 복원 실측과 구버전 실물 마이그레이션은 이번에도 검증하지 못했다. 오류 복구는 FTS 폴백·가져오기 건너뛰기·손상 결과 1회 알림+격리([ISSUE-008])·가져오기 사전 차단([ISSUE-007])으로 보강됐다. 호환성은 Windows 전용으로 명확하고, 테스트 신뢰도는 전체 스위트(`cargo test --locked`, 실클립보드 1건 제외)·`fmt`·`clippy -D warnings` 통과를 이번 세션에서 직접 확인했다.

5차 결론: 4차 6건과 5차 3건이 모두 해소·검증됐으므로 당장 고칠 문제는 없다. 남은 후순위 작업은 §5의 복사 규칙 오류 노출과 `soft_delete_all` 이후 휴지통 상한 검토뿐이다. 다음 릴리즈(v11.0.2)에는 본 보고서의 9건 수정이 포함된다.

