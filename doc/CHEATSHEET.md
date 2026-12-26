# Cibal AI 치트시트 & 자주 하는 실수 가이드

* **기준 명세:** `doc/SPEC.md` (v0.3 + v0.4~v2.2 확장 반영)
* **파일 확장자:** `.cib`
* **타겟:** C++11 (`-std=c++11`, LP64/LLP64 `<stdint.h>`, 무STL `strict11` 프로파일)
* **주석:** `//` 한 줄 주석 및 `/* ... */` 블록 주석

---

## 1. 핵심 문법 한눈에 보기

### 변수·소유권·빌림
```cib
let x = 10;          // 불변 소유 (const T) — 재대입·mov 금지
var y = 20;          // 가변 소유 (T) — 재대입·mov 가능
let z = mov y;       // y 이동 후 영구 Moved (E3006 방지)
brw r = x;           // 공유 빌림 (const T&) — 다중 허용
mut m = y;           // 배타 빌림 (T&) — 다른 빌림·대입·mov 금지
let _ = compute();   // 반환값 명시적 폐기 (W2001 억제, 중복 허용)
```

### 타입·리터럴·연산자 (v0.4-2 포함)
```cib
let a: i8 = 12;              // contextual literal typing
let h = 0xFF;                // 16진수, 0b1010 2진수, 1_000 구분자
let f = 1.5 as i32;          // 암묵 변환 없음, 명시적 as 캐스트
let ok_range = x in 0..10;   // 반열린 구간 [0, 10) 멤버십 (bool)
let p = 2 ** 3 ** 2;         // 우결합 거듭제곱 -> 512 (정수 cb_pow_i, 실수 std::pow)
```

### Optional · Result · 폴백 · 매칭 (v0.4-1 ~ v0.4-3)
```cib
let o: i32? = some 42;
let v = o orelse 0;                      // T? / Result<T, E> 기본값 폴백 (lhs 1회, rhs 지연 평가)
let u = o orelse return err 1;           // orelse return / break / continue 직선형 분기
if let w = o { /* const T& w */ }        // else 불가
if let mut w = o { /* T& w */ }

fn divide(a: i32, b: i32) -> Result<i32, i32> {
    if b == 0 { return err 1; }
    return ok (a / b);
}

let res_val = match divide(10, 2) {      // 값을 반환하는 match 식
    ok val => val,
    err code => -code,
};
```

### 점-enum 축약
```cib
enum Color { Red, Green, Blue }
let c: Color = .Red;       // let / return / 대입 / == / != / 함수 인자 기대 타입 문맥
if c == .Green { return; }
```

### `str` · 이동 전용 `String` · OOM 핸들러 (v0.6)
```cib
let a: str = "hello";
if a == "hello" && a.len() == 5 { }    // 포인터 비교가 아닌 내용 비교(cb_str_eq)

var s = String.from("hi");             // OOM 시 cb_oom() -> abort()
s.push_str(" there");
s.push_char('!');
let r = s.try_push_str(" ok");         // Result<bool, AllocErr> (복구 가능)
let s2 = mov s;                        // 이동 전용 (@copy struct 필드 금지: E2007)
let _ = String.try_from("test");       // Result<String, AllocErr>
// @raw { cb_set_oom_handler(my_fn); } // 전역 OOM 핸들러 훅 교체 (nullptr: 기본 복구)

println("x={x}, s={s}");                // 무힙 printf 스트리밍 (str/String 모두 허용)
let msg = f"hi {name}: {x} (100%)";    // 명시적 힙 String 생성 (2-pass snprintf)
greet(msg.as_str());                   // 일반 함수의 str 인자는 as_str() 명시
```

### 모듈 · `pub` · `trait` · `Vec<T>` · 스코프 (v0.8~v2.3)
```cib
import core.{atomic, ringbuf, arena, dsp}; // 그룹 임포트
import vendor.sdl2;                // Swift식: 전체 pub 심볼 바로 사용 + sdl2.* 네임스페이스 동시 유지
import math as m;                  // 별칭 네임스페이스 전용 (m.sin_f64)
import service { compute };        // pub 심볼만 선택 import (순환 import: E4001)
import core.math { sin_f64 as s }; // 심볼 단위 별칭
import vendor.sdl2 { * };          // 명시적 와일드카드 import
pub fn add(a: i32, b: i32) -> i32 { return a + b; }
let diff = add(b: 3, a: 10);       // 선택적 이름 있는 인자 (순서 재배열 가능)
var rb = RingBufferF32 {};         // 기본값 빈 리터럴 + rb.push(s) / rb.pop() / rb.len()
let rc = Rect { x: 0, y: 0, w, h }; // 필드명 단축

trait Score { fn score(self) -> i32; }
impl Score for Circle { fn score(self) -> i32 { return self.r * self.r; } }
fn eval[T](item: T) -> i32 where T: Score { return item.score(); }

var nums: Vec<i32> = Vec.new();   // 이동 전용 동적 배열 (무STL)
for i in 1..=5 { nums.push(i); }  // 포함 범위 ..=, 복합 대입 +=~>>=, for _ in 0..n
let _ = nums.pop() orelse 0;

let big = 1_000_000_i64;          // 밑줄 리터럴 접미사 (실수→정수는 as i32 사용)
{ brw r = nums[0]; println("{r}"); } // 단독 {} 스코프 (상위 섀도잉 금지: E3001)
```

### `defer` · `@raw` · `@link` · `@cfg` · `@realtime`
```cib
@realtime fn scale(mut buf: Span<f32>, g: f32) {
    for mut s in buf { s *= g; }    // 힙 할당(E5001)·암묵 해제(E5002)·비실시간 호출(E5003) 차단
}

@link("m");
@cfg(linux)
fn os_id() -> i32 { return 1; }

fn work(mut log: i32) {
    defer log = log * 10 + 1;       // 스코프 종료 시 역순(LIFO) 실행
    defer { log = log * 10 + 2; }   // 조기 return / break / continue 포함
}

var out_val = 0;
let _ = mov out_val;
@raw(out out_val) { out_val = 99; } // Moved var 슬롯 재초기화 -> Owned 복귀
```

### v1.4~v2.1 최신 문법 한눈에 보기
```cib
// 에러 변환 이탈 (v1.8)
let v = parse_pos(x) else err e { return err (e + 1); };

// for-in 확장 (v1.7) & Span<T> 뷰 (v1.9)
var audio: [4]f32 = [1.0, 2.0, 3.0, 4.0];
for i, mut s in audio.as_span().slice(1, 3) { s *= (i as f32); }

// 페이로드 enum (Tagged Union, v2.0)
enum Event { NoteOn(i32), Gain(f32), Stop, }
let ev = Event.NoteOn(60);
let val = match ev { Event.NoteOn(n) => n, .Gain(g) => g as i32, .Stop => 0 };

// 기본 매개변수 · 튜플 · 람다 · test 블록 (v2.1)
fn add_scaled(a: i32, b: i32 = 10) -> i32 { return a + b; }
fn divmod(a: i32, b: i32) -> (i32, i32) { return (a / b, a % b); }
let (q, r) = divmod(17, 5);
let add = |a: i32, b: i32| a + b;
test "add" { assert(add(2, 3) == 5); }  // cibal test <file.cib>
```

### CLI 서브커맨드 & `cibal.toml` (v2.2)
```sh
cibal init <dir>                                    # cibal.toml + src/main.cib 스캐폴드 생성
cibal check [<file.cib>]                            # 정적 검증만 (생략 시 cibal.toml entry)
cibal build [<file.cib>]                            # .h/.cpp 생성
cibal run [--debug|--release] [--boundscheck] [<f>] # 컴파일·실행 (CB_RTGuard·경계 검사 제어)
cibal test [--release] [--boundscheck] [<f>]        # 내장 test 블록 실행
cibal fmt [--check|--stdout] <f>                    # 4칸 자동 포매터 (주석/@raw 보존)
cibal lsp                                           # stdio JSON-RPC 2.0 언어 서버
cibal clean                                         # /tmp/cibal_run_* · cibal_test_* 정리
```
```toml
[package]
name = "my_app"
version = "0.1.0"
entry = "src/main.cib"

[dependencies]
helper = { path = "../helper" }   # import helper { foo }; -> helper/src/lib.cib
```

### struct · impl · 상속
```cib
@copy struct Point { x: i32 = 0; y: i32 = 0; }
impl Point {
    fn sum(self) -> i32 { return self.x + self.y; }
}
struct Buf {
    val: i32;
    destroy { /* self.val mov 금지 */ }
}
```

---

## 2. AI가 자주 하는 실수 TOP 10

1. **`let` 바인딩을 `mov` 하거나 재대입함 (`E3007` / `E3002`)**
   - ❌ `let a = Res { val: 1 }; let b = mov a;`
   - ✅ `var a = Res { val: 1 }; let b = mov a;` (`mov`는 **`var` 소유 전용**)
2. **Rust처럼 `if let ... else { ... }`나 `?` 연산자를 씀 (`E1002`)**
   - ❌ `if let v = opt { } else { }` / `let x = f()?;`
   - ✅ `let x = opt orelse 0;` 또는 `match opt { some v => ..., nil => ... }`
3. **비교 체이닝이나 식 안 대입을 씀 (`E1002`)**
   - ❌ `if 0 <= x < 10 { }` / `while (x = next()) > 0 { }`
   - ✅ `if x in 0..10 { }` (`&&`로 분리하거나 `in` 사용)
4. **반환값을 조용히 버려 `W2001` 경고를 유발함**
   - ❌ `get_value();`
   - ✅ `let _ = get_value();`
5. **명시적 `as` 없이 정수/실수를 섞어 씀 (`E2001`)**
   - ❌ `let a: i32 = 1; let b: i64 = a;`
   - ✅ `let b: i64 = a as i64;`
6. **변수명으로 예약어 `ok`를 씀 (`E1002`)**
   - ❌ `var ok = false;` (`ok`는 `Result` 키워드)
   - ✅ `var ok_flag = false;`
7. **속성 순서를 `@copy pub struct`로 씀 (`E1002`)**
   - ❌ `@copy pub struct Point { ... }`
   - ✅ `pub @copy struct Point { ... }`
8. **타입 위치에 `모듈.타입`을 씀 (`E1002`)**
   - ❌ `import core.ringbuf; fn f(mut rb: ringbuf.RingBufferF32)`
   - ✅ `import core.ringbuf { RingBufferF32, rb_push }; fn f(mut rb: RingBufferF32)`
9. **배열 기본값에 Rust식 반복 문법 `[0.0; 256]`을 씀 (`E1002`)**
   - ❌ `data: [256]f32 = [0.0; 256];`
   - ✅ `data: [256]f32;`
10. **`Span<T>` 뷰 무효화 / 탈출 (`E3008`)**
    - ❌ `let s = v.as_span(); v.push(1);` / `struct H { s: Span<i32>; }` / `enum E { V(Span<i32>) }` / 지역 `Vec`의 `Span` 반환
    - ✅ `{ let s = v.as_span(); ... } v.push(1);` (뷰 스코프 종료 후 원본 변경, `brw`/`mut`/`Span` 매개변수 기반 반환만 허용)

---

## 3. 표준 / 벤더 라이브러리 API 한눈표 (`import core.<모듈> { ... };`)

| 모듈 | 주요 타입·상수 | 공개 함수 시그니처 |
|---|---|---|
| `core.fs` | — | `exists(path: str) -> bool`, `is_dir(path: str) -> bool`, `is_file(path: str) -> bool`, `file_size(path: str) -> i64`, `make_dir(path: str) -> bool`, `rename_file(old: str, new: str) -> bool`, `write_all(path: str, content: str) -> bool`, `append_all(path: str, content: str) -> bool`, `read_all(path: str) -> String?`, `read_bytes(path: str) -> Vec<u8>?`, `write_bytes(path: str, brw data: Vec<u8>) -> bool`, `remove_file(path: str) -> bool` |
| `core.path` | — | `is_abs(p: str) -> bool`, `join(base: str, child: str) -> String`, `dirname(p: str) -> String`, `base_name(p: str) -> String`, `extension(p: str) -> String` |
| `core.time` | — | `now_unix_sec() -> i64`, `now_unix_ms() -> i64`, `monotonic_ms() -> i64`, `monotonic_us() -> i64`, `monotonic_ns() -> i64`, `sleep_ms(ms: i64)` |
| `core.env` | — | `get(name: str) -> String?`, `set(name: str, value: str) -> bool`, `remove(name: str) -> bool`, `cwd() -> String?`, `pid() -> i32`, `exit_proc(code: i32)`, `args() -> Vec<String>`, `args_count() -> i32`, `arg(idx: i32) -> String?` |
| `core.proc` | — | `run_cmd(cmd: str) -> i32` |
| `core.io` | — | `eprint(msg: str)`, `eprintln(msg: str)`, `flush_stdout()`, `read_line() -> String?` |
| `core.strutil` | — | `is_empty(s: str) -> bool`, `starts_with(s, prefix)`, `ends_with(s, suffix)`, `find(s, needle) -> i64`, `find_last(s, needle) -> i64`, `contains(s, needle) -> bool`, `eq_ignore_case(a, b) -> bool`, `trim(s)`, `trim_start(s)`, `trim_end(s)`, `slice(s, start, end) -> String`, `repeat(s, count) -> String`, `replace(s, from, to) -> String`, `split(s, sep) -> Vec<String>`, `join(brw parts, sep) -> String`, `to_upper(s)`, `to_lower(s)`, `parse_i64(s) -> i64?`, `parse_f64(s) -> f64?` |
| `core.math` | `PI: f64`, `E: f64` | `abs_*`/`min_*`/`max_*`/`clamp_*` (`i32`/`i64`/`f32`/`f64`), `sqrt_f64`, `pow_f64`, `sin_f64`, `cos_f64`, `tan_f64`, `asin_f64`, `acos_f64`, `atan_f64`, `atan2_f64`, `floor_f64`, `ceil_f64`, `round_f64`, `log_f64`, `log2_f64`, `log10_f64`, `exp_f64`, `lerp_f64`, `deg_to_rad`, `rad_to_deg` |
| `core.rand` *(`@realtime`)* | `Rng` | `rng_new(seed: u64) -> Rng`, `r.seed(s)`, `r.next_u64() -> u64`, `r.next_u32() -> u32`, `r.next_f64() -> f64`, `r.next_f32() -> f32`, `r.next_bool() -> bool`, `r.range_i64(lo, hi) -> i64` |
| `core.map` | `StrMapI64`, `StrMapI32`, `I64MapI64` | `str_map_i64_new()`, `str_map_i32_new()`, `i64_map_i64_new()`, `.len()`, `.cap()`, `.is_empty()`, `.set(k, v)`, `.get(k) -> i64?/i32?`, `.contains(k) -> bool`, `.remove(k) -> bool`, `.clear()` |
| `core.set` | `StrSet`, `I64Set` | `str_set_new()`, `i64_set_new()`, `.len()`, `.is_empty()`, `.insert(k) -> bool`, `.contains(k) -> bool`, `.remove(k) -> bool`, `.clear()` |
| `core.dsp` *(`@realtime`)* | — | `clamp_sample(x: f32) -> f32`, `lerp(a: f32, b: f32, t: f32) -> f32`, `smoothstep(edge0: f32, edge1: f32, x: f32) -> f32`, `db_to_lin(db: f32) -> f32`, `lin_to_db(lin: f32) -> f32`, `midi_to_hz(note: f32) -> f32`, `hz_to_midi(hz: f32) -> f32`, `soft_clip(x: f32) -> f32` |
| `core.atomic` *(`@realtime`)* | `AtomicI32`, `AtomicU64` | `i32_load(brw a)`, `i32_store(mut a, v)`, `i32_fetch_add(mut a, delta)`, `i32_compare_exchange(mut a, expected, desired) -> bool`, `u64_load(brw a)`, `u64_store(mut a, v)`, `u64_fetch_add(mut a, delta)` |
| `core.ringbuf` *(`@realtime`)* | `RINGBUF_CAP: i32 = 256`, `RingBufferF32` | `rb_push(mut rb, sample: f32) -> bool`, `rb_pop(mut rb) -> f32?`, `rb_len(brw rb) -> i32`, `rb_is_empty(brw rb) -> bool`, `rb_is_full(brw rb) -> bool`, `rb_clear(mut rb)` |
| `core.arena` *(`@realtime`)* | `ARENA_CAP: i32 = 4096`, `ScratchArena` | `arena_alloc(mut a, size: i32, align: i32) -> i32`, `arena_write_i32(mut a, off: i32, val: i32) -> bool`, `arena_read_i32(brw a, off: i32) -> i32?`, `arena_used(brw a) -> i32`, `arena_remaining(brw a) -> i32`, `arena_reset(mut a)` |
| `core.thread` *(`@link("pthread")`)* | `ThreadHandle`, `TaskHandle`, `Mutex`, `CondVar` | `thread_spawn_raw(fn_ptr: usize, user_arg: usize) -> ThreadHandle`, `thread_is_valid(brw t) -> bool`, `thread_join(mut t) -> bool`, `spawn_sum_task(n: i32) -> TaskHandle`, `task_join(mut t) -> i32`, `mutex_new() -> Mutex`, `mutex_lock(mut m)`, `mutex_unlock(mut m)`, `mutex_free(mut m)`, `cond_new() -> CondVar`, `cond_wait(mut c, mut m)`, `cond_signal(mut c)`, `cond_broadcast(mut c)`, `cond_free(mut c)` |
| `vendor.sdl2` *(`@link("SDL2")`)* | `Window`, `Renderer`, `Color`, `Rect`, `AudioSine` | `init_timer()`, `init_audio()`, `init_video()`, `quit()`, `get_ticks() -> u32`, `delay_ms(ms: u32)`, `get_error() -> str`, `version_major() -> i32`, `create_window(title, w, h) -> Window`, `win.is_valid()`, `win.create_renderer() -> Renderer`, `win.close()`, `ren.set_color(color)`, `ren.clear()`, `ren.fill_rect(rect)`, `ren.draw_rect(rect)`, `ren.draw_line(x1, y1, x2, y2)`, `ren.present()`, `ren.close()`, `poll_should_quit() -> bool`, `open_audio_sine(freq_hz, sample_rate, buffer_frames) -> AudioSine`, `audio_sine_callbacks(brw dev)`, `audio_sine_frames(brw dev)`, `close_audio_sine(mut dev)` |

> 참고: `import mod;` 한 줄로 모든 `pub` 심볼과 `mod.*` 네임스페이스를 동시에 사용할 수 있으며, `core.{atomic,ringbuf,arena,thread}` 타입은 `rb.push(s)`·`frames.fetch_add(n)`·`scratch.alloc(4, 4)`·`mtx.lock()`·`cv.signal()`·`task.join()` 메서드로도 호출할 수 있습니다.

---

## 4. 자주 보는 진단 코드 빠른 표

| 코드 | 의미 | 해결 |
|---|---|---|
| `E1004` | `main` 시그니처 오답 | `fn main() -> i32`로 작성 |
| `E2001` | 타입 불일치 / 잘못된 `.Variant` | `as` 캐스트 또는 enum 변형명 확인 |
| `E2004` / `E2006` | `if let`·`orelse`·`match` 대상 타입 오류 | `T?` / `Result<T, E>` 확인 |
| `E2007` | `@copy` struct에 이동 전용 필드/`destroy` | `@copy` 제거 또는 필드 타입 수정 |
| `E2009` | `Result` 필드 초기화 누락 | 리터럴에서 명시적 초기화 |
| `E3005` / `E3008` | 빌림 배타 위반 / 빌림 중 대입·이동 | 빌림 스코프 종료 후 사용 |
| `E3006` | 이동 후 재사용 | `mov` 전에 사용하거나 `@raw(out x)`로 재초기화 |
| `E3007` | `let`·식·`destroy` 필드에 `mov` | `var` 바인딩에만 사용 |
| `E4001` | 순환 상속 / 순환 import | 상속·모듈 의존성 순환 제거 |
| `E5001` | `@realtime` 내 힙 할당 금지 | `f"..."`·`String.from`·`Vec.new`·`push*` 제거 또는 `@raw` 격리 |
| `E5002` | `@realtime` 내 암묵적 힙 해제 금지 | 힙 소유 타입은 `brw`/`mut` 매개변수로 전달 |
| `E5003` | `@realtime` 내 비실시간/블로킹 호출 금지 | 피호출자에 `@realtime` 표시 또는 `print`/`println` 제거 |
| `W2001` | 미사용 반환값 *(경고)* | `let _ = expr;`로 명시적 폐기 |
| `W2002` | 큰 `@copy struct` 암묵 복사 *(경고, ≥64B)* | `brw` 빌림 또는 `mov` 사용 |
| `W2003` | 도달 불가 코드 *(경고)* | `return`/`break`/`continue` 뒤 불필요한 문장 제거 |
