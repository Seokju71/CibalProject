# 컴파일 테스트 케이스 목록 (TESTS.md)

* **언어 이름:** `Cibal` (**C**++-based **I**ntuitive **B**orrow-**A**ware **L**anguage)
* **파일 확장자:** `.cib`
* **타겟 환경:** C++11 표준 환경 (LP64 ABI, `-std=c++11`)
* **Version:** `0.1`
* **기준 명세:** `SPEC.md` v0.3 (§12 변경 이력 포함)
* **출처:** `SPEC_REVIEW.md` §6 "권장 추가 테스트"를 v0.3 규칙 기준으로 확장
* **픽스처 위치:** `examples/pass/` (29개) · `examples/fail/` (24개)
* **적용 단계:** Roadmap 단계 2~5(진단 테스트) + 단계 7(pass 컴파일 테스트)

## 1. 규약

1. **fail 파일 = 오류 1개**. "첫 오류에서 중단" 원칙(SPEC §8.2) 때문에, 각 fail 파일은 **정확히 하나의 기대 진단**만 반환해야 한다. 추가 오류가 먼저 나오면 테스트는 **실패**로 처리한다.
2. 모든 fail 파일은 나머지 코드가 유효해야 한다(원인이 테스트 대상 진단에 한정되도록). 단, `fail_main_omit`은 예외 — `main` 자체가 테스트 대상이다.
3. **pass 파일**은 트랜스파일 후 생성 `.h`/`.cpp`를 타겟 컴파일러(`clang++ -std=c++11 -c`, 또는 호환 환경의 `g++ -std=c++11 -c`)로 검증한다 (단계 7).
4. 각 파일 첫 줄 주석에 기대 진단 코드와 근거가 적혀 있다.
5. 검증 순서(SPEC §8.2): 렉서 → 파서 → 이름/타입 → 소유권 → 코드 생성 → 타겟 컴파일.
6. Cibal 파일(`.cib`)의 주석은 `//` 한 줄 주석만 사용한다 (SPEC §2).

## 2. PASS 케이스 (생성 코드 컴파일 성공)

| 파일 | 검증 내용 | 근거 |
|---|---|---|
| `pass_basic` | `let`/`var`·대입·`brw`/`mut` 빌림·`as` 캐스트 | SPEC §3·§7 |
| `pass_literals` | contextual typing (`i64`/`u8`/`i8`/`f32` 기대 타입), `1.5 as i32` | SPEC §2, 검토 P1-7 |
| `pass_mov` | `var` 소유 이동 | SPEC §7, 검토 P0-2 |
| `pass_optional` | **const lvalue를 `some`/`if let mut`으로 사용** (검토 §6 1번 테스트) | SPEC §7, 검토 P0-1 |
| `pass_result` | `ok`/`err` 생성, **빌림 `e`를 `err e`로 복사 반환** (검토 §6 5번 테스트) | SPEC §7, 검토 P0-1 |
| `pass_struct` | 상속·리터럴 순서 재배열·`super.` 호출 | SPEC §6 |
| `pass_moveonly` | 이동 전용 struct 생성·**이동 대입** `b = mov a` (검토 §6 2번 테스트) | SPEC §6·§7, 검토 P0-3 |
| `pass_copy_struct` | `@copy` struct의 `T?`/`Result` 필드 | SPEC §6, 검토 P0-3 |
| `pass_loop` | `while`/`for`·`break`/`continue` | SPEC §5 |
| `pass_i8` | `i8` 산술 + 생성 시 `static_cast` 래핑 | SPEC §2·§8, 검토 P1-7 |
| `pass_impl` | **impl 메서드의 `.h` 선언 / `.cpp` `이름::메서드` 정의** (검토 §6 4번 테스트) | SPEC §6, 검토 P0-4 |
| `pass_borrow` | `brw` 다중 빌림 허용 | SPEC §7 배타 규칙 |
| `pass_orelse_defer` | `orelse` 폴백·`orelse return/continue`, `defer` LIFO, `let _` 폐기 | SPEC §13·§16 |
| `pass_ops_enum` | `x in 0..n`, `**` 우결합/실수 거듭제곱, `.Variant` 점-enum 축약 | SPEC §14 |
| `pass_match` | `match` 문장·식 (`Result`·`T?`·`enum`) | SPEC §15·§16 |
| `pass_sys_generic` | `@link`, `@cfg(linux)`, `@raw(out x)` 복귀, 제네릭 `where` 절 | SPEC §15·§16 |
| `pass_string` | `str` 내용 비교/`len`, 이동 전용 `String`, `try_from`/`try_push_str`, OOM 핸들러 훅 | SPEC §17 |
| `pass_print_fmt` | 무힙 `print`/`println` 보간 + `f"..."` 소유 `String` 보간 (`%%`/`{{}}`) | SPEC §18 |
| `pass_vec` | 이동 전용 동적 배열 `Vec<i32>` / `Vec<String>` (`push`/`try_push`/`pop`/`mov`) | SPEC §21 |
| `pass_trait` | 최소 정적 트레이트 (`trait`, `impl Trait for Type`, `where T: Trait`) | SPEC §23 |
| `pass_move_payload` | 이동 전용 struct의 `T?` payload 허용 (`fail_move_payload` 전환) | 결정 반영 |
| `pass_foreach` | `for x in` 고정 배열(`[N]T`)·`Vec<T>`·배열 리터럴·와일드카드 순회 | v1.4 |
| `pass_realtime` | `@realtime` 함수, `brw String` 읽기, `@raw` 탈출구, 디버그 `CB_RTGuard` | v1.5 |
| `pass_let_else_err` | `let v = f() else err e { return err ...; };` 에러 변환 이탈 | v1.8 |
| `pass_span` | `Span<T>` 뷰, `as_span()`, `slice()`, `@realtime` 제자리 버퍼 처리 | v1.9 |
| `pass_tagged_enum` | 페이로드 있는 `enum`(Tagged Union) + `match` 바인딩 (무STL C++11) | v2.0 |
| `pass_default_params` | 함수 기본 매개변수 (헤더 기본 인자 방출) | v2.1 |
| `pass_tuple` | 튜플 타입 `(A, B)`, 리터럴, `let (a, b)` 구조분해 | v2.1 |
| `pass_lambda` | C++11 람다/클로저 (식·블록 `if`/`for`·무인자·캡처) | v2.1·v2.2 |

추가 검증 항목(단계 7에서 pass 파일별로):

- **정수 폭 `static_assert`** (검토 §6 7번): 생성 `.h` 상단의 `static_assert(sizeof(int) == 4)` 등 3줄이 포함되고 통과 — 검토 P1-10
- **파일 생성 규칙** (검토 P2-11): include guard, `.cpp`의 `.h` include, 자식 `.h`의 부모 헤더 include, 템플릿 1회 삽입

## 3. FAIL 케이스 (기대 진단)

| 파일 | 기대 코드 | 단계 | 검증 내용 |
|---|---|---|---|
| `fail_let_mov` | `E3007` | 4 | `let`(const T)에 `mov` 거부 — **검토 §6 3번 테스트**, P0-2 |
| `fail_mov_expr` | `E3007` | 4 | 값 식에 `mov` 거부 |
| `fail_let_reassign` | `E3002` | 3 | `let` 재대입 |
| `fail_use_after_move` | `E3006` | 4 | 이동 후 재사용 |
| `fail_branch_merge` | `E3006` | 4 | 분기 보수적 합류 — **검토 §6 6번 테스트**, P1-9 |
| `fail_loop_merge` | `E3006` | 4 | 루프 보수적 합류 — **검토 §6 6번 테스트**, P1-9 |
| `fail_copy_moveonly_field` | `E2007` | 5 | `@copy`에 이동 전용 필드 |
| `fail_borrow_assign` | `E3008` | 4 | 빌림 중 대입 |
| `fail_mut_exclusive` | `E3005` | 4 | `mut` 빌림 배타 위반 |
| `fail_literal_overflow` | `E2010` | 3 | 리터럴이 `i8` 범위 초과, P1-7 |
| `fail_range_type` | `E2011` | 3 | range 끝점이 `i64`, P1-7 |
| `fail_implicit_conv` | `E2001` | 3 | 암묵 변환 없음 |
| `fail_cast_struct` | `E2008` | 3 | struct 캐스트 거부 |
| `fail_unknown_type` | `E2012` | 3 | 알 수 없는 타입 |
| `fail_dup_def` | `E1005` | 3 | 최상위 중복 정의 |
| `fail_main_omit` | `E1004` | 3 | `main` 반환 타입 생략 |
| `fail_iflet_nonoptional` | `E2004` | 5 | `if let` 대상이 `T?`가 아님 |
| `fail_iflet_ok_nonresult` | `E2006` | 5 | `if let ok` 대상이 `Result`가 아님 |
| `fail_result_omit` | `E2009` | 5 | `Result` 필드 초기화 생략, P0-5 |
| `fail_method_field_conflict` | `E4004` | 3 | 메서드-필드 이름 충돌, P0-4 |
| `fail_super_missing` | `E4003` | 3 | 직계 부모에 없는 `super.` |
| `fail_cyclic` | `E4001` | 3 | 순환 상속 |
| `fail_nonbool_cond` | `E2002` | 3 | `bool`이 아닌 조건 |
| `fail_shadow` | `E3001` | 3 | 매개변수-바인딩 섀도잉 |

## 4. 미결 항목 정리 결과 (전부 확정 완료)

1. ~~**중복 필드 진단 코드**~~ → **확정**: `E1005` 적용 (`types.rs` 구현·검증 완료: `duplicate field '...' in '...'`).
2. ~~**섀도잉 범위**~~ → **확정**: 동일/상위 스코프 중복 `E3001`, 형제 블록 허용 (`SPEC.md` §7).
3. ~~**`@copy` 필드의 기본값**~~ → **확정**: `T? = nil`, `Result<T, E> = ok 0` 선언 기본값 허용 (단, `Result` 필드는 리터럴 초기화 생략 시 `E2009` 유지).
4. ~~**`destroy` 안에서의 필드 `mov` 금지 여부**~~ → **확정**: `destroy` 본문 내 필드 `mov` 금지 (`SPEC.md` §6).
5. ~~**상속 시 소멸 순서 명시**~~ → **확정**: C++11 기본(`~Child()` → `~Parent()` 역순) 명시 (`SPEC.md` §6).
6. ~~**`fail_move_payload`(`E2013`) 전환**~~ → **확정**: `examples/pass/pass_move_payload.cib`로 전환 및 `examples/fail/fail_move_payload.cib` 제거 완료.

> 참고: 금지 예시 중 실제로 컴파일이 거부되지 않는 항목은 규칙이 아니라 권고로 분류한다.

## 5. v2.2~v2.5 추가 단위 테스트 및 데모 검증

- `cargo test` 총 **59/59 통과** (기존 49 + v2.2 5 + v2.4 4 + v2.5 1):
  - `check::ownership::tests::rejects_span_invalidation_e3008` (`push`/`try_push`/`clear`/`pop`/`mov`/`slice_push` 거부 + 스코프 종료 후 허용)
  - `check::ownership::tests::rejects_span_escape_lifetime_e3008` (`struct` 직접/옵셔널/배열 필드, 지역 `Vec`/`[N]T`/슬라이스/값 소유 매개변수 반환, 내부→외부 스코프 대입 거부 + 유효 반환/동일 스코프 재대입 허용)
  - `check::ownership::tests::rejects_enum_span_and_interproc_borrow_chain_e3008` (`enum` 페이로드 `Span`, `get_view`/`outer_view`/`id_span`/다중 인자 `pick` 체인 거부 + 스코프 종료 후 허용)
  - `check::ownership::tests::rejects_destroy_move_and_self_reassign` (`destroy` 내 `mov self.field`/`mov self`/분기 내 `mov`/`@raw(mov self)` `E1002`/`self = ...` `E3002`)
  - `check::ownership::tests::rejects_impl_method_and_imported_span_invalidation_e3008` (`impl` 메서드 `self`/인자 `Span` 체인 및 `set_imported_span_ret_params` 모듈 경계 `E3008`)
  - `codegen::tests::v23_combinatorial_edge_cases_and_let_moveonly_return_e3007` (`let` 이동 전용 `return` `E3007`, 중첩 이동 전용 `struct`+`Vec<String>`+`Optional`/`Result`+상속 역순 소멸+`match`+`defer`를 `clang++ -std=c++11 -Wall -Wextra -Werror` 컴파일·실행)
  - `codegen::tests::v23_impl_calls_same_name_free_fn` (`impl` 메서드 내 동명 자유 함수 `::fn` 호출을 `clang++ -std=c++11 -Wall -Wextra -Werror` 컴파일·실행)
  - `codegen::tests::v25_u64_or_guard_box_hashmap` (`u64` 풀 범위 리터럴, OR 패턴·매치 가드, 무STL `Box<T>`, 제네릭 `HashMap<K, V>`를 `clang++ -std=c++11 -Wall -Wextra -Werror` 컴파일·실행)
  - `lsp::tests::lsp_json_roundtrip_and_diagnostics` (JSON 파싱, 실시간 진단 `E3008`, 심볼/단어 조회)
  - `pkg::tests::parses_manifest_and_dependencies` (`cibal.toml` `[package]`·`[dependencies]` 파싱)
- 통합 데모 및 코어 검증:
  - `lib/core/` 16모듈(`fs`, `path`, `proc`, `time`, `thread`, `atomic`, `ringbuf`, `arena`, `dsp`, `math`, `rand`, `io`, `strutil`, `map`, `set` + `import core.env`) `cibal check`/`build`/`clang++ -std=c++11` 통과
  - `examples/realtime_demo.cib` (`core.{atomic,ringbuf,arena,dsp}` + `vendor.sdl2` 링크 및 실행 통과, `expr_id` 전환 후 경고 0개)
  - `examples/audio_callback_demo.cib` (`core.{thread,atomic,ringbuf,dsp}` + 실제 `SDL_OpenAudioDevice` 콜백 실행 통과)
- `cibal init` + 로컬 경로 의존성(`helper/src/lib.cib`) + 인자 없는 `cibal run` 스모크 테스트 통과 (`pkg_ok=42`)
- `cibal lsp` stdio 스모크 테스트: `initialize` → `shutdown` → `exit` (`exit: 0`)