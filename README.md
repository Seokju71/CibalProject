# Cibal

**C**++-based **I**ntuitive **B**orrow-**A**ware **L**anguage (`.cib`)

Cibal은 **무STL C++11 (`-std=c++11`, `strict11`)**을 타겟으로 하는 소유권·실시간 인식 트랜스파일러 언어입니다.  
외부 크레이트 없이 순수 Rust(edition 2021)로 구현되어 빌드와 이식이 가볍고, C++11의 RAII·값 의미·제로 오버헤드 강점을 유지하면서 Rust 스타일의 소유권/빌림 안전성과 C 라이브러리 직접 바인딩을 제공합니다.

---

## 주요 특징

- **무STL C++11 생성**: `std::string`, `std::vector`, `std::optional`, `std::variant`, `std::tuple`, `std::function` 없이 자체 경량 런타임(`CB_RT_*`)과 `<stdint.h>` 고정 폭 타입(LP64/LLP64 호환)으로 변환
- **소유권·빌림·탈출 분석**:
  - `let`(불변) / `var`(가변) / `brw`(공유 빌림) / `mut`(배타 빌림) / `mov`(`var` 전용 이동)
  - 호출 지점 `mut` 인자 별칭 차단 (`E3005`), 이동 후 재사용 차단 (`E3006`)
  - **`Span<T>` 뷰 무효화 정적 차단** (`push`/`try_push`/`clear`/`pop`/`mov`/`=` 거부) 및 **`struct`/`enum`/지역 반환/스코프 탈출 분석** (`E3008`), 함수 간 `brw`/`Span` 출처 체인 추적
- **실시간 안전성 (`@realtime`)**:
  - 힙 할당(`E5001`), 암묵적 힙 해제(`E5002`), 비실시간/블로킹 호출(`E5003`) 정적 차단
  - 디버그 빌드 전용 `CB_RTGuard` 런타임 가드 (`--release` 시 오버헤드 0)
- **표현력 있는 문법**:
  - `struct` / `impl` / 단일 상속 / `destroy`(Rule of 5), `trait` / `where` 정적 제네릭
  - `enum`(페이로드 포함 Tagged Union), `match`(문장/식), 점-enum 축약(`.Variant`)
  - `T?` / `Result<T, E>`, `orelse` 폴백·직선형 이탈, `let ... else err`, `defer`(LIFO)
  - `for i in 0..=n`, `for x in arr/vec/span`, 튜플/구조분해, 기본 매개변수, 람다/클로저(`if`/`for` 등 전체 문장 지원)
  - `str` 내용 비교·바이트 인덱싱(`s[i] -> u8`), 무힙 `print`/`println` 보간, 명시적 `f"..."` `String` 보간
- **최소한의 C/C++ FFI**:
  - `@link("...")`, `@header("...")`, `extern type`(불투명 C 포인터), `extern struct`(자동 `&(...)` 포인터 전달), `extern fn` / `@realtime extern fn`, `@cfg(...)`, `@raw` 탈출구
  - **`examples/` 데모 3종(`realtime_demo`, `audio_callback_demo`, `gui_demo`) 전부 `@raw` 0개**
- **Swift 스타일 가독성 & 모듈 시스템**:
  - 선택적 이름 있는 인자(`f(b: 3, a: 10)`), 필드명 단축(`Rect { x, y, w, h }`), 기본값 빈 리터럴(`RingBufferF32 {}`)
  - 그룹 임포트(`import core.{atomic, ringbuf, arena, dsp};`), `import mod;` 기본 전체 개방 + `mod.*` 네임스페이스 동시 유지, `import mod as alias;`, `import mod { orig as local };`, `import mod { * };`

---

## 빠른 시작

### 트랜스파일러 빌드 및 테스트
```sh
cargo test --manifest-path transpiler/Cargo.toml
cargo build --release --manifest-path transpiler/Cargo.toml
cp transpiler/target/release/cibal bin/cibal
```

### 시스템 설치 및 `PATH` 지정

#### Linux / macOS (`Makefile`)
```sh
# 기본 설치 (~/.local/bin, ~/.local/lib/cibal)
make install

# 특정 폴더에 설치 + 셸 설정 파일에 PATH 자동 추가 (중복 방지)
make install PREFIX=/opt/cibal ADD_PATH=1

# 실행 파일 / 라이브러리 경로 / PATH 설정 파일 개별 지정
make install BINDIR=/custom/bin LIBDIR=/custom/share/cibal ADD_PATH=1 PATH_FILE=~/.bashrc

# 제거
make uninstall PREFIX=/opt/cibal
```
- `ADD_PATH=1` 기본 `PATH_FILE`: Linux `~/.profile`, macOS `< 10.15` `~/.bash_profile`, macOS `≥ 10.15` `~/.zshrc`
- 설치된 `cibal`은 `<exe>/../lib/cibal` 또는 환경변수 `CIBAL_LIB`에서 표준 라이브러리를 자동 탐색합니다.
- 기타 유용한 타겟: `make build`, `make test`, `make check-core`, `make demos`, `make clean`, `make clean-all`

#### Windows (PowerShell, `install.ps1`)
```powershell
# 기본 설치 (%LOCALAPPDATA%\Cibal\bin, %LOCALAPPDATA%\Cibal\lib\cibal)
.\install.ps1

# 특정 폴더에 설치 + 사용자 PATH 자동 등록 (중복 방지)
.\install.ps1 -Prefix "C:\Tools\Cibal" -AddPath

# 실행 파일 / 라이브러리 경로 개별 지정
.\install.ps1 -Prefix "D:\dev\cibal" -BinDir "D:\bin" -LibDir "D:\share\cibal"

# 제거
.\install.ps1 -Prefix "C:\Tools\Cibal" -Uninstall
```
- Windows에서는 **MSVC (`cl.exe`, Developer PowerShell)**를 1차 지원하며, `CXX=g++`/`clang++` 환경변수로 MinGW-w64도 선택할 수 있습니다. *(Git Bash / MSYS2 환경에서는 `Makefile`도 사용 가능)*

### 예제 실행
```sh
./bin/cibal run examples/pass/pass_basic.cib
./bin/cibal run examples/realtime_demo.cib
./bin/cibal run examples/audio_callback_demo.cib   # SDL2 오디오 콜백 + OS 스레드
./bin/cibal run examples/gui_demo.cib              # SDL2 640x400 GUI 대시보드 (ESC 종료)
```

### 새 프로젝트 생성 (`cibal.toml`)
```sh
./bin/cibal init my_app
cd my_app
../bin/cibal run
```

`cibal.toml` 예시:
```toml
[package]
name = "my_app"
version = "0.1.0"
entry = "src/main.cib"

[dependencies]
helper = { path = "../helper" }
```

---

## CLI 명령어

| 명령어 | 설명 |
|---|---|
| `cibal check [<file.cib>]` | 정적 검증만 수행 (파일 생성 없음) |
| `cibal build [<file.cib>]` | 입력 파일 위치에 `.h`/`.cpp` 생성 (임포트 모듈 포함) |
| `cibal run [--debug\|--release] [--boundscheck] [<file.cib>]` | 임시 폴더에 트랜스파일·컴파일·실행 |
| `cibal test [--release] [--boundscheck] [<file.cib>]` | 내장 `test "이름" { assert(...); }` 블록 실행 |
| `cibal fmt [--check\|--stdout] <file.cib>` | 4칸 들여쓰기 자동 포매터 (주석·문자열·`@raw` 보존) |
| `cibal init <dir>` | `cibal.toml` 및 `src/main.cib` 프로젝트 스캐폴드 생성 |
| `cibal lsp` | stdio JSON-RPC 2.0 언어 서버 실행 |
| `cibal clean` | OS 임시 폴더의 `cibal_run_*` / `cibal_test_*` 디렉터리 삭제 |

> 인자 없이 `check`/`build`/`run`/`test` 실행 시 현재 또는 상위 폴더의 `cibal.toml` `entry`를 자동으로 사용합니다.

---

## 코드 맛보기

```cibal
@realtime fn scale_buf(mut buf: Span<f32>, gain: f32) {
    for mut s in buf {
        s *= gain;
    }
}

fn main() -> i32 {
    var samples: [4]f32 = [1.0, 2.0, 3.0, 4.0];
    let view = samples.as_span();
    scale_buf(view, 0.5);
    println("first={samples[0]}, last={samples[3]}");
    return 0;
}
```

---

## 디렉터리 구조

```text
CibalProject/
├── bin/cibal                  # 릴리스 트랜스파일러 바이너리
├── transpiler/                # Rust 기반 Cibal → C++11 트랜스파일러 (외부 크레이트 0개)
│   └── src/
│       ├── lexer.rs, parser.rs, ast.rs, diag.rs, fmt.rs, lsp.rs, pkg.rs, main.rs
│       ├── check/             # types.rs, ownership.rs, optional.rs, realtime.rs
│       └── codegen/           # mod.rs, header.rs, types.rs, stmt.rs, expr.rs
├── lib/
│   ├── core/                  # fs, path, proc, time, env, io, strutil, math, rand, map, set, dsp, atomic, ringbuf, arena, thread
│   ├── vendor/                # sdl2.cib (@link("SDL2"), extern type/fn 기반)
│   └── user/                  # 사용자 공용 라이브러리
├── examples/
│   ├── pass/, fail/, modules/ # 회귀 픽스처 및 모듈 예제
│   ├── realtime_demo.cib      # atomic + ringbuf + arena + dsp + sdl2 데모
│   ├── audio_callback_demo.cib# OS 스레드 + SDL2 실시간 오디오 콜백 데모
│   └── gui_demo.cib           # SDL2 640x400 2D 대시보드 GUI 데모
├── vscode-cibal/              # VS Code 확장 (cibal-0.11.0.vsix, cibal lsp 내장)
├── .github/workflows/ci.yml   # Linux / Windows / macOS 크로스 플랫폼 CI
└── doc/
    ├── SPEC.md                # 언어 명세 (v0.3 + v0.4~v2.3)
    ├── ROADMAP.md             # 구현 로드맵 및 현재 상태
    ├── TESTS.md               # 테스트 케이스 목록 및 검증 기록
    ├── CHEATSHEET.md          # 문법 치트시트 · 자주 하는 실수 TOP 10 · API 한눈표
    └── SELF_HOSTING.md        # 셀프호스팅 로드맵 · 부족한 부분 분석
```

---

## 표준 및 벤더 라이브러리

- **`core.fs` / `core.path` / `core.proc` / `core.time` / `core.env` / `core.io`**: 크로스 플랫폼 파일(바이너리 I/O·디렉터리 포함)·경로(`@raw` 0개)·서브프로세스(`run_cmd`)·시간(`monotonic_ns`/`us`)·환경변수/CLI 인자(`args*`)·표준 입출력 (`_WIN32` / 구형 macOS `<10.12` 분기 포함)
- **`core.strutil` / `core.math` / `core.rand` / `core.dsp`**: 문자열 유틸(`split`/`join`/`replace`/`slice` 등), `math.h` 래퍼(`@raw` 0개), `@realtime` `xorshift64` PRNG(`@raw` 0개), `@realtime` DSP 함수(`@raw` 0개)
- **`core.map` / `core.set`**: 순수 Cibal 오픈 어드레싱 해시 맵(`StrMapI64`, `StrMapI32`, `I64MapI64`) · 셋(`StrSet`, `I64Set`) (`@raw` 0개, STL 0개)
- **`core.atomic` / `core.ringbuf` / `core.arena`**: 무STL Lock-free `AtomicI32`/`AtomicU64`, 256슬롯 SPSC `RingBufferF32`, 순수 Cibal `ScratchArena`(`@raw` 0개)
- **`core.thread`**: POSIX `pthread` / Win32 기반 `ThreadHandle`, `Mutex`, `CondVar`
- **`vendor.sdl2`**: `@header` + `extern type` + `extern fn` 기반 SDL2 타이밍·오디오·2D GUI 바인딩 (`SDL_Window*`/`SDL_Renderer*` 타입 안전 핸들)

---

## VS Code 확장 (`cibal-0.11.0.vsix`)

문법 하이라이팅, `cibal lsp` 실시간 진단(저장 전 `didChange` 반영), Hover, 정의 이동, 자동완성, 문서 포매팅, `Run` / `Test` / `Format` 명령을 제공합니다.

```sh
code --install-extension vscode-cibal/cibal-0.11.0.vsix --force
```

---

## 문서

- [doc/SPEC.md](doc/SPEC.md) — 상세 언어 명세
- [doc/CHEATSHEET.md](doc/CHEATSHEET.md) — AI/개발자용 빠른 요약 · 실수 TOP 10 · 전체 API 표
- [doc/ROADMAP.md](doc/ROADMAP.md) — 로드맵 및 진행 현황
- [doc/TESTS.md](doc/TESTS.md) — 컴파일/런타임 테스트 목록
- [doc/SELF_HOSTING.md](doc/SELF_HOSTING.md) — 셀프호스팅 로드맵 · 부족한 부분 분석

## 현재 상태 및 알려진 한계

- Linux 환경에서 `cargo test` **59/59 통과**, `bin/cibal` 릴리스 빌드 및 `lib/core/` 16모듈·`realtime_demo` / `audio_callback_demo` / `gui_demo` 검증 완료
- Windows·macOS 실제 GitHub Actions 러너 실행: `.github/workflows/ci.yml` 구성 완료, 실환경 실행은 **미검증**
- `cibal lsp`는 단일 파일 top-level 심볼 기준 (모듈 간 심볼 해석 미지원)
- CLAP 오디오 플러그인 바인딩은 SDK 미설치로 미구현
- **v2.5 해결 완료**: `u64` 풀 범위 리터럴(`> i64::MAX`), `match` OR 패턴/가드, 무STL `Box<T>`, 제네릭 `HashMap<K, V>` *(튜플/구조체/중첩 패턴 매칭 및 완전성 검사는 추후 과제)*
