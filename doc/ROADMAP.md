# Cibal → C++11 트랜스파일러 구현 로드맵 (ROADMAP.md)

* **언어 이름:** `Cibal` (**C**++-based **I**ntuitive **B**orrow-**A**ware **L**anguage)
* **파일 확장자:** `.cib`
* **타겟 환경:** C++11 표준 환경 (LP64 ABI, `-std=c++11`)
* **최우선 목표:** C++11의 장점(RAII·값 의미·정적 바인딩·템플릿) 최대 활용 + 문법적 편의성·소유권 안전성 확보
* **Version:** `0.1`
* **기준 명세:** `doc/SPEC.md` (v0.3 + v0.4~v2.2 확장 반영)
* **구현 언어:** Rust (edition 2021, 외부 크레이트 없음)
* **현재 위치:** 단계 0~7 + v0.4~v2.5 전체 완료 (`cargo test` 59/59 통과, `bin/cibal` 릴리스 빌드 완료, `cibal-0.11.0.vsix` 패키징 완료)

---

## 1. 목표·구조·핵심 규칙

**목표 1줄**
> SPEC.md v0.3의 확정 규칙을 모두 만족하는 Rust 기반 Cibal→C++11 트랜스파일러를 단계별로 구현하고, 타겟 C++11 컴파일러 검증까지 통과시킨다.

**전체 구조**
1. 기반 골격·Lexer → AST → Parser → 의미 검증 → C++11 생성 → 타겟 컴파일러 검증
2. 각 단계는 **완료 기준(테스트 + 진단 코드)**을 먼저 정하고, 통과해야 다음 단계로 넘어간다
3. 의존성 순서를 고정한다: 입력 → 내부 표현 → 검증 → 출력 (역순 구현 없음)
4. 아직 구현하지 않은 확정 기능은 조용히 건너뛰지 않고 보류 진단으로 드러낸다

**핵심 규칙**
- **SPEC.md 우선**: 구현과 충돌하면 코드가 아니라 SPEC.md를 먼저 수정한다
- **첫 오류 중단**: 모든 단계는 `Diagnostic` 하나를 반환하고 즉시 멈춘다 (`SPEC.md` §8.2)
- **검증 후 생성**: AST 검증을 통과한 트리만 코드 생성기로 넘긴다
- **`strict11` 순수성**: 생성 코드는 C++11 표준과 `strict11` 프로파일을 벗어나지 않는다
- **단위 테스트 동반**: 단계마다 정상 예제 + 금지 예제를 `cargo test`에 추가한다
- **작업 규칙 (검증·변경 관리)**:
  - 항목을 고치기 전에 코드와 재현 예제로 문제가 실제로 있는지 먼저 확인한다
  - 체커 변경에는 허용(✓)·거부(✗) 골든 테스트를, 코드젠 변경에는 컴파일·실행 테스트를 함께 추가한다
  - 새 진단 코드는 기존 코드(`SPEC.md` §8.2)와 겹치지 않게 정하고, 기존 예제를 깨뜨리거나 새 문법을 도입하는 변경은 설계안을 제시해 사용자 승인을 먼저 받는다
  - 문서 버전·예제·진단 코드·픽스처 개수의 정합성을 단계마다 점검하고, 실행하지 못한 검증은 **"미검증"**으로 명시한다
  - **감사 3단계 (`감사 → 결정 → 반영`)**: 명세와 구현의 빈틈은 `규정됨 / 구현에만 있음 / 둘 다 없음 / 충돌` 4가지로 분류(위험도: 높음/중간/낮음)하고, **"둘 다 없음"·"충돌"은 사람이 결정한 뒤에만** 명세에 반영한다 (감사 중 명세 수정 금지)
  - **금지 예시 검증 기준**: 실제로 컴파일이 거부되지 않는 금지 예시는 규칙이 아니라 권고로 표시한다
  - 단계별 보고 형식: `재현 결과 / 변경 내용 / 추가한 테스트 / 남은 한계 / 승인이 필요한 결정`

---

## 2. 단계별 큰 틀

| 단계 | 산출물 | 완료 기준 | 관련 진단 |
|---|---|---|---|
| **0. 골격·Lexer** | `Cargo.toml`, `src/main.rs`, `src/diag.rs`, `src/lexer.rs` | §2 렉서 세부 통과, `파일:줄:컬럼: error[E1001]` 형식, `cargo test` 통과 | `E1001`, `E9001` |
| **1. AST** | `src/ast.rs` | §8.1의 모든 Cibal 구문(`destroy`·`const`·`@raw` 포함)을 표현하는 `enum`, 위치 정보 포함 | — |
| **2. Parser** | `src/parser.rs` | §2~§6 문법 파싱, **EBNF ↔ 파서 전수 대조**, 비교 체이닝·식 안 대입·본문 `{}` 누락 거부 | `E1002`, `E1004` |
| **3. 기본 의미 검증** | `src/check/types.rs` | 타입 추론·암묵 변환 금지·contextual literal typing·`as` 캐스트 범위·`strict11`·`main`·상속 순환/단일·`super.` 직계 | `E1003`, `E1005`, `E2001`~`E2003`, `E2008`, `E2010`~`E2012`, `E4001`, `E4003`, `E4004` |
| **4. 소유권·빌림 검증** | `src/check/ownership.rs` | 배타·렉시컬 수명·상태 전이 표·`Moved` 영구 종료·`mov` 대상(`var` 전용)·분기/루프 보수적 수렴 | `E3001`~`E3008` |
| **5. nil·Result·좁힘** | `src/check/optional.rs` | `T?`·`Result<T,E>` 값 타입·payload 복사 한정 제약, `some`/`nil`·`ok`/`err`, `if let` 빌림 좁힘, `@copy` 전파 | `E2004`~`E2007`, `E2009`, `E2013` |
| **6. 코드 생성** | `src/codegen/` | `.h`/`.cpp` 분리(include guard·부모 헤더 include), 공통 템플릿(`Optional`/`Result`/`ErrTag`), 생성자 초기화 리스트·`destroy` 소멸자(Rule of 5), `constexpr`·`nullptr`·`auto` 활용, `impl` 메서드(`이름::메서드`), `@raw` 즉시 실행 C++11 람다, 이항식 괄호, `i8`/`i16` 캐스팅 래핑, 리터럴 접미사, `CB_` 이스케이프 | — |
| **7. 타겟 검증·회귀** | `examples/`, 통합 테스트 | 생성 코드를 타겟 C++11 컴파일러로 컴파일, §9 체크리스트 전 항목 통과 | `E9002` |

> 각 단계의 **세부 체크리스트·테스트 케이스 목록**은 §1 큰 구조 승인 후 채운다.

---

## 3. 현재 상태

- **완료(코드)**: 단계 0~6 전체 구현 완료 (`Cargo.toml`, `diag.rs`, `lexer.rs`, `ast.rs`, `parser.rs`, `check/{types,ownership,optional}.rs`, `codegen/mod.rs`, `main.rs` CLI End-to-End)
- **완료(픽스처)**: `examples/pass/` 29개·`examples/fail/` 24개 (`.cib`) — 기대 결과는 `TESTS.md` 참조
- **검증 상태**: `cargo test` 48/48 통과 (`pass_*` 23개 + 신규 기능 + v0.4~v1.5 런타임 실행 `clang++ -std=c++11` 검증 성공)
- **완료(v0.4-1)**: `let _ = expr;`, 경고 체계(`W2001`·`W2002`), `orelse` 기본값 폴백, `defer` 문장(무STL C++11 `CB_Defer<F>` LIFO 가드)
- **완료(v0.4-2)**: `x in 0..n` 범위 멤버십, `**` 거듭제곱(우결합, 정수 `cb_pow_i` / 실수 `std::pow`), `.Variant` 점-enum 축약
- **완료(v0.4-3)**: `match` 문장, `@raw(out x)` 캡처 모드, `@link("...")`·`@cfg(...)`, 함수 인자 기대 타입 전파
- **완료(v0.5)**: `match` 식, 제네릭 `where` 제약 절(타입 파라미터 치환 포함), `W2003` 도달 불가 코드 경고, `orelse return/break/continue` 직선형 분기
- **완료(v0.6)**: B안 메모리 할당 런타임(`malloc`/`realloc`/`free`, 기본 `abort` + `try_*` `Result<T, AllocErr>` + `cb_set_oom_handler` 훅), `str` 내용 비교(`cb_str_eq`)·`.len()`, 이동 전용 `String`(Rule of 5)
- **완료(v0.7)**: 무힙 `print`/`println` 보간(`printf`), 명시적 소유 `f"..."` 보간(2-pass `snprintf` → `String`), 일반 함수 `s.as_str()` 명시 유지
- **완료(v0.8)**: 함수 매개변수 `brw` 디폴트(`struct`·`String` 등 → `const T&`), 이동 전용 로컬 바인딩/대입 `mov` 명시 강제(`E3007`), 숫자 리터럴 밑줄 접미사(`1_000_i64`, `0.5_f32`)
- **완료(v0.9)**: 복합 대입 연산자(`+=`~`>>=`), `cibal check/build/run` CLI 서브커맨드, `for i in 0..=n` 및 `for _ in 0..n`
- **완료(v1.0-alpha)**: 친절한 에러 메시지(소스 줄 + `^` 캐럿 표시), 이동 전용 동적 배열 `Vec<T>`(무STL C++11, `push`/`try_push`/`pop`/`clear`/`v[i]`)
- **완료(v1.1)**: 단독 `{ ... }` 스코프 블록(`Stmt::Block`), 상위 스코프 섀도잉 금지(`E3001`, 형제 블록 허용), `W2003` 블록 종료 전파
- **완료(v1.2)**: 최소 정적 트레이트(`trait`, `impl Trait for Type`, `where T: Trait` 메서드/구현 검증, C++11 오버헤드 0)
- **완료(v1.3)**: 모듈 시스템(`1파일 = 1모듈`, `pub` 공개 제어, `import mod` / `as` / `{ a, b }`, 순환 `import` `E4001` 차단, `cibal build/run` 전이적 자동 빌드·링크, `#ifndef CB_RT_*` 런타임 중복 방지, `lib/{core,user,vendor}` 자동 탐색)
- **완료(v1.4)**:
  - VS Code 확장 `vscode-cibal/cibal-0.8.1.vsix` 재패키징 (`trait` 선언 하이라이팅·최신 `bin/cibal` 탐색 반영)
  - `lib/core/fs.cib`·`lib/core/time.cib` 표준 C API 래퍼 작성 (`cb_mod_<leaf>` C++ 네임스페이스 접두어로 `<time.h>` 등 C 표준 심볼 충돌 방지)
  - `for x in arr` 고정 배열(`[N]T`)·`Vec<T>`·배열 리터럴 순회(`Stmt::ForEach`, `Array::len()` 추가)
  - `cibal fmt [--check|--stdout] <file.cib>` 자동 포매터(`src/fmt.rs`, 주석·문자열·`@raw` 보존)
  - 진단 `help:` 힌트 강화 (`src/diag.rs` `Diagnostic::help_hint()` — 주요 에러·경고 17종)
- **완료(도구·정리)**:
  - 프로젝트 구조 정리: `assets/`, `bin/cibal`(release 1.4MB), `doc/`(`SPEC`·`ROADMAP`·`TESTS`·`CHEATSHEET`), `examples/`(`pass` 29·`fail` 24·`modules` 3), `lib/`(`core`/`user`/`vendor`), `transpiler/`, `vscode-cibal/`
  - VS Code 확장 `cibal-0.9.0.vsix`: 문법 하이라이팅(`@realtime`·`Span`·`test`·`assert`·`pub`·`trait`·`Vec`·`..=`·복합대입 포함), macOS 스쿼클 아이콘(`assets/cibal-icon-*.png`), 실시간 진단(`cibal check`), **▶ Run** 버튼(`bin/cibal` 최우선 탐색)
- **완료(미결 항목 정리)**: `TESTS.md` §4 전체 확정 — 중복 필드 진단(`E1005`), `@copy` 기본값(`T? = nil`, `Result = ok 0` 허용 + 리터럴 `E2009` 유지), `fail_move_payload.cib` → `examples/pass/pass_move_payload.cib` 전환 완료
- **완료(코어 라이브러리 확장)**: `lib/core/` 6개 모듈 완비 (`fs`, `time`, `math`, `env`, `io`, `strutil`) + 임포트 모듈 함수 반환 타입 코드젠 전달(`Codegen::set_imported_fn_rets`) 수정
- **완료(크로스 플랫폼 1·2단계)**:
  - `lib/core/{fs,time,env}.cib` `@raw`에 Windows(`#ifdef _WIN32`) 및 구형 macOS(`<10.12` `gettimeofday`/`mach_absolute_time`) 분기 추가
  - `cibal run`에서 `@link("...")` 자동 `-l<lib>` 전달 및 Windows `.exe` 확장자 처리
  - `<stdint.h>` 고정 폭 타입(`i64`→`int64_t`, `u64`→`uint64_t`, `isize`→`intptr_t`, `usize`→`uintptr_t`)·`0LL`/`0ULL`·`%lld`/`%llu`·`static_assert` 전환으로 LP64/LLP64(Windows x64) 양립
- **완료(v1.5 `@realtime`)**:
  - `@realtime fn` / `@realtime` 메서드 문법 및 `RealtimeChecker` 패스 추가 (`transpiler/src/check/realtime.rs`)
  - `E5001`(힙 할당 금지: `f"..."`, `String.from`/`try_from`, `Vec.new`, `push*`), `E5002`(암묵적 힙 해제 금지: 힙 소유 타입의 로컬 바인딩·재대입·소유 매개변수, `brw`/`mut` 빌림 허용), `E5003`(비실시간 함수/메서드·`print`/`println` 호출 금지)
  - `@raw` 블록은 검사하지 않는 탈출구 계약 유지 + 모듈 간 `pub @realtime fn` 전파 지원
  - 디버그 빌드 전용 `CB_RTGuard` 런타임 가드 추가 (`#ifndef NDEBUG` 시 `thread_local int` 깊이로 `String::reserve`/`Vec::grow` 오할당 시 즉시 `abort()`, `-DNDEBUG` 시 0 오버헤드)
  - `examples/pass/pass_foreach.cib`, `examples/pass/pass_realtime.cib` 정식 회귀 픽스처 추가
- **완료(v2.2 안정화·코어·LSP)**:
  - **`Span<T>` 뷰 무효화 정적 차단 (`E3008`)**: `BorrowEntry::span_owner`로 `as_span()` 및 파생 `.slice()`의 원본 경로를 스코프 수명 동안 추적해 `push`/`try_push`/`clear`/`pop`/`mov`/`=` 차단
  - **`Span<T>` 탈출·라이프타임 분석 (`E3008`)**: `struct` 필드·`enum` 페이로드 내 `Span` 저장 금지, 지역 변수·값 소유 매개변수 기반 `Span` 반환 금지, 내부→외부 스코프 대입 금지, 함수 간 `brw`/`Span` 반환 출처 체인(`fn_span_ret_params`, 다중 출처 추적) 구현
  - **크로스 플랫폼 CI 워크플로**: `.github/workflows/ci.yml` 추가 (`ubuntu-latest`/`windows-latest`/`macos-latest`, macOS `<10.12` `-mmacosx-version-min=10.11` 컴파일 확인 포함) 및 `lib/core/fs.cib` LLP64 `uintptr_t` 캐스트 수정 (실제 Windows/macOS 러너 실행은 **미검증**)
  - **실시간/동시성 코어 확장 + 실바인딩**: `lib/core/{atomic,ringbuf,arena}.cib` (무STL `@realtime` `AtomicI32`/`AtomicU64`, 256슬롯 SPSC `RingBufferF32`, 4096B `ScratchArena`), `lib/vendor/sdl2.cib` (`@link("SDL2")`), `examples/realtime_demo.cib` 실행 검증 완료
  - **람다 블록 제어문 코드젠**: `emit_lambda_stmt`로 람다 본문 내 `if`/`else`, `for`(`..`/`..=`), `for..in`, `while`, `break`/`continue`, `let _`, 블록 중첩 생성 지원 (`examples/pass/pass_lambda.cib` 확장)
  - **`cibal lsp` 서버**: 외부 크레이트 0개 stdio JSON-RPC 2.0 서버 (`transpiler/src/lsp.rs`) — 실시간 진단(`help_hint` 포함), `formatting`, `hover`, `definition`, `completion`
  - **코드젠 모듈 분할**: `transpiler/src/codegen/mod.rs`(4,432줄) → `mod.rs`(2,038) / `expr.rs`(784) / `stmt.rs`(699) / `types.rs`(467) / `header.rs`(352) 분할 + 중복 `emit_lambda_stmt` 제거(`ExprKind::Lambda`가 `self.emit_stmts` 직접 재사용)
  - **스레드·뮤텍스·조건변수**: `lib/core/thread.cib` (`ThreadHandle`, `Mutex`, `CondVar`, POSIX `pthread` / Win32 분기, `@link("pthread")`)
  - **실제 오디오 콜백 샘플**: `examples/audio_callback_demo.cib` (`core.{thread,atomic,ringbuf,dsp}` + `vendor.sdl2` 실제 `SDL_OpenAudioDevice` 440Hz 사인파 콜백, `SDL_AUDIODRIVER=dummy` 헤드리스 실행 확인; CLAP은 `/usr/include/clap` 미설치로 미구현)
  - **패키지·의존성 관리**: `transpiler/src/pkg.rs` (`cibal init <dir>`, `cibal.toml` 매니페스트, 로컬 경로 `[dependencies]`, `src/lib.cib` 스템 매핑, 인자 생략 시 `entry` 자동 실행)
  - **VS Code 확장 `cibal-0.11.0.vsix`**: 외부 `node_modules` 없는 내장 stdio JSON-RPC 2.0 `CibalLspClient`로 `cibal lsp` 직접 연동 (실시간 `didChange` 진단, `hover`, `definition`, `completion`, `formatting`, `cibal.enableLsp` 설정, 실패 시 `cibal check` 자동 폴백) + `cibal.test`/`cibal.fmt`/신규 코어 타입 하이라이팅/Windows `bin/cibal.exe` 탐색 지원
- **완료(v2.3 FFI·`@raw` 감축·가독성·모듈)**:
  - **C FFI 확장**: `@header("...")`, `extern type`(전역 `::Name*`), `extern struct`(`::Name{...}` 초기화 + `extern fn`의 `brw`/`mut` 자동 `&(...)` 포인터 전달), `extern fn` / `@realtime extern fn`
  - **`@raw` 대폭 감축**: `core/{arena,math,dsp}.cib` **0개**, `core/strutil.cib` **2개**, `vendor/sdl2.cib` 윈도우·렌더러·`SDL_Rect` 순수 Cibal 전환, **`examples/{gui_demo,audio_callback_demo,realtime_demo}.cib` 전부 `@raw` 0개**
  - **언어 편의성·버그 수정**: `str` 바이트 인덱싱(`s[i] -> u8`), `orelse` 이동 전용(`String?`/`Vec<T>?`) 무복사 이동 수정, `cibal clean` 임시 폴더 정리 명령 추가
  - **Swift 스타일 가독성 & 모듈 시스템**: 선택적 이름 있는 인자(`f(x: 20, y: 68)`), `import mod;` 기본 전체 개방 + `mod.*` 네임스페이스 동시 유지, `import mod { * };`, 심볼 별칭 `import mod { orig as alias };`, 크로스 모듈 `impl` 메서드·`pub struct` 필드(`set_imported_structs`)·인자 라벨 전파, 임포트 2패스 등록(`HashMap` 순서 버그 해결)
  - **`vendor.sdl2` 2D GUI & 오디오 캡슐화**: `Color`/`Rect`, `impl Window`/`impl Renderer`, `AudioSine`(`open_audio_sine`/`close_audio_sine`), `core.thread`의 `TaskHandle`(`spawn_sum_task`/`task_join`)
  - **보일러플레이트 감축 5종**: 필드명 단축(`Rect { x, y, w, h }`), 기본값 빈 리터럴(`RingBufferF32 {}`), 그룹 임포트(`import core.{atomic, ringbuf, arena, dsp};`), 크로스 모듈 `impl` 메서드 반환 타입 추론(`method_rets`), 코어 모듈 `impl` 메서드화 + 크로스 모듈 `@realtime` 메서드 전파(`set_imported_realtime_methods`)
  - **루트 `README.md` 작성**
- **진행(v2.3.1 `vendor.sdl2` 정리)**: `version_major()`의 `@raw` 제거(`extern struct SDL_version` + `SDL_GetVersion`), 매직 넘버 상수화, 자유 함수 래퍼 메서드 위임 정리, 섹션 주석 정비 (남은 `@raw`: `poll_should_quit`의 `SDL_Event` union, `open_audio_sine` 등 오디오 콜백 컨텍스트)
- **완료(v2.4 코어 확충 · 소유권 강화 · 코드젠 정확성)**:
  - **`lib/core/` 16모듈 확충**: `strutil` 확장(`split`/`join`/`replace`/`slice`/`find_last`/`repeat`/`trim_start`/`trim_end`/`is_empty`), `fs` 확장(`read_bytes`/`write_bytes`/`is_dir`/`is_file`/`make_dir`/`rename_file`), `path`(신규, `@raw` 0개, `base_name` 충돌 회피), `math` 확장(`i32`/`f32`/`asin`/`acos`/`atan`/`atan2`/`log2`/`log10`/`lerp`/`deg_to_rad`/`rad_to_deg`), `time` 확장(`monotonic_us`/`monotonic_ns`), `rand`(신규 `@realtime` `xorshift64`, `@raw` 0개), `map`(`StrMapI64`/`StrMapI32`/`I64MapI64`, `@raw` 0개), `set`(`StrSet`/`I64Set`, `@raw` 0개), `env` CLI 인자(`args`/`args_count`/`arg`), `proc`(신규 `run_cmd`)
  - **소유권·`Span`·`destroy` 강화**: `destroy` 내 `mov self`/`mov self.<field>`(`E3007`)·`self = ...`(`E3002`) 차단, `impl` 메서드 `Span<T>` 반환 출처 체인(`method_span_ret_params`), 모듈 경계 `OwnershipChecker::set_imported_span_ret_params` 전파
  - **코드젠 정확성 & `Expr.id` 기반 타입 전달**: 이동 전용 필드 `struct` 생성자 `static_cast<T&&>(nm)`, `impl` 내부 `self` 타입 추론 수정, `impl` 내 동명 자유 함수 호출 `::(cb_mod_<ns>::)fn` 한정, `let` 이동 전용 `return` 조기 차단(`E3007`), `Expr.id: u32` 도입 + `split_interp` ID 카운터 공유 + `TypeChecker` `expr_types` → `Codegen` 전달
  - **문서**: `doc/SELF_HOSTING.md`(셀프호스팅 로드맵 & 갭 분석) 추가, `lib/core/README.md`·`CHEATSHEET.md`·`TESTS.md`·`README.md`·`ci.yml` 동기화
- **완료(v2.5 `u64` · OR/가드 매칭 · `Box<T>` · 제네릭 `HashMap<K, V>`)**:
  - **v2.5-1**: `Token::Int(i128)` / `ExprKind::Int(i128)` + `{}ULL`로 **`u64` 풀 범위 리터럴(`> i64::MAX`)** 지원 (`core.{rand,map,set}` 표준 64비트 상수 적용)
  - **v2.5-2**: `match` 문장/식의 **OR 패턴(`p1 | p2`)** 및 **매치 가드(`if cond`, `E2002`)** 지원 (바인딩 가드는 C++11 람다 평가)
  - **v2.5-3**: 무STL **이동 전용 `Box<T>`** 힙 스마트 포인터(`Box.new`/`b.get()`, `#ifndef CB_RT_BOX`, `@realtime` `E5001`/`E5002` 차단)
  - **v2.5-4**: 무STL **제네릭 `HashMap<K, V>`** (`HashMap.new()`, `set`/`get`/`contains`/`remove`/`len`/`cap`/`is_empty`/`clear`, `cb_hash_key`/`cb_eq_key` 특수화, 부하율 0.7 리해싱, `@realtime` 차단)
- **다음 단계 (우선순위 순 — v2.6+ 백로그)**:

  | 순위 | 중요도 | 항목 | 목적 · 비고 |
  |---|---|---|---|
  | **P1** | 높음 | **실제 크로스 플랫폼 CI 검증** | GitHub 저장소 연결 후 `windows-latest` / `macos-latest` 실제 러너 실행 필요 (로컬 선행 점검 완료: `collect_links` Windows `pthread` 스킵·`@cfg` 필터 반영, `ci.yml` 코어 11모듈 C++11 컴파일 강화, `env.cib` 단독 빌드 시 `remove` ↔ `<stdio.h>` 충돌 발견으로 `import core.env` 스모크 검증 전환) |
  | **P2** | 높음 | **C FFI 경계 최소 확장 (`@raw` 축소)** | 일반 `union` 문법은 도입하지 않고, `extern struct` 빈 `{}` → `::Type{}` 지원(`SDL_Event` 대응) 및 최소한의 C 콜백 함수 포인터 검토 |
  | **P3** | 높음 | **다중 오류 진단 (특히 `cibal check`/`cibal lsp`)** | 첫 오류 중단 외에 편집기/검사 시 복수 진단을 한 번에 보고할 수 있도록 확장 |
  | **P4** | 중간 | **`cibal lsp` 모듈 간 심볼 해석** | `import`된 모듈의 정의 이동·호버·자동완성 지원 |
  | **P5** | 중간 | **`Span<T>` 분석 경계 확장** | **완료(v2.4)**: `impl` 메서드 `Span` 반환 체인 및 모듈 경계 `set_imported_span_ret_params` 전파 |
  | **P6** | 중간 | **표준 라이브러리 확충** | **1차 완료(v2.4)**: `core.{strutil,fs,path,math,time,rand,map,set,env,proc}` 확충 완료 (`StrMapI32`, `args*`, `run_cmd` 포함) — 제네릭 `HashMap<K, V>`는 후순위 |
  | **P7** | 중간 | **소유권 결합 동시성 추상화** | `core.thread`·`core.atomic`의 로우 레벨 `ptr: usize` 위에 안전한 `Mutex<T>` 등 검토 |
  | **P8** | 낮음 | **문서 · 주석 · 엣지 회귀 테스트 마감** | `TESTS.md`/`ROADMAP.md` 수치 정합성, `lib/core/` `@raw` 주석 동기화, `destroy`·중첩 람다·`orelse` 이동 전용 조합 테스트 보강 |
  | **P9** | 선택 | **CLAP 바인딩** | 타겟 환경에 CLAP SDK 설치 후 진행 |

---

## 4. v0.4+ 확장 후보 (Dmin-AI-SPEC 참고)

v0.3 구현(단계 0~7) 완료 후 설계안을 먼저 승인받아 진행할 후보 목록이다.

| 후보 | Dmin 근거 | Cibal에서의 역할 |
|---|---|---|
| **`orelse` 기본값 폴백** | §7.8 | ~~v0.4+~~ → **v0.4-1 완료** (`SPEC.md` §13) — `T?` / `Result<T, E>` |
| **`defer` 문장** | §5.6 | ~~v0.4+~~ → **v0.4-1 완료** (`SPEC.md` §13) — 무STL C++11 `CB_Defer<F>` LIFO 가드 |
| **`let _ = expr;`** | §15.1 | ~~v0.4+~~ → **v0.4-1 완료** (`SPEC.md` §13) — 명시적 폐기 (`static_cast<void>`) |
| **경고 코드 체계 (`W2001`~`W2003`)** | §8 | ~~v0.4+~~ → **v0.4-1(`W2001`·`W2002`)·v0.5(`W2003`) 전체 완료** (`SPEC.md` §8.2·§13·§16) |
| **`match` 문장 / 식** | §5.4 | ~~v0.4+~~ → **v0.4-3(문장)·v0.5(식) 전체 완료** (`SPEC.md` §15·§16) |
| **`@link("...")` / `@cfg(...)`** | §6.12 | ~~v0.4+~~ → **v0.4-3 완료** (`SPEC.md` §15) |
| **`@raw(out x)` 캡처 모드** | Topaz §5.2 | ~~v0.4+~~ → **v0.4-3 완료** (`SPEC.md` §15) — `Moved` `var` → `Owned` 복귀 |
| **점-enum 축약 (`.Ok`, `.NotFound`)** | Topaz §4.4 | ~~v0.4+~~ → **v0.4-2 완료** (`SPEC.md` §14) |
| **범위 멤버십 `x in 0..n`** | Topaz §2.4 | ~~v0.4+~~ → **v0.4-2 완료** (`SPEC.md` §14) |
| **제네릭 `fn f[T]` · `where` 절** | Topaz §3·§4.6 | ~~v0.4+~~ → **v0.5 완료** (`SPEC.md` §16) — `where T: Bound` 검증 및 타입 치환 |
| `0xFF` · `0b1010` · `1_000` 리터럴 | ~~v0.4+~~ → **v0.3 반영 완료** (`SPEC.md` §2) |
| **`**` 거듭제곱 연산자** | Topaz §2.2 | ~~v0.4+~~ → **v0.4-2 완료** (`SPEC.md` §14) |
| **AI 치트시트 & 자주 하는 실수 TOP 5** | §15.1 | ~~v0.4+~~ → **v0.4-4 완료** (`CHEATSHEET.md`) |

---

## 5. 이어가는 법

1. `doc/SPEC.md` (§13~§24 v0.4~v1.3 확장 포함)와 `doc/ROADMAP.md` §3(현재 상태·다음 세션 후보)를 먼저 확인한다
2. `doc/TESTS.md`의 픽스처 목록(`examples/pass/` 29개 · `examples/fail/` 24개)과 `examples/modules/`를 기준으로 회귀 테스트한다
3. `cargo test --manifest-path transpiler/Cargo.toml` 실행 후, 변경 사항이 있으면 `cargo build --release --manifest-path transpiler/Cargo.toml && cp transpiler/target/release/cibal bin/cibal`로 바이너리를 갱신한다
4. 단계 완료 시 `doc/ROADMAP.md`와 `doc/SPEC.md`를 함께 갱신한다
