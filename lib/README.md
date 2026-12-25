# Cibal `lib/` 디렉터리 구조

외부 C/C++11 래퍼 및 재사용 모듈을 3계층으로 분리해 관리합니다.

| 폴더 | 역할 | 예시 |
|---|---|---|
| `lib/core/` | Cibal 기본 표준/코어 래퍼 (파일, 시간, 수학 등) | `import core.fs;` |
| `lib/user/` | 사용자가 작성한 공용 라이브러리/래퍼 | `import user.utils;` |
| `lib/vendor/` | 서드파티 C/C++11 라이브러리 래퍼 (SDL, SQLite 등) | `import vendor.sqlite;` |

## 모듈 탐색 순서 (`cibal`)
1. 현재 `.cib` 파일이 있는 디렉터리 (`./<name>.cib`)
2. 상위 디렉터리의 `lib/` 폴더 (`<root>/lib/<name>.cib`)
3. 현재 작업 디렉터리의 `./<name>.cib` 및 `./lib/<name>.cib`
