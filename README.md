# 📋 SmartClipboard Pro

> Windows용 고급 클립보드 매니저 — 복사한 모든 것을 저장하고, 검색하고, 활용하세요.  
> **Python/PyQt6 클래식 에디션**과 초경량 **Rust + GPUI 네이티브 에디션**을 모두 지원합니다.

![Version](https://img.shields.io/badge/version-11.0.1-blue)
![Rust](https://img.shields.io/badge/rust-1.85+-orange)
![GPUI](https://img.shields.io/badge/UI-GPUI-blueviolet)
![Python](https://img.shields.io/badge/python-3.10+-green)
![Platform](https://img.shields.io/badge/platform-Windows-lightgrey)
![License](https://img.shields.io/badge/license-MIT-orange)

---

## 🦀 Rust + GPUI 네이티브 에디션 (Native Edition)

기존 Python 구현의 데이터를 그대로 쓰는 Windows 네이티브 앱입니다. 화면은 [GPUI](https://github.com/zed-industries/gpui)로 직접 그리므로 WebView2(Chromium)를 띄우지 않습니다.

- **가벼운 상주**: 트레이 대기 중 전용 메모리 약 22MB, 프로세스 1개
- **OS 네이티브 이벤트 리스너**: `WM_CLIPBOARDUPDATE` 기반으로 폴링 없이 반응
- **DB 호환**: 기존 SQLite WAL DB(`clipboard_history_v6.db`), FTS5 검색, PBKDF2 (480,000 iter) + Fernet 보안 보관함을 변환 없이 사용
- **화면 구성**: 유형·컬렉션 옆줄 + 날짜별 목록 + 미리보기. 항목마다 유형 이름표가 붙고, 고른 항목의 이름표만 빨간색으로 바뀝니다. 밝게·어둡게·시스템 설정을 지원합니다.

### 성능 (v10.9 Tauri → v11 GPUI)

| 항목 | v10.9 (Tauri/WebView2) | v11 (GPUI) | 차이 |
|---|---|---|---|
| 트레이 대기 메모리 | 138.3MB | **21.9MB** | 84% 감소 |
| 메인 창 표시 중 메모리 | 139.1MB | **24.2MB** | 83% 감소 |
| 트레이 대기 프로세스 | 8개 | **1개** | |
| `Alt+V` → 미니 창 표시 (중앙값) | 26.2ms | **6.6ms** | 약 4배 빠름 |
| 실행 파일 크기 | **17.2MB** | 33.2MB | 약 2배 커짐 |

Windows 11 PC 한 대에서 기록 190개인 같은 DB로 쟀습니다. 메모리는 전용 작업 집합 합계이며 GPU 메모리는 포함하지 않습니다. 측정 방법은 [docs/gpui-ui-stack-design.md](docs/gpui-ui-stack-design.md#실측-결과)에 있습니다.

### 네이티브 에디션 빌드 및 실행

```powershell
# 개발 실행
cargo run -p smartclipboard-desktop

# 테스트
cargo test

# 릴리즈 실행 파일 빌드 (target/release/smartclipboard-desktop.exe)
cargo build --release -p smartclipboard-desktop
```

---

## 주요 기능

### 📋 클립보드 히스토리

- 텍스트, 이미지, 링크, 코드, 색상, 파일/폴더를 자동 분류하여 저장
- 최대 500개 항목 보관 (설정에서 조정 가능)
- 중복 항목은 자동 병합 — 태그·메모·북마크 등 메타데이터 유지
- 📌 고정 기능으로 중요한 항목을 상단에 유지, 드래그앤드롭으로 순서 변경

### 🔍 검색 및 정리

- 빠른 전문 검색(FTS5)으로 히스토리를 즉시 조회
- 🏷️ **태그** — 관련 항목끼리 태그로 분류
- ⭐ **북마크** — 즐겨찾기 표시
- 📁 **컬렉션** — 항목을 그룹으로 묶어 프로젝트별 관리
- 📝 **메모** — 항목별 메모 첨부
- 상단 필터로 전체 / 미분류 / 특정 컬렉션 빠르게 전환

### 🔒 보안 보관함

- PBKDF2-HMAC-SHA256 + Fernet 방식으로 민감한 정보를 암호화 보관
- 마스터 비밀번호 기반 잠금 (8자 이상, 숫자+특수문자 필수)
- 5분 비활성 시 자동 잠금 (메모리 키 즉시 zeroize 파기)
- 마스터 비밀번호 변경 시 저장된 항목 전체 원자적 재암호화
- 복호화 후 클립보드에 복사된 텍스트는 30초 뒤 자동 삭제

### ⚡ 클립보드 액션 자동화

정규식 패턴 기반으로 복사된 내용을 자동으로 처리합니다.

| 액션 | 설명 |
|------|------|
| URL 제목 가져오기 | 복사한 링크의 페이지 제목을 자동 조회 |
| 전화번호 포맷팅 | 02, 지역번호, 0505, 1588 계열 대표번호 자동 정리 |
| 이메일 정규화 | 소문자 변환, 앞뒤 공백 제거 |
| 텍스트 변환 | 대소문자 변환, 공백 제거 등 |
| 토스트 알림 | 특정 패턴 감지 시 알림 표시 |

### ⚡ 작업 실행 (Action Palette)

히스토리에서 항목을 고른 뒤 `Alt+A` 또는 우클릭 **작업 실행...**으로, 지금 내용에 맞는 작업만 검색하고 실행합니다.

- 자동 액션 규칙과 분리된 **수동** 경로
- 변환 결과는 같은 항목과 클립보드에 반영되며, 자동 규칙을 다시 타지 않음
- SHA-256 해시는 클립보드에만 복사하고 원본 항목을 유지하며, 글자 수 통계는 결과만 표시
- Base64 인코딩/디코딩, JSON 포맷팅 등 즉시 실행

### 📄 텍스트 스니펫

- 이메일 서명, 답변 템플릿 등 자주 쓰는 텍스트를 저장해두고 즉시 붙여넣기
- 카테고리별 정리, 더블클릭으로 즉시 복사
- 앱 내부 단축키 지정 가능

### 📤 내보내기 / 가져오기

- **내보내기**: JSON, CSV, Markdown
- **가져오기**: JSON, CSV
- JSON은 이미지·파일 경로 포함 완전한 라운드트립 지원
- 날짜 범위 및 항목 타입 필터 적용 가능

### 🗑️ 휴지통

- 삭제한 항목을 7일간 보관 후 자동 영구 삭제
- 원클릭 복원 및 영구 삭제, 다중 선택 일괄 처리 지원
- 전체 기록 삭제 시 고정 항목을 제외하고 휴지통으로 이동

### 🚀 자동 업데이트 (GitHub Releases)

- Ed25519 디지털 서명과 SHA-256 해시 검증 기반의 안전한 자동 업데이트
- 앱 시작 시 이전 업데이트 결과를 확인하고, 메뉴의 **업데이트 확인**으로 서명 검증 → 다운로드 → 설치/재시작 진행
- 업데이트 적용 시 이전 버전 자동 백업 및 문제 발생 시 안전한 자동 롤백 지원

### 🎨 UI/UX

- 한 줄 목록 + 미리보기(이미지 미리보기·메모·컬렉션 지정), 더블클릭 또는 `Enter`로 즉시 복사
- 화면 모드: 시스템 설정 · 밝게 · 어둡게 (클래식 에디션은 기존 5가지 테마)
- 플로팅 미니 창(`Alt+V`): 검색 후 `Enter`로 이전 창에 바로 붙여넣기, 포커스를 잃으면 자동으로 닫힘
- 시스템 트레이 상주: 창을 닫아도 트레이에서 계속 수집, 트레이 좌클릭으로 다시 열기, 토스트 알림
- 통계 대시보드

---

## 🖥️ 시스템 요구사항

| 항목 | 요구사항 |
|------|---------|
| OS | Windows 10 / 11 |
| 메모리 | 50MB 이상 |
| Native 실행 | Direct3D 11을 지원하는 그래픽 (별도 런타임 불필요) |
| Python (소스 실행 시) | 3.10 이상 |

---

## 📦 설치 및 실행

### 방법 1: 실행 파일 (권장)

[Releases](https://github.com/twbeatles/smartclipboard/releases)에서 `SmartClipboard-vX.Y.exe`(Legacy) 또는 `SmartClipboard-Native-vX.Y-Windows.exe`(Native)를 다운로드하여 실행하세요.
별도 설치 없이 바로 사용할 수 있습니다.

### 방법 2: Native 에디션 소스 실행

```powershell
cargo run --release -p smartclipboard-desktop
```

### 방법 3: Python 클래식 에디션 (Legacy)

```powershell
pip install -r legacy/python/requirements.txt
python "legacy/python/클립모드 매니저.py"
```

---

## ⌨️ 단축키

### 글로벌 핫키 (앱이 백그라운드에 있어도 동작)

| 단축키 | 기능 |
|--------|------|
| `Alt+V` | 미니 창 토글 |
| `Ctrl+Shift+Z` | 가장 최근 복사 항목 즉시 붙여넣기 |
| `Ctrl+Shift+V` | 메인 창 표시 (클래식 에디션만) |

### 앱 내 단축키

| 단축키 | 기능 |
|--------|------|
| `Ctrl+F` | 검색창 포커스 |
| `↑` `↓` | 항목 이동 (검색창에서도 동작) |
| `Enter` | 메인 창: 복사 / 미니 창: 이전 창에 붙여넣기 |
| `Alt+A` | 선택 항목 변환 |
| `Delete` | 선택 항목을 휴지통으로 |
| `Escape` | 메인 창: 검색어 지우기 / 미니 창: 닫기 |

---

## ⚠️ 알려진 제한사항

- Windows 전용 (macOS / Linux 미지원)
- 일부 앱에서 글로벌 핫키 충돌 발생 가능
- 이미지 히스토리는 최신 20개만 유지 (DB 용량 관리)
- 스니펫 단축키는 앱이 활성화된 상태에서만 동작

---

## 🤝 기여

버그 리포트, 기능 제안, PR 환영합니다!
상세 마이그레이션 기술 문서는 [SMARTCLIPBOARD_RUST_TAURI_MIGRATION_PLAN.md](SMARTCLIPBOARD_RUST_TAURI_MIGRATION_PLAN.md)와 [docs/NATIVE_PARITY_MATRIX.md](docs/NATIVE_PARITY_MATRIX.md)를 참조하세요.

---

## 📜 라이선스

MIT License

---

<div align="center">
  <b>Made with ❤️ by MySmartTools</b><br>
  <sub>© 2025-2026</sub>
</div>
