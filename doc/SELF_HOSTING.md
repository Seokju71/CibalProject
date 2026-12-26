# Cibal 셀프호스팅 로드맵 & 부족한 부분 분석 (SELF_HOSTING.md)

* **목표:** Rust로 작성된 현재 Cibal 트랜스파일러([transpiler/src/](file:///home/sjlee/다운로드/CibalProject/transpiler/src), 총 15,640줄)를 **Cibal 자체(`.cib`)로 재작성**하여 `cibal0`(Rust) → `cibal1`(Cibal→C++11) → `cibal2`(Cibal→C++11) **부트스트랩(Stage 2 동일 출력 검증)**을 달성한다.
* **작성 기준일:** 2026-12-26 (v2.3.1 + 코어 라이브러리 15모듈 보강 완료 시점)
* **핵심 원칙:** C++ STL 의존성 **0개**, 무STL C++11 런타임 유지, 한 번에 전체 도구를 포팅하지 않고 **최소 컴파일러 코어(`cibc`)**부터 부트스트랩한다.

---

## 1. 현재 Rust 트랜스파일러 규모 분석

| 구분 | 파일 | 줄 수 | `HashMap`/`HashSet`/`fs`/`env` 참조 수 | Stage 1 필수 여부 |
|---|---|---:|---:|:---:|
| 진단 | `diag.rs` | 115 | 0 | **필수** |
| 렉서 | `lexer.rs` | 793 | 0 | **필수** |
| AST | `ast.rs` | 579 | 0 (`Box<T>` 18곳) | **필수** |
| 파서 | `parser.rs` | 2,065 | 2 | **필수** |
| 의미 검증 | `check/types.rs` | 2,681 | 60 | **필수** |
| 의미 검증 | `check/ownership.rs` | 1,678 | 22 | **필수** |
| 의미 검증 | `check/optional.rs` | 399 | 9 | **필수** |
| 의미 검증 | `check/realtime.rs` | 735 | 16 | Stage 2+ |
| 코드 생성 | `codegen/mod.rs` | 2,161 | 90 | **필수** |
| 코드 생성 | `codegen/expr.rs` | 862 | 2 | **필수** |
| 코드 생성 | `codegen/stmt.rs` | 700 | 11 | **필수** |
| 코드 생성 | `codegen/types.rs` | 487 | 0 | **필수** |
| 코드 생성 | `codegen/header.rs` | 358 | 3 | **필수** |
| CLI/드라이버 | `main.rs` | 782 | 16 | **필수** (최소 `build`/`check`) |
| 도구 | `pkg.rs` / `fmt.rs` / `lsp.rs` | 1,241 | 9 | Stage 3 (후순위) |
| **합계** | **18개 파일** | **15,640** | **240** | **핵심 ~13,660줄** |

---

## 2. 셀프호스팅에 부족한 부분 (Gap Analysis)

### A. 언어 / 타입 시스템 (가장 큰 블로커)

| 우선순위 | 부족한 기능 | 현재 상태 | 컴파일러에서 필요한 이유 | 해결 방향 |
|---|---|---|---|---|
| **P0** | **재귀 타입 / `Box<T>` (또는 Arena 인덱스 핸들)** | `struct`·`enum` 내부에 자기 자신을 직접 담을 수 없음 (`Box<T>` 없음) | `ast.rs`에만 `Box<Expr>`·`Box<Stmt>`·`Box<TypeRef>`·`Box<Item>`이 **18곳** 존재 | **단기(권장):** `Vec<Expr>` + `ExprId = i32` **Arena/Pool 인덱스** 방식 (언어 변경 없이 즉시 가능) / **장기:** 무STL `Box<T>` 타입 추가 |
| **P0** | **제네릭 `HashMap<K, V>` / `HashSet<K>`** | `core.map`/`core.set`는 `StrMapI64`·`I64MapI64` 등 **고정 타입 전용** | `types.rs`(60회), `codegen/mod.rs`(90회), `ownership.rs`(22회)가 `HashMap<String, StructDef>`·`HashMap<String, Ty>` 등을 광범위하게 사용 | **방법 1:** `core.map`에 `StrMapI32` 인덱스 맵 추가 + Arena(`Vec<StructDef>`) 조합 / **방법 2:** 트랜스파일러에 `HashMap<K, V>` 최소 지원 |
| **P1** | **`enum` 멀티 페이로드 & `struct` 간 중첩 `match`** | 단일 페이로드 tagged enum 위주, 중첩 패턴 매칭 제한 | `Stmt`·`ExprKind`·`Ty` 분기에 다중 필드 `enum`과 `match`가 핵심 | 현재 문법에서는 `enum` 페이로드를 `struct`로 묶어 단일 페이로드로 표현 (`ExprKind.Binary(BinaryExpr)`) |
| **P1** | **`Vec<T>` 인덱스·필드 접근 시 `impl` 메서드 내 `str` 비교 버그** | 최근 확인됨: `impl` 내부 `self.keys[idx].as_str() == key`가 `cb_str_eq` 대신 **포인터 `==`** 생성 | 컴파일러 전반에서 문자열 비교(`name == "main"`, `sym == key`)가 오동작할 위험 | `transpiler/src/codegen/`에서 `infer_cpp_type`의 `self.field[i]` 타입 추론 수정 |
| **P1** | **`let` / `var` 이동 후 재대입 제한 (`E3006`)** | `mov cur` 이후 `cur = ...` 불가 | 파서·코드젠에서 버퍼를 누적 후 `Vec.push(mov buf)`하고 재사용하는 패턴이 매우 흔함 | Cibal 코드에서는 루프 내부 새 바인딩/인덱스 슬라이스 패턴으로 작성 |
| **P2** | **`main` 인자 & 문자열 이스케이프 / 포맷** | `fn main() -> i32` 고정 (`argc`/`argv` 미지원) | `cibc check foo.cib`, `cibc build foo.cib` 같은 CLI 실행 불가 | `core.env` 또는 런타임에 `args() -> Vec<String>` 추가 |
| **P2** | **다중 오류 / 복구 진단 & 디버그 편의** | 첫 오류 중단(`fail-fast`) | 1만 줄 이상 `.cib` 컴파일러 개발 시 반복 수정 비용이 큼 | `--max-errors` 옵션 또는 `cibal check` 다중 보고 지원 |
| **P2** | **모듈 간 심볼·타입 전파 한계** | `import` 시 일부 제네릭/메서드/상수 경계에서 제약 존재 | `lexer`·`ast`·`parser`·`check`·`codegen`을 여러 `.cib` 모듈로 분리해야 함 | 컴파일러 모듈 경계용 회귀 테스트 선행 |

### B. 코어 라이브러리 / 런타임 부족한 부분

| 항목 | 현재 상태 | 셀프호스팅 필요 기능 |
|---|---|---|
| **CLI 인자 (`core.env`)** | `get`/`set`/`remove`/`cwd`/`pid`/`exit_proc` | **`args_count() -> i32`, `arg(i: i32) -> String?`** (Linux `/proc/self/cmdline`, macOS `_NSGetArgv`, Windows `GetCommandLineW` 또는 런타임 `main(argc, argv)` 저장) |
| **서브프로세스 (`core.proc`)** | **없음** | `exec(cmd: str) -> i32` (C++11 컴파일러 `clang++`/`g++` 호출, `system()` 또는 `posix_spawn` 래퍼) |
| **문자열 빌더 / `String` 편의** | `push_str`, `push_char`, `as_str`, `len` | `reserve`, `clear`, `pop`, **문자열 이스케이프 출력 헬퍼**(`escape_cpp_str`), 정수/실수 → `String` 변환 (`format_i64` / `f"{x}"` 활용) |
| **파일 시스템 (`core.fs`)** | `read_all`, `write_all`, `exists`, `is_dir`, `mkdir` 등 | `read_all` 대용량 확인, **`dirname`/`path.join`** (이미 `core.path`에 있음), **임시 파일 정리** |
| **모듈 분리 / `Span`·`Vec` 안정성** | `Vec<T>` 생성자 move 수정 완료 | `Vec<T>`가 중첩된 `struct`(예: `Program` → `Vec<Item>` → `Vec<Stmt>`)의 **이동·대입·소멸자** 대량 테스트 |

### C. 트랜스파일러 자체의 안정성 (사전 점검 필요)

1. **`self.field[idx].as_str() == s` 타입 추론 수정**: `core.map`/`core.set` 작성 시 발견된 포인터 비교 버그를 근본 수정해야 컴파일러 코드에서 안전하게 `==` 사용 가능.
2. **정수 리터럴 `u64` 범위**: 렉서가 리터럴을 signed `i64`로 파싱하므로 `0x7FFF_FFFF_FFFF_FFFF` 초과 해시/비트마스크 상수 거부 (`rand.cib`·`map.cib`에서 확인됨).
3. **`impl` 내부 동명 자유 함수 가림 현상**: `impl Foo { fn bar(mut self) { bar(self); } }`가 C++11에서 자기 재귀로 해석되므로 접두어 규약(`foo_bar`) 또는 `::bar` 코드젠 보완 필요.
4. **대규모 파일 생성/컴파일 성능 & 메모리**: 현재 Rust `cibal`이 10개 이상의 큰 `.cib` 모듈(각 1,000~2,500줄)을 트랜스파일할 때의 속도·메모리 확인 필요.

---

## 3. 단계별 셀프호스팅 로드맵

### Phase 0 — 기반 정비 (완료 — 렉서 `u64` 리터럴 상한만 후순위)
- [x] `core.env`에 **CLI 인자 읽기** 추가 (`args`, `args_count`, `arg(i)`)
- [x] `core.proc` 신규 모듈: 외부 C++11 컴파일러 호출용 `run_cmd(cmd: str) -> i32`
- [x] `core.map`에 `StrMapI32` (문자열 → Arena 인덱스) 추가
- [x] 트랜스파일러 수정:
  - `impl` 내부 `self.field[i].as_str() == key` → `cb_str_eq` 생성 (`codegen/types.rs` `self` 타입 추론 수정)
  - [ ] *(후순위)* 렉서 `u64` 리터럴 범위 확장 (`0x7FFF_FFFF_FFFF_FFFF` 초과)

### Phase 1 — 최소 서브셋 `cibc0` 설계 (`selfhost/` 디렉터리)
처음부터 Cibal v2.3 전체(LSP·포매터·패키지 매니저·`@realtime`)를 포팅하지 않고, **컴파일러 자기 자신을 컴파일할 수 있는 최소 서브셋(Self-Host Core)**을 정의한다.
- **포함:** `let`/`var`/`brw`/`mut`/`mov`, 기본 타입, `struct`/`impl`/`enum`(tagged), `Vec<T>`, `String`, `str`, `T?`, `Result<T, E>`, `if`/`else`/`if let`/`while`/`for`/`match`, `import`, `@raw`
- **제외(후순위):** `cibal lsp`, `cibal fmt`, `cibal pkg`, `@realtime` 체커, `Span<T>` 고급 탈출 분석, `trait`/`where`

### Phase 2 — 프론트엔드 포팅 (`selfhost/lexer.cib`, `ast.cib`, `parser.cib`)
- **Arena 기반 AST** (`AstPool`: `exprs: Vec<Expr>`, `stmts: Vec<Stmt>`, `types: Vec<TypeRef>`, `items: Vec<Item>`)로 `Box<T>` 의존성 제거
- `selfhost/diag.cib`: 진단 위치·에러 출력 (`파일:줄:컬럼: error[E...]: ...`)
- `selfhost/lexer.cib`: 토큰화 (`Token` + `Vec<Token>`)
- `selfhost/ast.cib` + `selfhost/parser.cib`: `examples/pass/` 29개 파싱 통과 확인

### Phase 3 — 의미 검증 포팅 (`selfhost/check_*.cib`)
- `check_types.cib`: `StrMapI32` + Arena 심볼 테이블 기반 타입 추론/검사 (`E1003`~`E1005`, `E2001`~`E2012`)
- `check_ownership.cib`: 스코프 스택 기반 `Own`/`Shared`/`Unique`/`Moved` 추적 (`E3001`~`E3008`)
- `check_optional.cib`: `T?`/`Result`/`@copy` 검증 (`E2004`~`E2009`)
- **완료 기준:** `examples/pass/` 29개 통과 + `examples/fail/` 24개 기대 진단 코드 일치

### Phase 4 — C++11 코드젠 포팅 (`selfhost/codegen_*.cib`)
- `codegen_header.cib`: include guard, 무STL 런타임 템플릿(`Optional`, `Result`, `String`, `Vec`), struct/함수 전방 선언
- `codegen_expr.cib` / `codegen_stmt.cib` / `codegen_types.cib`: `.h` + `.cpp` 생성
- `selfhost/main.cib`: `check` / `build` / `run` 최소 드라이버

### Phase 5 — 3-Stage 부트스트랩 검증 (셀프호스팅 달성!)
1. **Stage 0 → Stage 1:** Rust `bin/cibal`로 `selfhost/main.cib`를 빌드해 **`cibal1`** 바이너리 생성
2. **Stage 1 → Stage 2:** **`cibal1`**으로 `selfhost/main.cib`를 다시 빌드해 **`cibal2`** 바이너리 생성
3. **Stage 2 → Stage 3 (고정점 검증):** **`cibal2`**로 `selfhost/main.cib`를 빌드해 **`cibal3`** 생성 후, **Stage 2와 Stage 3가 생성한 `.h`/`.cpp` 출력이 바이트 단위로 동일한지(`diff`) 검증**

### Phase 6 — 패리티 확장 & 도구 포팅 (선택)
- `trait`/`where`, `@realtime` 체커, `Span<T>` 탈출 분석
- `fmt`, `pkg`, `lsp` 포팅
- CI에 Stage 1/2 부트스트랩 검증 잡 추가

---

## 4. 권장 시작 전략 (요약)

가장 빠르고 안전한 경로는 **"언어에 `Box<T>`나 복잡한 제네릭 `HashMap<K, V>`를 급하게 넣는 것"이 아니라**:
1. **Arena 인덱스(`Vec<T>` + `i32` ID)** + **`StrMapI32`** 조합으로 기존 Cibal 문법만으로 AST와 심볼 테이블을 표현하고,
2. **`core.env` CLI 인자 + `core.proc` 실행기 + 코드젠 버그 2건**만 먼저 해결한 뒤,
3. **`selfhost/`에서 최소 서브셋 컴파일러(Phase 2~4)**를 먼저 부트스트랩하는 것입니다.
