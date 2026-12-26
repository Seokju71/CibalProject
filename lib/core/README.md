# `lib/core/`

Cibal 표준/코어 모듈 및 기본 C API 래퍼를 배치합니다. (`import core.<모듈>;` 또는 `import core.<모듈> { ... };`)

**공통 원칙:** C++ STL(`std::string`, `std::vector` 등) 의존성 **0개**, 순수 C++11(`-std=c++11`) + 최소 시스템 C/POSIX/Win32 헤더만 사용합니다. 순수 Cibal로 표현 가능한 모듈은 `@raw` **0개**로 유지합니다.

| 모듈 | 주요 공개 API | `@raw` | 헤더 / 링크 의존성 | 플랫폼 |
|---|---|---|---|---|
| `core.fs` | `exists`, `is_dir`, `is_file`, `file_size`, `make_dir`, `rename_file`, `write_all`, `append_all`, `read_all`, `read_bytes`, `write_bytes`, `remove_file` | OS 분기·`stdio` | `<stdio.h>`, `<stdlib.h>`, `<string.h>`, `<sys/stat.h>` (`_WIN32`: `<direct.h>`) | Linux / macOS / Windows (`_stat64`) |
| `core.path` | `is_abs`, `join`, `dirname`, `base_name`, `extension` | **0개** | 없음 (순수 Cibal) | 전체 |
| `core.time` | `now_unix_sec`, `now_unix_ms`, `monotonic_ms`, `monotonic_us`, `monotonic_ns`, `sleep_ms` | OS 분기 | `<time.h>` + OS 분기 (`<windows.h>` / `mach_time.h` / `sys/time.h`) | Linux / 구형 macOS (<10.12) / Windows |
| `core.math` | `PI`, `E`, `abs_*`/`min_*`/`max_*`/`clamp_*` (`i32`/`i64`/`f32`/`f64`), `sqrt_f64`, `pow_f64`, `sin_f64`, `cos_f64`, `tan_f64`, `asin_f64`, `acos_f64`, `atan_f64`, `atan2_f64`, `floor_f64`, `ceil_f64`, `round_f64`, `log_f64`, `log2_f64`, `log10_f64`, `exp_f64`, `lerp_f64`, `deg_to_rad`, `rad_to_deg` | **0개** | `<math.h>` / `@link("m")` | Linux / macOS / Windows |
| `core.rand` | `@realtime` `Rng`, `rng_new`, `next_u64`, `next_u32`, `next_f64`, `next_f32`, `next_bool`, `range_i64`, `seed` | **0개** | 없음 (순수 Cibal) | 전체 |
| `core.env` | `get`, `set`, `remove`, `cwd`, `pid`, `exit_proc`, `args`, `args_count`, `arg` | OS 분기 | `<stdio.h>`, `<stdlib.h>`, `<string.h>`, `<unistd.h>` / `<crt_externs.h>` / `<direct.h>`·`<process.h>`·`<windows.h>` | Linux / macOS / Windows |
| `core.proc` | `run_cmd` | `system` | `<stdlib.h>` (`<sys/wait.h>`) | Linux / macOS / Windows |
| `core.io` | `eprint`, `eprintln`, `flush_stdout`, `read_line` | `stdio` | `<stdio.h>`, `<string.h>` | Linux / macOS / Windows |
| `core.strutil` | `is_empty`, `starts_with`, `ends_with`, `find`, `find_last`, `contains`, `eq_ignore_case`, `trim`, `trim_start`, `trim_end`, `slice`, `repeat`, `replace`, `split`, `join`, `to_upper`, `to_lower`, `parse_i64`, `parse_f64` | 2개 (`parse_*`) | `<errno.h>`, `<stdlib.h>` | Linux / macOS / Windows |
| `core.map` | `StrMapI64` (`str_map_i64_new`), `StrMapI32` (`str_map_i32_new`), `I64MapI64` (`i64_map_i64_new`): `len`, `cap`, `is_empty`, `set`, `get`, `contains`, `remove`, `clear` | **0개** | 없음 (순수 Cibal, `Vec` 기반) | 전체 |
| `core.set` | `StrSet` (`str_set_new`), `I64Set` (`i64_set_new`): `len`, `is_empty`, `insert`, `contains`, `remove`, `clear` | **0개** | 없음 (순수 Cibal, `Vec` 기반) | 전체 |
| `core.dsp` | `@realtime` 전용: `clamp_sample`, `lerp`, `smoothstep`, `db_to_lin`, `lin_to_db`, `midi_to_hz`, `hz_to_midi`, `soft_clip` | **0개** | `<math.h>` / `@link("m")` | Linux / macOS / Windows |
| `core.atomic` | `@realtime` `AtomicI32` (`load`, `store`, `fetch_add`, `compare_exchange`), `AtomicU64` (`load`, `store`, `fetch_add`) | 인트린식 | `<stdint.h>` (`_MSC_VER`: `<intrin.h>`) | Linux / macOS / Windows |
| `core.ringbuf` | `@realtime` `RINGBUF_CAP` (256), `RingBufferF32` (`push`, `pop`, `len`, `is_empty`, `is_full`, `clear`) | 인트린식 | `<stdint.h>` (`_MSC_VER`: `<intrin.h>`) | Linux / macOS / Windows |
| `core.arena` | `@realtime` `ARENA_CAP` (4096), `ScratchArena` (`alloc`, `write_i32`, `read_i32`, `used`, `remaining`, `reset`) | **0개** | 없음 (순수 Cibal) | 전체 |
| `core.thread` | `ThreadHandle`, `TaskHandle` (`join`), `Mutex` (`lock`, `unlock`, `free`), `CondVar` (`wait`, `signal`, `broadcast`, `free`), `thread_spawn_raw`, `thread_is_valid`, `thread_join`, `spawn_sum_task` | OS 분기 | `pthread` / Win32 (`@link("pthread")`) | Linux / macOS / Windows |

## 주의 사항
- `transpiler` 자체(`Cargo.toml`)는 외부 Rust 크레이트 의존성이 **0개**입니다.
- `cibal run`은 모든 로드된 모듈의 `@link("...")` 선언을 수집해 `-l<lib>` 인자로 자동 전달하며(Windows에서는 `pthread` 자동 생략), Windows에서는 실행 파일에 `.exe` 확장자를 붙입니다.
- `core.env`는 `remove` 함수명이 `<stdio.h>`와 겹치므로 단독 컴파일 대신 `import core.env;` 형태로 사용합니다.
- Windows 환경에서는 **MinGW-w64 (`g++`/`clang++ -std=c++11`)**을 1차 권장 툴체인으로 사용합니다.
