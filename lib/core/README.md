# `lib/core/`

Cibal 표준/코어 모듈 및 기본 C API 래퍼를 배치합니다. (`import core.<모듈>;`)

**공통 원칙:** C++ STL(`std::string`, `std::vector` 등) 의존성 **0개**, 순수 C++11(`-std=c++11`) + 시스템 C/POSIX 헤더만 사용합니다.

| 모듈 | 주요 공개 API | 헤더 의존성 | 링크 의존성 | 플랫폼 |
|---|---|---|---|---|
| `core.fs` | `exists`, `file_size`, `write_all`, `append_all`, `read_all`, `remove_file` | `<stdio.h>`, `<stdlib.h>`, `<string.h>`, `<sys/stat.h>` | `libc` | Linux / macOS / Windows (`_stat64`) |
| `core.time` | `now_unix_sec`, `now_unix_ms`, `monotonic_ms`, `sleep_ms` | `<time.h>` + OS 분기 (`<windows.h>` / `mach_time.h` / `sys/time.h`) | `libc` | Linux / 구형 macOS (<10.12) / Windows |
| `core.math` | `PI`, `E`, `abs_*`, `min_*`, `max_*`, `clamp_*`, `sqrt_f64`, `pow_f64`, `sin_f64`, `cos_f64`, `tan_f64`, `floor_f64`, `ceil_f64`, `round_f64`, `log_f64`, `exp_f64` | `<math.h>` | `libm` (`@link("m")`) | Linux / macOS / Windows |
| `core.env` | `get`, `set`, `remove`, `cwd`, `pid`, `exit_proc` | `<stdlib.h>`, `<string.h>`, `<unistd.h>` / `<direct.h>`·`<process.h>` | `libc` | Linux / macOS / Windows |
| `core.io` | `eprint`, `eprintln`, `flush_stdout`, `read_line` | `<stdio.h>`, `<string.h>` | `libc` | Linux / macOS / Windows |
| `core.strutil` | `starts_with`, `ends_with`, `find`, `contains`, `eq_ignore_case`, `trim`, `to_upper`, `to_lower`, `parse_i64`, `parse_f64` | `<ctype.h>`, `<errno.h>`, `<stdlib.h>`, `<string.h>` | `libc` | Linux / macOS / Windows |
| `core.dsp` | `@realtime` 전용: `clamp_sample`, `lerp`, `smoothstep`, `db_to_lin`, `lin_to_db`, `midi_to_hz`, `hz_to_midi`, `soft_clip` | `<math.h>` | `libm` (`@link("m")`) | Linux / macOS / Windows |

## 주의 사항
- `transpiler` 자체(`Cargo.toml`)는 외부 Rust 크레이트 의존성이 **0개**입니다.
- `cibal run`은 모든 로드된 모듈의 `@link("...")` 선언을 수집해 `-l<lib>` 인자로 자동 전달하며, Windows에서는 실행 파일에 `.exe` 확장자를 붙입니다.
- Windows 환경에서는 **MinGW-w64 (`g++`/`clang++ -std=c++11`)**을 1차 권장 툴체인으로 사용합니다.
