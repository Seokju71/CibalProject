# Cibal → C++11 트랜스파일러 명세 (SPEC.md)

* **언어 이름:** `Cibal` (**C**++-based **I**ntuitive **B**orrow-**A**ware **L**anguage)
* **파일 확장자:** `.cib`
* **Version:** `0.3` (standalone)
* **상태:** 스펙 확정 / 구현 전
* **v0.3:** `SPEC_REVIEW.md`의 문제점 전수(P0~P2) 반영 — 변경 이력은 §12 참고
* **대상:** C++11 표준 환경 (**LP64 ABI**, `-std=c++11`) — **C++의 장점(RAII·값 의미·정적 바인딩·템플릿)을 최대한 활용하면서 문법적 편의성을 확보**하는 것이 최우선 목표
* **참고:** `Dmin-AI-SPEC.md` (BetterC D 타겟 언어) — 설계 아이디어 차용, 충돌 결정은 §11

---

## 0. 이 문서의 읽는 법

- **확정 규칙**: 대화에서 합의된 내용이다. 그대로 구현한다.
- **`[미정]`**: 결정하지 않은 항목. §10에 모여 있었으나 **v0.2에서 전부 확정**되었다.
- **AST 노드명**: §8 표에 적힌 이름은 구현 시 붙이는 예시이지 확정 API가 아니다.
- **`[주의]`**: 확정 규칙이지만 타겟 환경에 따라 전제를 확인해야 하는 경계.

| 목적 | 볼 절 |
|---|---|
| 목표·전체 구조·핵심 규칙 | §1 |
| 문법 규칙과 예시 | §2 ~ §6 |
| 소유권·빌림 | §7 |
| Cibal → AST → C++11 대조, 진단 코드 | §8 |
| 작성 후 점검 | §9 |
| 원래 미정 항목의 확정 이력 | §10 |
| 설계 결정 이유 · Dmin 대조 | §11 |
| v0.3 변경 이력 (SPEC_REVIEW 반영) | §12 |
| 향후 확장 후보 (v0.4+, 비규범) | §13 |

### 0.1 Rust · C++과의 차이 표 (AI 환각 방지)

Cibal은 Rust 어휘와 C++11 의미를 결합하고 있어, 다른 언어 규칙을 무의식적으로 가정하면 틀리기 쉽다. 아래 항목은 **반드시 Cibal 규칙을 우선**한다.

| 흔한 가정 (Rust / C++) | Cibal의 실제 규칙 | 근거 |
|---|---|---|
| `let` 변수도 move 가능 (Rust) | **`var`만 `mov` 가능** (`let`은 `const T`, `E3007`) | §7 |
| NLL(비렉시컬 수명) 적용 (Rust) | **렉시컬 스코프** — 선언된 블록 끝까지 빌림 유지 | §7 |
| 동일 스코프 섀도잉 허용 (Rust) | **동일 스코프 중복만 금지** (`E3001`), 중첩·형제 블록은 허용 | §7 |
| `if let`에 `else` 가능 (Rust) | 현재 `if let`에 **`else` 없음** | §2 |
| `T?` / `Result`에 이동 전용 가능 (Rust) | **허용** (C++11 unrestricted union + placement new, `?` 연산자 없음) | §3·§7 |
| `fn f(mut x)`가 가변 참조? | **맞음** — `brw x: T` = `const T&`, `mut x: T` = `T&` (값 가변 매개변수는 본문 `var` 복사) | §4·§7 |
| `0..n` 끝값 포함? / 임의 정수? | 끝값 제외(`0 ≤ i < n`), `n`은 **`i32` 전용**(`E2011`), 매 반복 평가 | §5 |
| 기본 복사 가능 (C++) | **기본 이동 전용** (`@copy` 필수, `destroy`와 동시 불가) | §6 |
| 암묵 변환·비교 체이닝·식 안 대입 (C++) | **전부 금지** (`E2001`, `E1002`) | §2 |

---

## 1. 목표·구조·핵심 규칙

**목표 1줄**
> **C++의 장점(RAII·값 의미·정적 바인딩·템플릿)을 최대한 활용하면서도 문법적 편의성과 소유권 안전성을 확보**하는 언어 **Cibal**을 C++11 환경(**LP64 ABI**)에서 컴파일되는 `.h` + `.cpp`로 변환한다.

**전체 구조**
1. Cibal 소스(`.cib`) → Lexer / Parser → AST
2. AST 검증: 문법·타입·소유권/빌림 + 제약 프로파일 위반 검사
3. AST → C++11 선언(`.h`) / 정의(`.cpp`) 생성
4. 타겟 컴파일러로 생성 코드 컴파일 검증

**핵심 규칙**
- 생성 코드는 **C++11 표준 문법만** 쓴다. C++14 이상 기능과 컴파일러 확장은 금지한다.
- **제약 프로파일**이 허용 기능을 결정한다. 기본값은 STL·예외·RTTI·`new` 금지, `<cstdint>` 미포함.
- **가상 함수·다형성은 지원하지 않는다.** 상속은 멤버·메서드 재사용(정적 바인딩) 범위로 한정한다.
- 변환은 **의미를 보존**하고, 실패 시 **첫 오류에서 중단**하며 위치와 위반 규칙을 보고한다.
- 생성 코드는 사람이 읽고 디버깅할 수 있는 형태로 유지한다.

**용어 정의**
- **Cibal**: 입력 언어 (**C**++-based **I**ntuitive **B**orrow-**A**ware **L**anguage, 확장자 `.cib`). Rust 어휘 기반 + `let`/`var` + `mut` + 상속 확장
- **AST**: 파싱 결과 트리, 검증과 코드 생성의 공통 입력
- **제약 프로파일**: 타겟 환경이 허용하는 C++11 기능 집합 (설정값으로 교체)
- **생성 코드**: 변환 결과 `.h` / `.cpp`

### 제약 프로파일 `strict11` (확정)

v0.3은 `strict11` 단일 프로파일만 확정한다. 허용 기능 집합은 설정값으로 교체할 수 있는 구조로 둔다.

| 기능 | `strict11` | 근거 |
|---|---|---|
| STL 헤더·컨테이너 | 금지 (`E2003`) | §1 |
| 예외 (`try` / `catch` / `throw`) | 금지 (`E2003`) | §1 |
| RTTI (`dynamic_cast` / `typeid`) | 금지 (`E2003`) | §1 |
| `new` / `delete` | 금지 (`E2003`) | §1, §7 |
| `<cstdint>` · `<utility>` · `<climits>` | 미포함 | §3, §7 |
| C++11 템플릿 (생성기 내부 `Optional` / `Result`) | **허용** | §7 |
| `static_assert`, `= default` / `= delete`, `&&`, `static_cast` | **허용** | §2·§3·§6·§7 |
| `nullptr` · `constexpr` · `auto` · RAII 소멸자(`~T()`) | **허용** (C++11 핵심 기능 적극 활용) | §3·§6 |
| 즉시 실행 람다 (타입 명시, 캡처 `[]` 비움) | **`@raw` 블록 격리용으로만 허용** (§7) | C++11 표준 지원 |
| C++14 이상 문법 (제네릭 `auto` 람다, init-capture 포함) · 컴파일러 확장 | 금지 | §1 |

---

## 2. 어휘·식

**확정**
- 블록은 `{}`. **단문 문장**(바인딩·대입·`return`·`break`·`continue`)은 `;`으로 끝나고, **블록 문장**(struct·함수·if/while/for·`if let`)은 `}`로 끝난다(뒤에 `;` 없음). 세미콜론 자동 삽입(ASI) 없음, 제어문 본문 `{}` 생략 불가
- 조건식은 `bool`만 허용
- **암묵 변환 금지**, 명시 캐스트만 허용: `expr as T` → `static_cast<T>(expr)` (§10-5 확정)
- 캐스트는 **정수·부동소수·`char`·`bool` 사이만** 허용한다(`E2008`). `T?` / `Result` / struct 변환은 전용 문법(`some`·`ok`·`if let`·생성자)으로만 다룬다
- **비교 체이닝 금지** (`a < b < c` → `E1002`), **대입은 문장 전용** (`x = e;`, `let z = (x = 3);` → `E1002`)
- **식별자 이스케이프**: Cibal 이름은 그대로 생성하되, C++11 예약어·예약 패턴(`__` 접두, `_`+대문자)·생성기 예약 이름(`Optional`, `Result`, `ErrTag`)과 겹칠 때만 `CB_` 접두를 붙인다. 붙인 이름이 다른 Cibal 식별자와 다시 겹치면 `E1003`
- 생성 시 모든 이항식에 괄호를 붙인다: `(a + b)`, `i < (n)`

**`[미정]`** 없음 (§10 전부 확정)

### 렉서·연산자 (확정)

- **주석**: `//` 한 줄 주석, `/* */` **비중첩** 블록 주석
- **식별자**: ASCII `[A-Za-z_][A-Za-z0-9_]*` (유니코드 식별자 없음)
- **리터럴 (contextual + 양방향 추론)**: 정수 리터럴은 기본 `i32`이지만, 기대 타입(변수 주석·인자·필드 등)이나 **이항 연산의 상대 피연산자**(`i64_expr + 1`)가 `i8`~`u64`이면 그 타입을 따른다 — 범위 초과 시 `E2010`. 실수 리터럴은 기본 `f64`, 기대 타입·상대 피연산자(`f32_expr + 2.0`)가 `f32`면 `f32`. 문자 `'a'` → `char`, 문자열 `"hello"` → `str`, 불리언 `true` / `false`
  - `char` / `str` 이스케이프: `\n` `\t` `\r` `\0` `\\` `\'` `\"`
  - 정수 리터럴: 10진(`123`), 16진(`0xFF`), 2진(`0b1010`), 밑줄 구분(`1_000`) 지원 (접미사 `10u` 없음)
- **연산자 우선순위**: **C++11 표준 우선순위**를 따른다. §2의 '모든 이항식에 괄호 부착' 규칙과 함께 Cibal 의미와 생성 코드 의미가 정확히 일치한다. **prefix 연산자**(`some` `ok` `err` `mov` `as` `!` `-`)는 이항 연산자보다 강하게 결합하고, `as`의 피연산자는 왼쪽의 primary/unary 식이다 (`a + 1 as i32` → `a + (1 as i32)`)
- **허용 연산자**: 산술 `+ - * / %`, 비교 `== != < <= > >=`, 논리 `&& ||`, 단항 `! -`, 비트 `& | ^ << >>`
- **이항 산술·비교는 양쪽 피연산자의 Cibal 타입이 같을 때만** 허용하며, 결과는 그 타입(비교 결과는 `bool`)이다. 타입 불일치는 `E2001`, 변환은 `as`로 명시한다 (v0.3)
- `if let`에는 v0.3에서 **`else`를 허용하지 않는다** (중첩 `if let`/`if`로 대체)

### 문법 개요 (EBNF 양식, v0.3)

struct 선언의 필드 구분자는 `;`, 리터럴 필드 구분자는 `,`로 고정한다.

```
program    ::= { importDecl | fnDecl | structDecl | enumDecl | implDecl | constDecl | rawDecl } ;
importDecl ::= "import" ID ";" ;
constDecl  ::= "const" ID ":" type "=" expr ";" ;
rawDecl    ::= "@raw" rawBlock ;
enumDecl   ::= "enum" ID "{" enumVariant { "," enumVariant } [ "," ] "}" ;
enumVariant::= ID [ "=" INT ] ;
structDecl ::= [ "@copy" ] "struct" ID [ typeParams ] [ ":" ID ] "{" { fieldDecl ";" } [ destroyDecl ] "}" ;
implDecl   ::= "impl" [ typeParams ] ID [ typeArgs ] "{" { fnDecl } "}" ;
typeParams ::= "[" ID { "," ID } "]" ;
typeArgs   ::= "[" type { "," type } "]" ;
destroyDecl::= "destroy" block ;
fieldDecl  ::= ID ":" type [ "=" literal ] ;
fnDecl     ::= [ "inline" ] "fn" ID [ typeParams ] "(" [ param { "," param } ] ")" [ "->" type ] block ;
param      ::= [ "brw" | "mut" ] ID ":" type ;
type       ::= ( ID [ typeArgs ] | "[" INT "]" type ) [ "?" ] ;
stmt       ::= simpleStmt ";"
             | "if" expr block [ "else" block ]
             | "while" expr block
             | "for" ID "in" expr ".." expr block
             | "if" "let" [ "mut" ] [ "ok" | "err" ] ID "=" expr block
             | "@raw" [ "(" [ rawCap { "," rawCap } ] ")" ] rawBlock ;
rawCap     ::= ( "val" | "mov" | "mut" | "brw" ) ID ;
rawBlock   ::= "{" /* 중괄호 균형 매칭된 C++11 원문 (문자열/주석 내부 무시) */ "}" ;
block      ::= "{" { stmt } "}" ;
simpleStmt ::= ( "let" | "var" ) ID [ ":" type ] "=" expr
             | "brw" ID "=" expr
             | "mut" ID "=" expr
             | "return" [ expr ]
             | "break" | "continue"
             | lvalue "=" expr
             | expr ;   // 단독 호출 문장 등 (exprStmt)
lvalue     ::= ID { "." ID | "[" expr "]" } ;
expr       ::= unary { binOp unary } ;   // 우선순위는 C++11(§2), 비교 체이닝은 금지
unary      ::= ( "!" | "-" | "mov" | "some" | "ok" | "err" ) unary
             | postfix ;
postfix    ::= primary { "(" [ argList ] ")" | "." ID | "[" expr "]" | "as" type } ;
argList    ::= expr { "," expr } ;
primary    ::= literal | ID | "nil" | "super" "." ID "(" [ argList ] ")" | objLit | arrLit | rawExpr | "(" expr ")" ;
arrLit     ::= "[" [ expr { "," expr } ] "]" ;
rawExpr    ::= "@raw" [ "(" [ rawCap { "," rawCap } ] ")" ] "->" type rawBlock ;
objLit     ::= ID [ typeArgs ] "{" [ fieldInit { "," fieldInit } ] "}" ;
fieldInit  ::= ID ":" expr ;
```

---

## 3. 변수·타입

### 변수·가변성
- `let` 불변 소유 → `const T`, `var` 가변 소유 → `T`
- 초기값으로 타입 추론 허용, 생성 시 추론 타입을 명시적으로 기록 (`auto` 의존 없음)
- 초기화 없이 선언 불가

| Cibal | C++11 생성 |
|---|---|
| `let x = 10;` | `const int x = 10;` |
| `var y: i32 = 2;` | `int y = 2;` |

```rust
let x = 10;          // ✓
var y: i32 = 2;      // ✓
y = 3;               // ✓
```
```rust
let z: i32;          // ✗ E3004 초기화 누락
x = 11;              // ✗ E3002 let 재대입
```

### 타입 매핑 (`<cstdint>` 미포함)

| Cibal | C++11 생성 |
|---|---|
| `i8 / i16 / i32 / i64` | `signed char / short / int / long` |
| `u8 / u16 / u32 / u64` | `unsigned char / unsigned short / unsigned int / unsigned long` |
| `isize / usize` | `long / unsigned long` (LP64) |
| `f32 / f64 / bool / char` | `float / double / bool / char` |
| `str` (읽기 전용 문자열, 복사 가능) | `const char*` (널 종료 리터럴 뷰) |
| `[N]T` (고정 크기 스택 배열) | `Array<T, N>` (조건부 방출, `a[i]` 지원) |
| `rawptr` (불투명 포인터, 복사 가능) | `void*` (기본값 `nullptr`) |
| `enum Name { A, B }` | `enum class Name { A, B };` (강한 타입, 복사 가능) |
| `T?` (nil 가능, **값 타입만**) | `Optional<T>` (§7) |
| `Result<T, E>` (오류 가능, **값 타입만**) | `Result<T, E>` (§7) |

- **컴파일 타임 상수**: `const MAX: i32 = 1024;` → `constexpr int MAX = 1024;` (최상위·전역 상수).
- **`str`**: 널 종료 읽기 전용 문자열(`const char*`). 복사 가능하며 힙 할당이 없다. 문자열 리터럴 `"hello"`의 기본 타입이며, `s == "ok"` 비교나 C/C++ API(`@raw`) 전달에 바로 사용한다.
- **고정 배열 `[N]T`**: 스택 고정 크기 배열이다. 리터럴 `[1, 2, 3]`과 인덱스 `a[i]`를 지원한다. `N`은 컴파일 타임 상수 정수다. 구조체 필드·함수 반환값으로도 쓸 수 있도록 내부에서는 `template<typename T, unsigned long N> struct Array { T data[N]; T& operator[](unsigned long i) { return data[i]; } const T& operator[](unsigned long i) const { return data[i]; } };`로 통일한다 (해당 타입을 실제로 쓴 `.h`에만 조건부 방출).
- **`enum`**: 강한 타입 열거형(`enum class Name { ... };`)으로 생성되며 암묵적 정수 변환이 없다. `Name.Variant`로 접근하고 `Result<T, Name>`의 오류 타입 `E`로 바로 사용할 수 있다 (`@copy`와 동등하게 복사·기본 생성 가능).
- **제네릭 (C++11 템플릿)**: `fn id[T](x: T) -> T`, `struct Box[T] { val: T; }`, `impl[T] Box[T] { ... }` 형태를 지원하며 각각 C++11 `template<typename T>`로 생성된다. 제네릭 함수/메서드 정의는 `.h`에 방출한다 (C++11 템플릿 가시성 규칙).
- **`rawptr`**: C/C++ 라이브러리 핸들·불투명 포인터를 `@raw`와 주고받기 위한 복사 가능 타입이다. 역참조는 `@raw` 내부에서만 수행하고, `nil`은 `nullptr`로 생성된다.

`T?`와 `Result<T, E>`는 별도 타입으로 공존한다. `T`↔`T?` 및 `Result`↔`T` 암묵 변환은 없으며, `some`/`nil` 및 `ok`/`err`로만 만든다 (§7).

**payload 제약 (개정)**: `T`/`E`는 **복사 가능 타입과 이동 전용 타입(`destroy` 포함) 모두 허용**한다 (C++11 unrestricted union + `#include <new>` placement new 사용, 힙 할당 없음). 기존 `E2013`은 폐지(번호 보존)한다. `some`/`ok`/`err`에 복사 가능 값은 lvalue/rvalue 모두 허용하고, 이동 전용 값은 rvalue(`mov x`)로 전달한다.

생성 파일 상단에 정수 폭 검증 삽입 (**LP64 ABI 강제**, v0.3):
```cpp
static_assert(sizeof(int) == 4, "target ABI must be LP64");
static_assert(sizeof(long) == 8, "target ABI must be LP64");
static_assert(sizeof(char) == 1, "char must be 1 byte");
```
`i64`/`u64` → `long`/`unsigned long` 매핑은 이 `static_assert`가 보장하는 LP64 환경에서만 유효하며, 검증 실패 시 타겟 컴파일 단계에서 `E9002`로 보고한다.

`[주의]` `i8`/`u8`는 **1바이트 = 8비트** 가정. `<climits>` 없이 `CHAR_BIT == 8`을 검증할 수 없어 문서에만 명시한다 (검증 순서·종료 코드는 §8.2).

```rust
let n: i32 = 10;     // ✓
let m = 10;          // ✓ i32로 추론
let big: i64 = 10;   // ✓ 리터럴이 기대 타입(i64)을 따름 (v0.3 contextual typing)
```
```rust
let bad: i8 = 300;         // ✗ E2010 리터럴이 i8 범위 초과
let x: i32 = 1.5;        // ✗ E2001 암묵 변환 없음
let y: i32 = 1.5 as i32; // ✓ static_cast<int>(1.5)
```

---

## 4. 함수

- `fn 이름(인자: 타입) -> 반환타입 { ... }`
- 반환 타입 생략 시 `void`
- 값 반환은 `return expr;` 필수, 모든 경로에서 반환해야 함
- **참조 매개변수 (`brw` / `mut` 통일)**:
  - `fn f(x: T)` → 값 전달 (`T x`, 불변 소유 매개변수)
  - `fn f(brw x: T)` → 불변 참조 매개변수 (`const T& x`)
  - `fn f(mut x: T)` → 가변 참조 매개변수 (`T& x`)
  - `fn set(mut self)` → 가변 receiver(non-const 메서드)
  - 이로써 `brw`/`mut`는 **매개변수와 바인딩 선언 위치 모두에서 동일한 의미**(불변 참조 / 가변 참조)로 통일된다. 가변 값 복사본이 필요하면 함수 본문에서 `var y = x;`로 받는다.
- 불변 receiver `self` → C++11 `const` 메서드
- 선언은 `.h`, 본문은 `.cpp`
- **진입점**: `fn main() -> i32`만 허용한다 (`void main()` 방지, §4 예외 없음). 반환 타입 생략이나 `-> void`는 모두 `E1004`
- **`inline fn` / `inline` 메서드**: `inline`을 붙인 함수·메서드는 `.h`에 `inline` 본문과 함께 생성해 C++11 인라이닝을 직접 활용한다.
- **파일 구조 / `import`**: 입력 `<이름>.cib` → `<이름>.h` + `<이름>.cpp` 한 쌍을 생성한다. **`import foo;`**를 선언하면 생성 `.h` 상단에 `#include "foo.h"`를 방출해 다중 파일 프로젝트를 직접 지원한다.

| Cibal | C++11 생성 |
|---|---|
| `fn f(x: i32) -> i32` | `.h`: `int f(int x);` |
| `fn f(mut x: i32) -> i32` | `.cpp`: `int f(int x) { ... }` |
| `fn get(self) -> i32` (`impl` 안) | `.h`: struct **내부** 선언 `int get() const;` (§6) |
| `fn f()` | `void f();` |

```rust
fn add(a: i32, b: i32) -> i32 {
    return a + b;        // ✓
}
```
```rust
fn bad(a: i32) -> i32 {
    let x = a + 1;       // ✗ 모든 경로에서 return 필수
}
```

---

## 5. 제어문

- `if cond { } else { }`, `while cond { }`, `for i in 0..n { }` (중괄호 필수)
- 조건식은 `bool`만
- `for i in 0..n`은 **끝값 제외** (`0 ≤ i < n`). `n`은 **`i32`만** 허용하고(v0.3 확정, `E2011`) 루프 변수 `i`도 `i32`다. `n`의 평가 시점은 생성 코드와 동일하게 **매 반복마다 읽는다** (`i < (n)` 형태 유지)
- `break;` / `continue;`는 루프 본문 안에서만 허용, 밖은 오류

| Cibal | C++11 생성 |
|---|---|
| `if cond { } else { }` | `if (cond) { } else { }` |
| `while cond { }` | `while (cond) { }` |
| `for i in 0..n { }` | `for (int i = 0; i < (n); ++i) { }` |

```rust
for i in 0..n {          // ✓ 0 ≤ i < n
    if i > 3 { break; }
}
```
```rust
if n { }                 // ✗ E2002 조건은 bool만
for i in 0..n            // ✗ 본문 {} 필수
```

---

## 6. struct / impl / 상속 확장

### struct · impl
- `struct 이름 { 필드: 타입 [= 기본값]; ... }` — 선언 필드 구분자는 `;`, 리터럴 필드 구분자는 `,`로 고정 (v0.3)
- `impl 이름 { fn ... }`: 메서드는 `.h`에서 **struct 이름 내부**에 선언하고, `.cpp`에 `반환타입 이름::메서드(...)`로 정의한다 (아래 예시)
- 검증: 메서드 이름이 **같은 struct 안**의 다른 메서드·필드 이름과 겹치면 `E4004`. **자식 struct가 부모 메서드를 같은 이름으로 재정의(정적 바인딩)하는 것은 허용**하며, 재정의 본문 안에서 `super.f()`로 직계 부모 메서드를 호출할 수 있다. 자식 `.h`는 부모 헤더를 include한다. `super.f()`는 **`impl` 메서드 내부에서만** 사용 가능.
- 필드 초기화 생략 시 기본값: `0` / `false` / `'\0'` / `0.0` / `nullptr`(`rawptr`)
- 필드 가변성은 **인스턴스 단위**: `let p` → `const Point p`, `var p` → `Point p`
- **기본 이동 전용** (`@copy struct 이름 { ... }`로 복사 허용 표시, §10-4 확정)
- **소멸자 `destroy { ... }` (RAII, 확정)**:
  - `struct 이름 { ... destroy { ... } }` 형태로 **struct당 최대 1개** 정의한다.
  - `.h`의 struct 내부에 `~이름();`으로 선언하고, `.cpp`에 `이름::~이름() { ... }`로 정의한다.
  - `destroy`가 있는 struct는 **항상 이동 전용**이다 (`@copy`와 함께 쓰면 `E2007`).
  - `destroy` 본문 안에서 **필드 `mov`는 금지**한다 (자동 소멸과 이중 해제 방지).
  - **상속 시 소멸 순서**: C++11 기본 규칙에 따라 **자식 `~Child()` → 부모 `~Parent()` 역순**으로 자동 실행된다.
  - C++11에서 사용자 선언 소멸자가 있으면 암묵적 이동 연산자가 억제되므로, **Rule of 5**에 따라 복사 생성자/대입을 `= delete`, 이동 생성자/대입을 `= default`로 명시 생성한다.
- `@copy` 전파: `@copy struct`의 모든 필드는 원시 타입, `@copy struct`, 또는 `T?`/`Result<T, E>`여야 하며 `destroy`가 없어야 한다(`E2007`). `T?`/`Result<T, E>`의 payload가 이미 복사 가능하므로(v0.3) `Optional<T>`/`Result<T, E>` 그대로 생성한다. 단, struct 리터럴에서 **`Result` 필드는 생략할 수 없다**(`E2009`)
- 이동 전용 struct 생성 (Rule of 5 — `destroy` 포함 시에도 동일):
  `S(const S&) = delete; S(S&&) = default; S& operator=(const S&) = delete; S& operator=(S&&) = default;` (및 `destroy` 있을 때 `~S();`)
- `@copy` struct 생성:
  `S(const S&) = default; S(S&&) = default; S& operator=(const S&) = default; S& operator=(S&&) = default;`
- `var s; s = expr;` 형태의 전체 값 대입은 위 대입 연산자에 의존한다 (이동 전용은 이동 대입)

```rust
let p = Point { x: 1 };
p.x = 2;                       // ✗ let 인스턴스 필드 수정
```

```rust
impl Point {
    fn get(self) -> i32 { return self.x; }   // ✓ 불변 receiver → const 메서드
    fn set(mut self, v: i32) { self.x = v; }  // ✓ 가변 receiver → non-const
}
```
```cpp
// .h — struct 내부 선언, .cpp에 Name:: 메서드로 정의
struct Point {
    int x;
    explicit Point(int x = 0);
    int get() const;
    void set(int v);
};
// .cpp
int Point::get() const { return x; }
void Point::set(int v) { x = v; }
```
```rust
impl Point { fn x() {} }        // ✗ E4004 메서드-필드 이름 충돌
```

### 상속 확장
- `struct Child: Parent` **단일 상속**만, `super.f()`로 **직계 부모** 메서드 호출 (조상까지는 탐색하지 않음, `A::f()`), `E4003`
  - 조상 메서드가 필요하면 중간 부모가 메서드를 노출한다
- 정적 바인딩, 가상 함수·vtable 없음
- 순환 상속 금지
- **리터럴 → C++11 생성자 + 초기화 리스트로 통일**
  1. 모든 struct에 필드 **선언 순서**대로 인자를 받는 `explicit` 생성자 자동 생성
  2. 부모가 있으면 초기화 리스트 맨 앞에 `: Parent(부모 필드...)` 배치
  3. Cibal 리터럴의 필드 나열 순서는 자유, 생성 시 선언 순서로 재배열
  4. 생략 필드는 기본값 인자로 채움
  5. 기본 인자는 **`.h` 선언에만** 붙이고 `.cpp` 정의에는 붙이지 않음
  6. `using Parent::Parent;`는 자동 생성 생성자와 인자가 겹쳐 모호해지므로 적용하지 않음

```rust
struct Parent { x: i32 = 0; }
struct Child: Parent { tag: i32 = 0; }

let c = Child { tag: 7, x: 1 };   // ✓ 순서 자유 → Child(1, 7)
```
```cpp
// .h
struct Parent {
    int x;
    explicit Parent(int x = 0);
};
struct Child : Parent {
    int tag;
    explicit Child(int x = 0, int tag = 0);
};
// .cpp
Parent::Parent(int x) : x(x) {}
Child::Child(int x, int tag) : Parent(x), tag(tag) {}
// 호출부: const Child c = Child(1, 7);
```
```cpp
// ✗ .cpp에 기본 인자 중복 금지
Child::Child(int x = 0, int tag = 0) : Parent(x), tag(tag) {}
```
```rust
struct A: B, C { }               // ✗ E1002 단일 상속만
struct A: B { } struct B: A { }  // ✗ E4001 순환 상속
```

---

## 7. 소유권·빌림

**확정된 규칙**
- `let` / `var`: 불변 소유 / 가변 소유 (`const T` / `T`)
- `brw`: 불변 빌림 → `const T&`
- `mut`: 가변 빌림 → `T&` (**바인딩 선언 위치** 기준). 매개변수 위치의 `mut`은 가변 소유 매개변수(값 의미, §4) — 두 위치의 의미가 다르다 (v0.3)
- `mov`: 이동 → `static_cast<T&&>(x)` (**`<utility>` 미포함**). **`var` 소유 식별자에만** 허용 (v0.3 확정) — `let`은 `const T`로 생성되므로 이동할 수 없다 (`E3007`)
- struct 기본 이동 전용, 복사 허용은 `@copy struct`로 표시 (§6)
- 이동 전용 struct: `S(const S&) = delete; S(S&&) = default; S& operator=(const S&) = delete; S& operator=(S&&) = default;`

| Cibal | C++11 생성 |
|---|---|
| `brw r = x;` | `const int& r = x;` |
| `mut r = x;` | `int& r = x;` |
| `mov x` | `static_cast<T&&>(x)` |

### 소유권·빌림 세부 (확정)

- **배타 규칙 (Rust 스타일)**: `brw`는 동시 여러 개 허용, `mut`은 단 하나만, `brw`와 `mut`은 공존 불가. 생성 코드에 별도 비용 없이 AST 검증 단계에서만 검사한다.
- **빌림 수명**: **렉시컬 스코프**. 빌림은 선언된 블록 끝까지 유지되고 블록 종료 시 해제된다. 생성되는 C++11 참조의 수명과 일치한다.
- **상태**: `Own`(`let`=불변 / `var`=가변), `Shared`(`brw` → `const T&`), `Unique`(`mut` → `T&`), `Moved`.

| 전이 | 허용 조건 |
|---|---|
| `let` / `var` 선언 | 초기값 필수, **동일 스코프 중복 금지**(`E3001` — 중첩·형제 블록 섀도잉은 허용, 매개변수도 함수 최상위 스코프로 간주) → `Own` |
| `brw r = x` | `x`에 `Unique` 빌림이 없으면 허용 → `r`은 `Shared` (**필드 단위 추적**: `s.x` 빌림 시 `s.y` 수정·이동 가능, 인덱스 `a[i]`는 배열 전체 단위) |
| `mut r = x` | `x`가 `var`이고 빌림자가 **0명**일 때만 → `r`은 `Unique` |
| 중첩 빌림 (`brw`/`mut` 변수를 다시 빌림) | 위와 같은 배타 규칙 적용 |
| `mov x` | `x`가 **`var` 소유**이고 빌림자가 **0명**일 때만 → `x`는 `Moved` (`let`은 `E3007`) |
| `x = e` 대입 | `x`가 `var`이고 빌림자가 **0명**일 때만 |
| 블록 종료 | 해당 블록의 빌림 전부 해제, 소유자의 빌림자 수 감소 |

- **`Moved`는 영구 종료**: `mov` 이후 원본은 읽기·대입·빌림·재`mov` 전부 금지(`E3006`), 블록 끝까지 유지된다. 재초기화로 되돌리지 않는다.
- **`mov` 허용 위치**: **`var`로 선언된 소유 식별자에만** 허용한다 (v0.3 확정, `E3007`). `let`, 빌림 변수, 임의의 값 식은 금지한다.
- **분기 합류**: **보수적 수렴**. 한 분기라도 `Moved`가 되면 합류 후에도 `Moved`로 취급한다.
- **루프 합류 (v0.3)**: 보수적 수렴도 동일하게 적용한다 — 본문 끝에서 `Moved`면 루프 후에도 `Moved`. 루프 내부에서 선언된 바인딩(루프 변수·`brw`/`mut`/`if let`)은 매 반복 새로 만들어져 상태를 이월하지 않는다. 같은 루프 본문에서 `mut`으로 빌림 중인 변수에 대입하면 `E3005`/`E3008`. 분석으로 안전성을 보장할 수 없는 경우 거부하는 것을 기본으로 한다.

### nil 가능 타입·좁힘 (확정)

- `T?`는 **값 타입 `T`에만** 붙일 수 있다 (`brw`/`mut` 참조는 저장소로 못 넣음, `E2005`).
- 값 생성은 명시적 표기만 허용: `some e` → `Optional<T>(e)`, `nil` → `Optional<T>()`. `T`↔`T?` 암묵 변환 없음.
- `T?`의 payload `T`는 **복사 가능 타입만** (v0.3 확정)이므로 `some e`는 lvalue·rvalue 모두 복사 래핑으로 동작하고, `some mov x` 표기는 없다 (이동 전용 `T`는 `E2013`).
- 좁힘은 **`if let v = x { }`** 문법을 쓰고, 값을 **빌림**으로 꺼낸다.
  - `if let v = x` → `if (x.has) { const T& v = x.value; ... }`
  - `x`가 `var`이고 `if let mut v = x` → `if (x.has) { T& v = x.value; ... }`
- `v`는 §7 빌림 배타·렉시컬 수명 규칙을 그대로 따르며, 블록을 나가면 `x`는 그대로 유효하다.
- `if let` 대상은 `T?`여야 한다 (`E2004`).

생성 파일 상단에 공통 템플릿을 삽입한다 (STL·`<utility>`·`new` 미사용). v0.3: payload가 복사 가능하므로 lvalue 래핑 생성자(`const T&`)를 제공하고, 복사·이동 대입까지 4종 모두 정의한다:
```cpp
template<typename T>
struct Optional {
    bool has;
    T value;
    Optional() : has(false), value() {}
    explicit Optional(const T& v) : has(true), value(v) {}
    Optional(const Optional&) = default;
    Optional(Optional&&) = default;
    Optional& operator=(const Optional&) = default;
    Optional& operator=(Optional&&) = default;
};
```
`OptionalCopy`는 v0.3에서 제거했다 — payload가 복사 가능 타입으로 한정되어 복사 성질을 별도 타입으로 전파할 필요가 없다. `value()` 기본 초기화는 모든 payload가 기본 생성 가능하다는 보장으로 항상 유효하다.

### Result<T, E> · 오류 taint (확정)

- `T?`와 **별도 타입으로 공존**한다: `T?`는 '값 없음', `Result<T, E>`는 '오류 원인 `E` 포함'. `T`·`E`는 복사 가능 값 타입만 허용한다 (v0.3 확정, `E2013`).
- **`ok e` / `err e`**로만 생성하며, 기본 생성자는 **없다** ('원인 없는 실패' 방지). payload가 복사 가능하므로 `ok e`/`err e`는 lvalue·rvalue 모두 복사 래핑으로 동작한다.
- 오류 전파는 **`?` 연산자 없이 명시적 분기만** 허용한다 (`if let ok` / `if let err` + `return err e;`). §4의 '명시적 `return`, 모든 경로 반환' 규칙을 그대로 유지한다.
- 오류 전파 예: `if let err e = r { return err e; }` → `if (!r.is_ok) { return Result<T, E>(ErrTag(), e); }`. `E`가 복사 가능하므로 좁힘 빌림 `e`를 `err e`로 복사 반환할 수 있다 — 이동 전용 오류의 역방향 반환 문제는 v0.3에서 존재하지 않는다.
- 좁힘은 §10-2와 동일하게 **빌림**으로 처리한다:
  - `if let ok v = r` → `if (r.is_ok) { const T& v = r.value; ... }`
  - `if let err e = r` → `if (!r.is_ok) { const E& e = r.error; ... }`
  - `r`이 `var`이고 `if let mut ok v = r` → `T& v = r.value;`
- **taint는 별도 표시 추적이 아니라 타입으로 강제**한다. `Result` 안의 `T`/`E`에 접근하는 유일한 경로가 `if let` 좁힘이므로, 오류 확인 없이 값을 쓰는 코드는 타입 검사 단계에서 막힌다.
- 배타·수명·이동 규칙은 §7을 그대로 따른다. `Result`는 복사 가능(대입 연산 포함)하고, struct 필드로 쓰일 때 리터럴에서 생략할 수 없다(`E2009`). `if let` 대상이 `Result`가 아니면 `E2006`.

생성 파일 상단에 공통 템플릿을 삽입한다. v0.3: payload가 복사 가능하므로 `T == E`여도 `ok` 생성자(인자 태그 없음)와 `ErrTag` 생성자가 모호해지지 않는다 — `ErrTag`는 `err` 경로 구분용으로 유지하고 `OkTag`는 제거했다:
```cpp
struct ErrTag {};

template<typename T, typename E>
struct Result {
    bool is_ok;
    T value;
    E error;
    explicit Result(const T& v) : is_ok(true), value(v), error() {}
    Result(ErrTag, const E& e) : is_ok(false), value(), error(e) {}
    Result(const Result&) = default;
    Result(Result&&) = default;
    Result& operator=(const Result&) = default;
    Result& operator=(Result&&) = default;
};
```
`value()`/`error()` 기본 초기화는 payload 기본 생성 보장으로 항상 유효하다 (검토 P0-5 해결).

### `@raw` 인라인 C++11 블록 (확정)

레거시 C++11 API·포인터·라이브러리를 직접 호출하기 위한 탈출구다. **캡처 목록을 명시한 블록 단위**로 작성하며, **타입 명시 즉시 실행 C++11 람다**로 생성해 경계를 강제 격리한다.

```rust
@raw(val a, mov m, mut b, brw c) {
    // 순수 C++11 원문 코드
    b += static_cast<int>(a) + c;
}
```
```cpp
// 생성 코드 (C++11 표준 즉시 실행 람다, C++14 init-capture/제네릭 auto 미사용)
[](int a, MyType m, int& b, const int& c) {
    // 순수 C++11 원문 코드
    b += static_cast<int>(a) + c;
}(a, static_cast<MyType&&>(m), b, c);
```

| 캡처 표기 | Cibal 진입 조건 (정적 검사) | 람다 매개변수 / 전달 인자 | 블록 종료 후 상태 |
|---|---|---|---|
| `val x` | 복사 가능 타입(원시/`@copy`), `Moved` 아님 | `T x` / `x` (값 복사) | 원본 `x` 유지 |
| `mov x` | `x`가 `var` 소유, 빌림자 0명 (`E3007`/`E3008`) | `T x` / `static_cast<T&&>(x)` | 원본 `x`는 `Moved` |
| `mut x` | `x`가 `var`, 빌림자 0명 (`E3005`/`E3008`) | `T& x` / `x` (가변 참조) | 빌림 해제 |
| `brw x` | `x`에 `Unique` 빌림 없음 (`E3005`) | `const T& x` / `x` (불변 참조) | 빌림 해제 |

- **`@raw` 반환값 계약 (`-> T`)**: 값을 돌려받을 때는 식 형태로 `@raw(...) -> T { ... }`를 사용한다. C++11 후행 반환 타입 즉시 실행 람다(`[](...) -> T { ... }(...)`)로 생성되며, 본문 안의 `return`은 람다 반환값이다.
  ```rust
  let out: i32 = @raw(brw a) -> i32 {
      return a * 2;
  };
  ```
  ```cpp
  const int out = [](const int& a) -> int {
      return a * 2;
  }(a);
  ```
- **최상위 `@raw { ... }` 블록**: 함수 밖 최상위에 선언하면 생성 `.cpp` 상단(자기 `.h` include 직후)에 원문 그대로 방출한다. 레거시 C/C++11 헤더 include 및 외부 선언 연동용이다.
  ```rust
  @raw {
      #include <math.h>
      extern "C" int legacy_init(int mode);
  }
  ```
- `@raw() { ... }` 또는 `@raw { ... }`: 캡처 없는 순수 C++11 블록 (`[]() { ... }();`).
- **캡처 격리 강제**: 람다 캡처 절 `[]`가 비어 있으므로, `@raw(...)`에 적지 않은 바깥 Cibal 변수는 타겟 컴파일러가 컴파일 시점에 거부한다.
- **본문 처리**: `{ ... }`는 중괄호 깊이 카운팅(문자열/주석 내부 `{`/`}` 무시)으로 캡처해 파싱·타입·소유권·`strict11` 검사를 건너뛰고 `.cpp`에 그대로 방출한다. 문법·C++11 위반 오류는 타겟 컴파일 단계(`E9002`)에서 보고한다.
- **제약**: 람다 본문이므로 `@raw` 안에서 바깥 함수로의 `return`이나 바깥 루프로의 `break`/`continue`는 사용할 수 없다.
- C++14의 제네릭 람다(`auto` 매개변수)와 초기화 캡처(`[x = std::move(x)]`)는 C++11 호환을 위해 사용하지 않는다.

---

## 8. 3단 대조표 · 진단

### 8.1 Cibal → AST(예시) → C++11

| Cibal | AST 노드(예시) | 생성 `.h` / `.cpp` |
|---|---|---|
| `i32` | `TypeRef{Name:"i32"}` | `int` (+ 상단 `static_assert`) |
| `let x = 10;` | `BindingStmt{Kind:let, Inferred:"i32"}` | `const int x = 10;` |
| `var y: i32 = 2;` | `BindingStmt{Kind:var}` | `int y = 2;` |
| `fn f(mut x: i32) -> i32 { return x; }` | `FnDecl` | `.h`: `int f(int x);`<br>`.cpp`: `int f(int x) { return x; }` |
| `fn get(self) -> i32` (`impl Point`) | `FnDecl{Receiver:self}` | `.h`: struct 내부 `int get() const;`<br>`.cpp`: `int Point::get() const { ... }` |
| `brw r = x;` / `mut r = x;` | `BorrowStmt` | `const int& r = x;` / `int& r = x;` |
| `mov x` | `MoveExpr` | `static_cast<T&&>(x)` |
| `for i in 0..n { }` | `ForStmt{Range}` | `for (int i = 0; i < (n); ++i) { }` |
| `let c = Child { tag: 7, x: 1 };` | `BindingStmt + ObjectLit` | `const Child c = Child(1, 7);` |
| `struct Child: Parent` | `StructDecl{Super}` | `.h`: `struct Child : Parent { ... };` |
| `super.f()` | `SuperCallExpr` | `Parent::f();` |
| `let x: i32? = some 10;` | `BindingStmt + SomeExpr` | `const Optional<int> x = Optional<int>(10);` |
| `let x: i32? = nil;` | `BindingStmt + NilExpr` | `const Optional<int> x = Optional<int>();` |
| `if let v = x { ... }` | `IfLetStmt` | `if (x.has) { const int& v = x.value; ... }` |
| `let r: Result<i32, i32> = ok 1;` | `ResultExpr{Ok}` | `const Result<int, int> r = Result<int, int>(1);` |
| `if let ok v = r { ... }` | `IfLetStmt{Ok}` | `if (r.is_ok) { const int& v = r.value; ... }` |
| `if let err e = r { return err e; }` | `IfLetStmt{Err} + ReturnStmt` | `if (!r.is_ok) { return Result<int, int>(ErrTag(), e); }` |
| `let big: i64 = 10;` | `BindingStmt{Expected:"i64"}` | `const long big = 10L;` |
| `let a: i8 = (x as i8) + (y as i8);` | `BinaryExpr` | `const signed char a = static_cast<signed char>((x) + (y));` |
| `1.5 as i32` | `CastExpr` | `static_cast<int>(1.5)` |
| `const MAX: i32 = 10;` | `ConstDecl` | `constexpr int MAX = 10;` |
| `enum Err { None, Fail }` | `EnumDecl` | `enum class Err { None, Fail };` |
| `let s: str = "hi";` | `BindingStmt` | `const char* s = "hi";` |
| `var a: [3]i32 = [1, 2, 3];` | `BindingStmt + ArrayLit` | `Array<int, 3> a = { { 1, 2, 3 } };` |
| `fn id[T](x: T) -> T { return x; }` | `FnDecl{TypeParams}` | `.h`: `template<typename T> T id(T x) { return x; }` |
| `struct Box[T] { val: T; }` | `StructDecl{TypeParams}` | `.h`: `template<typename T> struct Box { T val; ... };` |
| `isize` / `usize` / `rawptr` | `TypeRef` | `long` / `unsigned long` / `void*` |
| `destroy { ... }` (`struct S`) | `DestroyDecl` | `.h`: `~S();`<br>`.cpp`: `S::~S() { ... }` |
| `@raw(val a, mov m, mut b, brw c) { ... }` | `RawBlockStmt` | `[](int a, MyType m, int& b, const int& c) { ... }(a, static_cast<MyType&&>(m), b, c);` |
| `@raw(brw a) -> i32 { return a * 2; }` | `RawExpr` | `[](const int& a) -> int { return a * 2; }(a)` |
| 최상위 `@raw { #include <math.h> }` | `RawDecl` | `.cpp` 상단(자기 `.h` include 직후)에 원문 방출 |

**공통 생성 규칙**
- `struct` 선언과 `fn`/메서드 시그니처는 `.h`, 본문은 `.cpp`. `impl` 메서드는 `.h`에서 struct 내부에 선언하고 `.cpp`에 `이름::메서드`로 정의 (§6)
- 출력 파일명: `<입력>.cib` → `<입력>.h` + `<입력>.cpp`. 생성 `.h`에는 include guard(`#ifndef CB_<이름대문자>_H`)를 붙이고, 생성 `.cpp`는 자기 `.h`를 include하며, **자식 struct의 `.h`는 부모 헤더를 include**한다 (v0.3)
- **전방 선언(Hoisting)**: `.h`에서 `struct` 전방 선언과 함수 시그니처를 먼저 방출해, 선언 순서 무관·상호 재귀 함수/구조체를 지원한다.
- 공통 템플릿(`Optional`/`Result`/`ErrTag`/`Array`)은 **실제로 `T?`, `Result<T, E>`, `[N]T`를 사용한 생성 `.h`에만** 1회 조건부 삽입한다. `static_assert`는 정수 타입을 쓰는 `.h`에 1회 삽입한다.
- 제네릭 함수·메서드·`struct`의 정의는 C++11 템플릿 가시성 규칙에 따라 `.h`에 방출한다.
- 정수 리터럴은 매핑 타입에 맞는 접미사를 붙여 생성한다 (`i64`→`10L`, `u64`→`10UL`), 실수 리터럴 `f32`→`1.5f` (v0.3)
- `i8`/`i16` 피연산자의 산술식은 C++ 정수 승격으로 타입이 어긋나지 않도록 **매핑 타입의 `static_cast`로 감싼다** (v0.3)
- 모든 이항식에 괄호 부착
- 전역 심볼: 단일 파일 내 충돌은 `E1005`/`E1003`으로 잡는다. 여러 파일을 링크할 때의 전역 충돌은 타겟 링커 오류로 드러나 `E9002`로 보고한다 (v0.3)
- `#line` 역매핑 지시문은 **삽입하지 않는다** (생성 코드 가독성 유지, Cibal 오류는 트랜스파일러가 원래 위치로 보고)

### 8.2 진단 코드 체계

형식: `파일:줄:컬럼: error[코드]: 메시지` (stderr, **첫 오류에서 중단**)

**검증 순서 (고정, v0.3)**: 렉서 → 파서 → 이름/타입 → 소유권 → 코드 생성 → 타겟 컴파일. 앞 단계에서 나온 진단이 있으면 뒤 단계는 실행하지 않는다.

| 코드 | 의미 | 예시 메시지 |
|---|---|---|
| `E1001` / `E1002` | 렉서 / 파서 | `unexpected token '}'` |
| `E1003` | 이스케이프 후 식별자 충돌 | `identifier conflict after escaping: 'CB_x'` |
| `E1004` | `main` 반환 타입 누락·오답 (`-> void` 포함) | `main must have signature 'fn main() -> i32'` |
| `E1005` | 최상위 중복 정의 | `duplicate definition: 'foo'` |
| `E2001` | 타입 불일치 | `expected 'i32', found 'f32'` |
| `E2002` | `bool`이 아닌 조건 | `condition must be 'bool', found 'i32'` |
| `E2003` | 프로파일 금지 기능 | `feature 'new' is disabled in profile 'strict11'` |
| `E2004` | `if let` 대상이 `T?`가 아님 | `if let requires an optional value, found 'i32'` |
| `E2005` | `T?`에 참조 타입 사용 | `optional type requires a value type` |
| `E2006` | `if let ok/err` 대상이 `Result`가 아님 | `if let ok requires a Result value, found 'i32?'` |
| `E2007` | `@copy` struct에 이동 전용 필드 | `copyable struct 'S' has non-copyable field 'child'` |
| `E2008` | 허용되지 않은 캐스트 | `cast from 'S' to 'i32' is not allowed` |
| `E2009` | `Result` 필드 초기화 생략 | `Result field 'r' must be explicitly initialized` |
| `E2010` | 리터럴이 기대 타입 표현 불가 | `literal '300' not representable in 'i8'` |
| `E2011` | range 끝점이 `i32`가 아님 | `range endpoint must be 'i32', found 'i64'` |
| `E2012` | 알 수 없는 타입 | `unknown type 'Foo'` |
| `E2013` | *(폐지 — 이동 전용 payload 허용)* | *(번호 보존)* |
| `E3001` | 섀도잉 | `shadowing is not allowed: 'x'` |
| `E3002` | `let` 재대입 | `let binding 'x' cannot be reassigned` |
| `E3003` | 미선언 식별자 | `undeclared identifier 'foo'` |
| `E3004` | 초기화 누락 | `binding 'z' must be initialized` |
| `E3005` | 빌림 배타 위반 | `cannot borrow 'x' as mutable while borrowed` |
| `E3006` | 이동 후 재사용 | `use of moved value 'x'` |
| `E3007` | `mov` 대상 위반 (`var` 소유만) | `mov requires a mutable owned binding ('var'), found 'let x'` |
| `E3008` | 빌림 중 이동·대입 | `cannot move or assign 'x' while borrowed` |
| `E4001` | 순환 상속 | `cyclic inheritance: 'A' -> 'B' -> 'A'` |
| `E4002` | 보류 기능 사용 | `virtual methods are not supported in v0.3` |
| `E4003` | 직계 부모에 없는 `super.` 호출 | `super method 'f' not found in 'Parent'` |
| `E4004` | 메서드 이름이 필드·다른 메서드와 충돌 | `method 'x' conflicts with field or method in 'Point'` |
| `E5001` | `@realtime` 함수/메서드 내부 힙 할당 금지 | `heap-allocating call 'String.from' is forbidden inside @realtime` |
| `E5002` | `@realtime` 내부 암묵적 힙 해제(소유 바인딩·재대입·소유 매개변수) 금지 | `local binding 'x' owns a heap type inside @realtime and would be implicitly freed at scope exit` |
| `E5003` | `@realtime` 내부 비실시간 함수/메서드·블로킹 내장 호출 금지 | `call to non-@realtime function 'foo' inside @realtime` |
| `E9001` / `E9002` | 입력 / 타겟 컴파일러 실패 | `C++11 compiler rejected generated code` |
| `W2001` | 미사용 반환값 *(경고, v0.4-1)* | `unused return value of type 'i32'; use 'let _ = ...;' to discard` |
| `W2002` | 큰 `@copy struct` 암묵 복사 *(경고, v0.4-1, ≥ 64B)* | `implicit copy of large @copy struct 'Big' (64 bytes)` |
| `W2003` | 도달 불가 코드 *(경고, v0.5)* | `unreachable statement after return/break/continue` |

종료 코드: 성공·경고만 `0`, 진단 오류 `1`, 도구 실패(입력 파일 없음·쓰기 실패 등) `2`. 타겟 컴파일러 거부(`E9002`)는 **진단 오류 `1`**로 종료한다.
경고 형식: `파일:줄:컬럼: warning[코드]: 메시지` (stderr, 컴파일을 중단하지 않는다).

### 8.3 미검사 UB · 비보장 목록

아래 항목은 Cibal 트랜스파일러가 정적·동적으로 차단하지 않으므로 작성자가 직접 지켜야 한다.

| 항목 | 무효화 / 위반 조건 | 현재 검사 여부 |
|---|---|---|
| `@raw` 내부 부작용 · 불변식 | C++11 원문 내부의 힙 할당, 포인터 오용, 캡처된 `mut` 변수 불변식 훼손 | **미검사 UB** (표시 자체가 계약, 구문/타입 오류만 `E9002`) |
| 정수 `0` 나눗셈 · 과도한 시프트 | 정수 `/ 0`, `% 0`, 음수 또는 비트폭 이상의 `<<` / `>>` | **미검사 UB** (C++11 백엔드 위임) |
| 평가 순서 의존 식 | `f(inc(), inc())`, 같은 식 안의 부작용 순서 의존 | **비보장** (C++11 컴파일러 위임) |
| `i8`/`u8` 비트 폭 가정 | 1바이트 = 8비트 가정 (`<climits>` 미포함으로 `CHAR_BIT == 8` 정적 검사 불가) | **환경 전제** (x86_64 LP64는 8비트) |

---

## 9. 작성 후 체크리스트

1. [ ] `let` 재대입 없음, 모든 바인딩에 초기값 있음
2. [ ] 타입 명시 또는 추론 가능, 암묵 변환 없음
3. [ ] `return` 필수, 모든 경로에서 반환, 반환 생략 시 `void` (`main`은 `-> i32` 필수)
4. [ ] `if`/`while` 조건은 `bool`, 제어문 본문 `{}` 필수
5. [ ] `for i in 0..n`은 끝값 제외, `break`/`continue`는 루프 내만
6. [ ] `self`/`mut self` 구분, `let`/`var` 인스턴스 가변성 일치
7. [ ] 상속은 단일만, 순환 없음
8. [ ] 리터럴은 필드 선언 순서로 생성자 호출, 기본 인자는 `.h`에만
9. [ ] 이동 전용 값 복사 없음, `mov`는 **`var` 소유에만** 사용, `brw`·`mut` 표기 사용, 배타·이동 후 재사용·분기·루프 합류 규칙 준수
10. [ ] `T?`는 값 타입에만, `some`/`nil`로 명시 래핑(이동 전용은 `some mov x`), `if let` 빌림 좁힘 안에서만 값 사용
11. [ ] `Result<T, E>`는 `ok`/`err`로만 생성, `?` 없이 `if let ok`/`if let err`로 명시 전파, 리터럴에서 `Result` 필드 생략 없음(`E2009`)
12. [ ] `@copy` struct는 선언 앞에 표기, 모든 필드가 복사 가능(`E2007`)
13. [ ] 캐스트는 `expr as T`, 기본 값 타입 사이에서만 사용(`E2008`)
14. [ ] 검사 통과 → 타겟 C++11 컴파일러로 컴파일 검증
15. [ ] `impl` 메서드는 `.h`에서 struct 내부 선언, `.cpp`에 `이름::메서드`로 정의, 이름 충돌 없음(`E4004`)
16. [ ] 리터럴은 기대 타입을 따르되 범위 검사(`E2010`), 이항 연산은 같은 타입끼리, `for` range 끝점은 `i32`(`E2011`)
17. [ ] `@raw(...) { ... }`는 필요한 Cibal 변수만 `val`/`mov`/`mut`/`brw`로 캡처하고, 값 반환이 필요하면 `-> T` 식 형태, 외부 헤더/선언은 최상위 `@raw { ... }`를 사용 (순수 C++11, C++14 람다 문법 미사용)
18. [ ] `destroy { ... }`는 이동 전용 struct에만 사용(`@copy` 동시 지정 금지, `E2007`), Rule of 5 명시 생성

---

## 10. 확정 완료된 `[미정]` 항목 (확정 이력)

우선순위 순으로 하나씩 확인해 **전부 확정**했다. 새 세션은 §9 체크리스트와 구현 단계부터 이어가면 된다.

> **[주의]** 아래는 **v0.2 확정 이력**이다. 그중 payload 범위(P0-1)·`mov` 대상(P0-2) 등 일부는 **v0.3에서 §12 결정으로 개정**되었다 — 현재 규칙은 §3·§6·§7 본문이 우선한다.

**추측하지 말고 하나씩 사용자에게 확인한다.** ← v0.2에서는 완료

1. ~~**소유권·빌림 세부**~~ → **확정 (§7 참고)**: Rust 스타일 배타, 렉시컬 수명, 상태 전이 표, `Moved` 영구 종료, `mov`는 소유 변수만, 분기 보수적 수렴
2. ~~**nil 가능 타입·흐름 좁힘**~~ → **확정 (§3·§7 참고)**: `T?` = `Optional<T>`/`OptionalCopy<T>`, `some`/`nil`, `if let` 빌림 좁힘
3. ~~**에러 taint**~~ → **확정 (§7 참고)**: `Result<T, E>`/`ResultCopy<T, E>` + `ok`/`err` + `if let` 빌림 좁힘, `?` 없이 명시 전파, taint는 타입으로 강제
4. ~~**`@copy` 표시 문법**~~ → **확정 (§6 참고)**: `@copy struct S { ... }`, 모든 필드 복사 가능 요구(`E2007`), `OptionalCopy`/`ResultCopy` 전파
5. ~~**명시 캐스트 문법**~~ → **확정 (§2·§8 참고)**: `expr as T` → `static_cast<T>(expr)`, 기본 값 타입 사이만(`E2008`)
6. ~~**제약 프로파일 허용 기능 목록 상세**~~ → **확정 (§1 참고)**: `strict11` 단일 프로파일, 템플릿·`static_assert` 허용, 설정 교체 구조만 유지
7. ~~**`super.`가 조상 호출까지 허용되는지**~~ → **확정 (§6 참고)**: 직계 부모만, 조상 미탐색(`E4003`)
8. ~~**비교 체이닝 금지 / 대입 문장 전용**~~ → **확정 (§2 참고)**: 둘 다 금지(`E1002`)
9. ~~**식별자 이스케이프 규칙**~~ → **확정 (§2 참고)**: 충돌 시에만 `CB_` 접두, 2차 충돌은 `E1003`
10. ~~**`#line` 역매핑**~~ → **확정 (§8 참고)**: 삽입하지 않음
11. ~~**모듈·import·진입점 `main`**~~ → **확정 (§4 참고)**: 단일 파일 입력, `import` 없음, `fn main() -> i32`만 허용(`E1004`)
12. ~~**렉서 세부 및 연산자 우선순위**~~ → **확정 (§2 참고)**: `//`·비중첩 `/* */`, ASCII 식별자, 단순 리터럴, C++11 표준 우선순위

---

## 11. 설계 결정 메모 (Dmin-AI-SPEC.md 대조)

> v0.2 시점의 결정 기록이다. v0.3에서 개정된 항목(P0-1·P0-2·P1-6·P1-10 등)은 §12가 우선한다.

| 항목 | Dmin | 본 스펙 결정 | 이유 |
|---|---|---|---|
| 범위 표기 `0..n` | 끝값 포함 (`0..<n`이 끝 제외) | **끝값 제외 유지** | 대조표·생성 규칙 전체가 `i < (n)`에 맞춰져 있어 변경 파급이 큼 |
| 다형성 | `object` + `interface` + `dyn T` | **상속 없음, 단일 상속 + `super.` 확장** | 레거시 환경에서 fat pointer·런타임 vtable 비용 회피, 가상 함수 보류 |
| 기본 복사 정책 | 일반 object 이동 전용, `@copy` 예외 | **기본 이동 전용 채택** | C++11 `= delete` / `&&`로 복사 버그를 컴파일 시점에 차단 |
| 가변 인자·receiver | `mut x`, `mut self` | **`mut`로 통일** | `brw`/`mut` 빌림 체계와 키워드 일관 (`var x`·`var self`에서 변경) |
| 정수 타입 | 고정 폭 → D 타입 | **기본 타입 매핑 + `static_assert`** | 헤더 의존을 줄이려는 레거시 목적, `<cstdint>` 미포함 |
| `mov` 구현 | `_dm_move_*` 헬퍼 | **`static_cast<T&&>(x)`** | `<utility>` 없이 C++11 이동 의미론 사용 |
| 상속 리터럴 | 리터럴 없음 | **생성자 + 초기화 리스트** | C++11은 부모가 있는 struct를 집계 초기화할 수 없음 |
| 상속 생성자 | — | **`using Parent::Parent` 미적용** | 자동 생성 생성자와 인자가 겹쳐 `Child(1)` 호출이 모호해짐 |
| nil 가능 타입 | — | **`Optional<T>` / `OptionalCopy<T>` + `if let` 빌림 좁힘** | `new`·STL 금지 환경에서 값 저장소로 구현하고, 좁힘을 빌림으로 처리해 이동 전용 타입과 충돌 회피 |
| 에러 taint | 오류 전파 표시 | **`Result<T, E>` + `if let ok/err`, 타입으로 강제** | 예외·`?` 없이 §4의 명시적 return 규칙을 유지하면서 미확인 오류 사용을 컴파일 전에 차단 |
| 채택한 문서 형식 | 규칙 → 표 → 예시 → 금지 예시, 3단 대조표, 진단 코드, 체크리스트 | 전부 반영 | 한 문서만으로 설계·구현 이어가기 위함 |

---

## 12. v0.3 변경 이력 (`SPEC_REVIEW.md` 반영)

검토 문서의 P0~P2 전 항목을 반영했다. 사전 결정: **payload는 복사 가능 타입만**, **`mov`는 `var` 소유만**, **LP64 ABI 강제**, **P0+P1+P2 전체 수정**.

| 검토 항목 | v0.3 결정 | 반영 위치 |
|---|---|---|
| P0-1 lvalue 래핑·오류 전파 | `Optional`/`Result`의 payload를 **복사 가능 타입**(원시·`@copy struct`)으로 한정. `const T&` 생성자 제공, `OptionalCopy`/`ResultCopy`/`OkTag`/`some mov`/`ok mov` 제거. 빌림 `e`를 `err e`로 복사 반환 가능 | §3·§7 |
| P0-2 `let`+`mov` 충돌 | `mov`를 **`var` 소유 식별자 전용**으로 제한 (`let` = `const T`는 이동 불가, `E3007`) | §7·§8.2 |
| P0-3 대입 연산자 누락 | special member 4종을 모두 명시: 이동 전용은 복사 삭제·이동 기본, `@copy`는 4종 기본 | §6·§7 |
| P0-4 `impl` 메서드 위치 | `.h`에서 struct 내부 선언, `.cpp`에 `이름::메서드` 정의. `E4004`(이름 충돌)·`super` 호출 문맥 검증 추가 | §4·§6·§8 |
| P0-5 반대쪽 멤버 기본 생성 | 복사 가능 payload로 자동 해결(기본 생성 가능 보장). `Result` 필드는 리터럴에서 명시 초기화 필수(`E2009`) | §6·§7 |
| P1-6 `mut` 이중 의미 | 문법 위치로 구분: 매개변수 위치 `mut` = 가변 소유 매개변수(값), 선언 위치 `mut` = 가변 빌림. 참조 매개변수는 미지원 | §4·§7 |
| P1-7 리터럴·산술·range | contextual literal typing(`E2010`), 이항 연산은 같은 Cibal 타입만, `i8`/`i16` 생성 시 `static_cast` 래핑, range 끝점은 `i32` 전용(`E2011`)·매 반복 평가 | §2·§3·§5·§8 |
| P1-8 문법 표기 | EBNF식 문법 개요 추가, 단문/블록 문장 구분, 필드 구분자 고정(선언 `;`·리터럴 `,`), prefix/`as` 우선순위 확정, `if let`에 `else` 없음 | §2 |
| P1-9 소유권 합류 | 루프 보수적 합류, 루프 내부 바인딩은 매 반복 신규, `mut` 빌림 대입 금지, 섀도잉 금지 범위를 모든 바인딩으로 확장 | §7 |
| P1-10 정수 폭 | **LP64 ABI 강제**, 정확한 `static_assert`(`== 4`/`== 8`), 대상 환경 명시 | §1·§3 |
| P2-11 파일 생성 | include guard, `.cpp`의 `.h` include, 자식 `.h`의 부모 헤더 include, 파일 명명 규칙, 템플릿 1회 삽입, 전역 심볼 충돌 기준 | §8 |
| P2-12 진단 순서 | 검증 순서 고정(렉서→파서→이름/타입→소유권→생성→타겟 컴파일), `E1005`·`E2009`~`E2013`·`E4004` 추가, 종료 코드 기준 명확화 | §8.2 |

---

## 13. v0.4-1 확정 확장

v0.4-1에서 확정·반영된 문법 및 진단 규칙이다.

1. **명시적 반환값 폐기 (`let _ = expr;`)**
   - `_`는 바인딩을 생성하지 않으며 같은 스코프에서 여러 번 사용할 수 있다(`E3001` 비적용).
   - `init` 식의 타입·소유권 검사는 그대로 수행된다.
   - 생성 코드: `static_cast<void>(<expr>);`
2. **경고 코드 체계 (`W2001`, `W2002`)**
   - `W2001`: 비-`void` 함수/메서드/`@raw` 식의 반환값을 문장으로 버릴 때 경고 (`let _ = ...;`로 억제).
   - `W2002`: LP64 추정 크기 64바이트 이상인 `@copy struct`를 `let` 바인딩 또는 `return`에서 암묵 복사할 때 경고.
   - 경고는 컴파일을 중단하지 않으며 종료 코드는 `0`이다.
3. **`orelse` 기본값 폴백 (`expr orelse fallback`)**
   - `lhs`는 `T?` 또는 `Result<T, E>`여야 하며(아닐 경우 `E2004`), `rhs`는 `T`에 대입 가능해야 한다.
   - 전체 식의 타입은 `T`이며, `lhs`는 1회만 평가되고 `rhs`는 값이 없을 때(`!has` / `!is_ok`)에만 평가된다.
   - 우선순위는 `||`보다 낮으며 우결합이다.
   - 생성 코드: 즉시 실행 C++11 람다 (`const Optional<T>&` / `const Result<T, E>&` 수명 연장).
4. **`defer` 문장 (`defer { ... }` / `defer expr;`)**
   - 현재 스코프 종료 시(조기 `return`, `break`, `continue` 포함) **역순(LIFO)**으로 실행된다.
   - 생성 코드: STL을 사용하지 않는 소형 C++11 RAII 가드(`CB_Defer<F>` + `cb_make_defer`, `active` 플래그 이동 생성자 포함).

---

## 14. v0.4-2 확정 확장

v0.4-2에서 확정·반영된 연산자 및 축약 문법이다.

1. **범위 멤버십 (`x in start..end`)**
   - 반열린 구간 `[start, end)` 검사 (`x >= start && x < end`), 결과 타입은 `bool`.
   - 우선순위는 비교 연산자 수준(`&&`·`||`보다 높음).
   - `x`, `start`, `end`는 호환되는 정수 타입이어야 한다.
   - `x`가 부수효과가 있을 수 있는 식일 경우 즉시 실행 C++11 람다로 1회만 평가한다.
2. **거듭제곱 연산자 (`**`)**
   - 우선순위는 `*`/`/`/`%`보다 높으며 **우결합**이다 (`2 ** 3 ** 2` = `2 ** (3 ** 2)` = `512`).
   - 정수형은 `<cmath>` 없이 인라인 `cb_pow_i<T>`(분할 정복)로 생성하고, 부동소수형은 `<cmath>`의 `std::pow`를 사용한다.
3. **점-enum 축약 (`.Variant`)**
   - 기대 타입이 `enum`으로 확정된 문맥(`let c: Color = .Red;`, `return .Red;`, `c = .Green;`, `c == .Red`)에서 enum 이름을 생략할 수 있다.
   - 기대 타입이 없거나 해당 enum에 없는 변형 이름이면 오류(`E2001`)를 보고한다.

---

## 15. v0.4-3 확정 확장

v0.4-3에서 확정·반영된 제어·시스템 확장 기능이다.

1. **`match` 문장**
   - `match expr { <pattern> => { ... }, ... }` (본문은 블록 또는 단일 식 가능).
   - 지원 패턴: `ok v` / `err e` (`Result<T, E>`), `some v` / `nil` (`T?`), `.Variant` / `Enum.Variant` (`enum`), 리터럴(`i32`/`bool`/`char`), 와일드카드(`_`).
   - 각 팔(arm)은 독립 스코프를 가지며 `mov` 상태는 분기 간 보수적으로 합류한다.
   - 생성 코드: `if`/`else if`/`else` 체인(C++11 호환, fallthrough 없음).
2. **`@raw(out x)` 캡처 모드**
   - `var` 바인딩(현재 `Owned` 또는 `Moved` 상태)만 허용한다(`let`·빌림 중 거부: `E3007`/`E3008`).
   - `@raw(out x)` 이후 `x`의 소유 상태는 `Owned`(`OwnVar`)로 복귀한다.
   - 생성 코드: 가변 참조 매개변수(`T& x`).
3. **`@link("...")` 및 `@cfg(...)`**
   - `@link("m");`: `.cpp` 상단에 `// @link("m")` 메타 주석 출력(strict11 유지).
   - `@cfg(linux | unix | windows | macos | debug) <item>`: 생성 코드(`.h`/`.cpp`)의 해당 항목을 `#if defined(...)` / `#endif`로 감싼다.

---

## 16. v0.5 확정 확장

v0.5에서 확정·반영된 나머지 확장 기능이다.

1. **값을 반환하는 `match` 식**
   - `let x = match expr { ok v => v, err e => -e };`
   - 각 팔(arm)은 공통 타입의 식을 반환해야 한다.
   - 생성 코드: 즉시 실행 C++11 람다 (`if`/`else if`/`else`).
2. **제네릭 `where` 제약 절**
   - `fn f[T](x: T) -> T where T: Copy { ... }`, `struct S[T] where T: Copy { ... }`, `impl[T] S[T] where T: Copy { ... }`
   - 문맥 키워드 `where` 사용(기존 식별자 충돌 없음). 각 타입 매개변수가 `type_params`에 선언되어 있는지 검증(`E2012`).
   - 생성 코드: `template<...>` 상단에 `// where T: Bound` 주석 보존.
3. **`W2003` 경고 (도달 불가 코드)**
   - 같은 블록 내 `return`/`break`/`continue` 이후에 나타나는 문장에 `W2003` 경고(컴파일 중단 없음).
4. **`orelse` 제어문 분기 (`return` / `break` / `continue`)**
   - `let x = opt orelse return err 1;` / `let x = opt orelse break;` / `let x = opt orelse continue;`
   - 생성 코드: 람다 없이 직선형 `if (!_cb_o_N.has) { return ...; }` (`Result`는 `!_cb_o_N.is_ok`), `value` 1회 평가.

---

## 17. v0.6 확정 확장 (메모리 할당 · `str` · 이동 전용 `String`)

B안(명시적 C 힙 래퍼 + 이동 전용 RAII)과 할당 실패 처리 **방식 2(Rust 스타일: 기본 `abort` + `try_*` `Result<T, AllocErr>`) + 방식 4(전역 OOM 핸들러 훅)**을 확정·반영한다.

1. **할당 런타임 (무STL C++11, `<stdlib.h>`·`<stdio.h>`·`<string.h>`)**
   - `enum class AllocErr { OutOfMemory = 1, Overflow = 2 };`
   - 기본 OOM 핸들러 `cb_default_oom(bytes)`는 `stderr`에 메시지 출력 후 `abort()`한다.
   - `cb_set_oom_handler(handler)`로 전역 OOM 핸들러 훅을 교체할 수 있다 (`nullptr` 전달 시 기본 핸들러 복구).
   - `cb_oom(bytes)`는 현재 핸들러 호출 후 `abort()`를 보장한다.
2. **`str` 내용 비교 및 길이**
   - `str == str` / `str != str`는 포인터 비교가 아니라 내용 비교(`cb_str_eq`)를 수행한다.
   - `s.len() -> usize`는 널 제외 바이트 길이(`cb_str_len`)를 반환한다.
3. **이동 전용 소유 문자열 `String`**
   - Rule of 5(복사 `= delete`, 이동 `= default`/수동 이전, `~String()`에서 `free`).
   - `@copy struct`의 필드로 사용할 수 없다(`E2007`).
   - `T?` / `Result<String, E>`의 payload로 사용할 수 있다.
   - 기본 API:
     - `String.from(s: str) -> String` *(OOM 시 `cb_oom`)*
     - `String.try_from(s: str) -> Result<String, AllocErr>` *(OOM 시 `err AllocErr.OutOfMemory`)*
     - `s.len() -> usize`, `s.cap() -> usize`, `s.is_empty() -> bool`, `s.as_str() -> str`
     - `s.push_str(other: str)`, `s.try_push_str(other: str) -> Result<bool, AllocErr>`
     - `s.push_char(c: char)`, `s.clear()`
     - `s1 == s2`, `s1 != s2` (내용 비교)

---

## 18. v0.7 확정 확장 (`print` / `println` · `f"..."` 문자열 보간)

`str`(뷰, 힙 할당 0)와 `String`(소유, 힙 할당)을 명확히 구별한다.

1. **`print(...)` / `println(...)` (무힙 스트리밍 출력)**
   - `<stdio.h>`의 `printf`로 직접 출력하며 **힙 할당 및 OOM이 없다**. 반환 타입은 `void`.
   - `println()`(인자 없음)은 줄바꿈만 출력한다.
   - 리터럴 내 `{expr}` 보간과 `{{`·`}}` 이스케이프를 지원한다.
   - `{expr}` 슬롯에서는 `i8`~`u64`, `f32`/`f64`, `bool`, `char`, `str`, `String`(내부 `.as_str()` 호출)을 모두 허용한다.
2. **`f"..."` 보간 문자열 (소유 `String` 생성)**
   - 명시적 `f` 접두사가 있는 보간 리터럴만 힙 `String`을 생성한다(숨겨진 할당 0).
   - 생성 코드: 2-pass `snprintf`(길이 측정 → `reserve_extra` → 기록, 실패 시 `cb_oom`).
3. **`String` → `str` 전달 규칙**
   - 일반 함수 호출은 암묵 변환 없이 `s.as_str()`를 명시한다.
   - 단, `print`/`println`/`f"..."`의 `{s}` 슬롯에서만 `String`과 `str`을 모두 허용한다.

---

## 19. v0.8 확정 규칙 (함수 매개변수 `brw` 디폴트 · 대입 A안)

1. **함수 매개변수 `brw` 디폴트**
   - `fn show(s: String)` / `fn draw(p: Point)`처럼 `brw`를 생략하면 구조체·`String`·`Optional`·`Result`·배열 매개변수는 자동으로 **읽기 전용 빌림(`const T&`)**으로 생성된다.
   - 원시 타입(`i8`~`usize`, `f32`/`f64`, `bool`, `char`, `str`, `rawptr`, `enum`)은 ABI 효율을 위해 값(`T`)으로 전달한다(명시적 `brw`를 적으면 `const T&`).
   - 가변 빌림(`mut`)과 소유권 이전(`mov`)은 항상 명시한다.
2. **로컬 바인딩/대입 (A안)**
   - `@copy` 타입: `let y = x;`는 값 복사(원본 유지).
   - 이동 전용 타입(`String`, `@copy` 없는 `struct`, `destroy` 포함 `struct`): `let y = x;` / `y = x;`는 `E3007`로 거부하며, 반드시 **`let y = mov x;`** (`var` 전용) 또는 `brw r = x;`를 명시해야 한다.
3. **숫자 리터럴 밑줄 접미사 (보조 옵션)**
   - 정수: `10_i8` ~ `10_usize` (`0xFF_u8`, `0b1010_u8`, `1_000_i64` 포함), 실수: `0.5_f32`, `3.14_f64`.
   - `0.5_i32`처럼 실수 리터럴에 정수 접미사를 붙이는 손실 변환은 거부(`E1001`)하며, **`0.5 as i32`**를 사용한다.

---

## 20. v0.9 확정 규칙 (DX 편의성 1차)

1. **복합 대입 연산자**: `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`, `<<=`, `>>=` (`target = target op rhs` 역설탕화, `let` 불변 `E3002`·빌림 중 대입 `E3008` 동일 적용).
2. **CLI 서브커맨드**: `cibal check <file.cib>`(검증만), `cibal build <file.cib>`(`.h`/`.cpp` 생성, 기존 `cibal <file.cib>` 호환), `cibal run <file.cib>`(검증 → 임시 디렉터리 생성 → `clang++`/`g++ -std=c++11` 컴파일 → 실행).
3. **`for` 루프 편의성**: 포함 범위 `for i in 0..=n`(`i <= n`), 인덱스 생략 `for _ in 0..n`(중첩 `E3001` 비적용).

---

## 21. v1.0-alpha 확정 규칙 (친절한 진단 · `Vec<T>`)

1. **소스 줄 + `^` 캐럿 진단 출력**: CLI(`cibal check/build/run`)는 오류·경고 시 해당 소스 줄과 `^` 위치 표시를 함께 출력한다 (`Display` 단행 형식은 유지).
2. **동적 배열 `Vec<T>` (이동 전용, 무STL C++11)**:
   - v0.6 할당 런타임(`malloc`/`realloc`/`free`, `cb_oom`, `AllocErr`)을 그대로 재활용한다.
   - 복사 `= delete`, 이동 생성/대입, `~Vec()`에서 살아있는 원소 소멸자 호출 후 `free`.
   - `@copy struct` 필드로 사용 불가(`E2007`).
   - API: `var v: Vec<T> = Vec.new();`, `v.push(x)`, `v.try_push(x) -> Result<bool, AllocErr>`, `v.pop() -> T?`, `v.len() -> usize`, `v.cap() -> usize`, `v.is_empty() -> bool`, `v.clear()`, `v[i]`.

---

## 22. v1.1 확정 규칙 (단독 `{ ... }` 스코프 · 상위 섀도잉 금지 · `W2003` 블록 전파)

1. **단독 스코프 블록 (`{ ... }`)**: 함수 본문 내에서 Rust처럼 `{ ... }`로 빌림·`defer`·RAII 수명을 즉시 제한할 수 있다 (뒤 `;` 없음).
2. **상위 스코프 섀도잉 금지 (`E3001`)**: 형제 블록(`{ let i = 1; } { let i = 2; }`, 연속 `for i`)은 허용하되, **현재 스코프보다 상위(부모) 스코프에 존재하는 변수 이름 재선언은 금지**한다 (`{ brw x = x; }` 등 이름 기반 빌림 혼란 원천 차단).
3. **`W2003` 블록 종료 전파**: `{ return 1; } let dead = 2;`처럼 무조건 종료하는 단독 블록 뒤의 문장에도 `W2003` 경고를 발생시킨다 (조건부 종료 `{ if c { return 1; } }` 뒤에는 경고 없음).

---

## 23. v1.2 확정 규칙 (최소 정적 트레이트)

`strict11` 원칙(vtable·RTTI·동적 다형성 없음)을 지키면서 컴파일 타임 인터페이스 계약을 제공한다.

1. **선언**: `trait Drawable { fn draw(self); }` (메서드 시그니처만 선언, 본문 없음).
2. **구현**: `impl Drawable for Circle { fn draw(self) { ... } }`.
   - `trait`가 요구하는 모든 메서드를 빠짐없이 구현해야 하며 반환 타입도 일치해야 한다(`E2001`).
   - 존재하지 않는 트레이트는 `E2012`.
3. **제네릭 호출 검증**: `fn render[T](item: T) where T: Drawable` 호출 시, 구체 타입이 `Drawable`을 구현하지 않으면 `E2001`로 거부한다.
4. **코드 생성 (오버헤드 0)**: `trait` 자체는 C++11 코드를 방출하지 않고, `impl Trait for Target` 메서드는 기존 `Target::method(...)`로 생성된다 (`template<typename T>` 정적 바인딩).

---

## 24. v1.3 확정 규칙 (모듈 시스템: `1파일 = 1모듈` · `pub` · `import` 자동 빌드)

1. **`1파일 = 1모듈`**: `math.cib` → `math.h` / `math.cpp` (`import net.http;` → `net/http.cib`).
2. **`pub` 명시 공개**: `pub fn`, `pub struct`, `pub enum`, `pub trait`, `pub const`만 외부 모듈에 공개된다. `pub` 없는 선언은 모듈 내부 전용이다.
3. **`import` 문법**:
   - `import math;` → `math.add(1, 2)` (`namespace math`)
   - `import math as m;` → `m.add(1, 2)` (`namespace m = math;`)
   - `import math { add, Point };` → `add(1, 2)` (`using math::add;`)
4. **순환 `import` 금지 (`E4001`)**: `a -> b -> a` 순환 의존성은 컴파일 오류로 거부한다.
5. **전이적 자동 빌드·링크**: `main.cib` → `service.cib` → `math.cib`처럼 연쇄 `import`된 모든 의존 모듈을 `cibal build/run main.cib`가 재귀 탐색해 1회씩 트랜스파일하고 자동으로 컴파일·링크한다. 단, 이름 공간은 격리된다(`main`에서 `math`를 직접 부르려면 `import math;` 명시).

---

## 25. v1.4 확정 규칙 (`for-in` 순회 · `cibal fmt` · 코어 6종 · 크로스 플랫폼 / LLP64)

1. **컬렉션 `for-in` 순회 (`Stmt::ForEach`)**:
   - `for x in arr { ... }`, `for n in vec { ... }`, `for _ in [7, 8, 9] { ... }` 형태를 지원한다.
   - 대상 타입은 고정 배열 `[N]T` 또는 `Vec<T>`여야 하며(그 외 `E2001`), 루프 변수 `x`는 요소에 대한 읽기 전용 빌림(`const auto&`)으로 바인딩된다.
   - 생성 코드의 `Array<T, N>` 템플릿에 `unsigned long len() const { return N; }`를 포함한다.
2. **모듈 네임스페이스·코드젠 안전화**:
   - 임포트 모듈의 C++11 네임스페이스는 `cb_mod_<leaf>` 접두어를 사용해 `<time.h>`의 `time()` 등 C 표준 심볼과의 충돌을 방지한다.
   - `Codegen::set_imported_fn_rets()`로 임포트된 모듈 함수의 반환 타입을 코드젠에 전달한다.
3. **`cibal fmt` 포매터 및 진단 `help:` 힌트**:
   - `cibal fmt [--check|--stdout] <file.cib>`: 4칸 들여쓰기, 연속 빈 줄 정리, 주석·문자열·`@raw` 블록 원형 보존.
   - `Diagnostic::help_hint()`: 주요 에러·경고(`E1004`, `E2001`, `E2004`, `E2006`, `E2007`, `E2009`, `E2011`, `E3001`~`E3002`, `E3005`~`E3008`, `E4001`, `E5001`~`E5003`, `W2001`~`W2003`)에 `= help:` 한 줄 힌트를 출력한다.
4. **코어 라이브러리(`lib/core/`) 6종 및 크로스 플랫폼 드라이버**:
   - `core.fs`, `core.time`, `core.math`, `core.env`, `core.io`, `core.strutil` (C++ STL 의존성 0개).
   - `fs`, `time`, `env`의 `@raw` 블록은 Windows(`#ifdef _WIN32`) 및 구형 macOS(`<10.12`: `gettimeofday`/`mach_absolute_time`) 분기를 포함한다.
   - `cibal run`은 모든 로드된 모듈의 `@link("...")` 선언을 중복 제거해 `-l<lib>`로 자동 전달하고, Windows에서 실행 파일에 `.exe` 확장자를 붙인다.
5. **`<stdint.h>` 고정 폭 타입 (LP64 / LLP64 양립)**:
   - `i64` → `int64_t`(`0LL`), `u64` → `uint64_t`(`0ULL`), `isize` → `intptr_t`, `usize` → `uintptr_t`.
   - 헤더 상단 `static_assert`는 `sizeof(int32_t) == 4`, `sizeof(int64_t) == 8`, `sizeof(char) == 1`로 검증한다.
   - `printf` 보간은 `%lld`/`%llu` + `static_cast<long long>` / `static_cast<unsigned long long>`을 사용한다.
6. **기존 미결 항목 확정**:
   - 중복 필드 진단 코드: `E1005`.
   - `@copy` struct의 `T? = nil`, `Result<T, E> = ok 0` 선언 기본값 허용 (리터럴에서 `Result` 초기화 생략 시 `E2009` 유지).
   - 이동 전용 `T?` payload 허용 결정에 따라 `fail_move_payload.cib`를 `examples/pass/pass_move_payload.cib`로 전환 (`examples/pass/` 23개, `examples/fail/` 24개).

---

## 26. v1.5 확정 규칙 (`@realtime` 정적 검증 · 디버그 `CB_RTGuard`)

오디오·게임 등 실시간 콜백에서 힙 할당·암묵적 해제·블로킹 호출이 섞이지 않도록 `@realtime` 지시어를 도입한다.

1. **문법**: 최상위 `@realtime fn`, `@realtime pub fn`, `@realtime @cfg(...) fn`, 그리고 `impl` 블록 내 `@realtime fn` 메서드를 지원한다.
2. **정적 검증 (`RealtimeChecker`, `E5001`~`E5003`)**:
   - **`E5001` (힙 할당 금지)**: `f"..."`, `String.from`/`try_from`, `Vec.new`, `.push`/`.try_push`/`.push_str`/`.push_char`/`.try_push_str` 금지.
   - **`E5002` (암묵적 힙 해제 금지)**: `String`, `Vec<T>`, `destroy` 블록 보유 struct(및 이를 필드로 포함한 struct)의 로컬 바인딩·재대입·소유(`Value`) 매개변수를 금지한다. `brw`/`mut` 빌림 매개변수는 허용한다.
   - **`E5003` (비실시간/블로킹 호출 금지)**: 비-`@realtime` 함수/메서드 및 `print`/`println` 호출을 금지한다. 단, O(1) 읽기 전용 내장 메서드(`.len()`, `.cap()`, `.is_empty()`, `.as_str()`)는 허용한다.
   - **모듈 경계**: `import`한 모듈의 `pub @realtime fn`을 전파해 호출을 허용한다.
3. **`@raw` 탈출구 계약**: `@realtime` 내부의 `@raw` 블록 본문은 정적 검사하지 않는다.
4. **디버그 런타임 가드 (`CB_RTGuard`)**:
   - `#ifndef NDEBUG` 빌드에서 `thread_local int` 중첩 깊이로 `@realtime` 진입/탈출을 추적한다 (`-DNDEBUG` 릴리스 빌드에서는 빈 구조체, 오버헤드 0).
   - `String::reserve_extra` 및 `Vec::grow`에서 깊이가 0보다 크면 `stderr`에 `cibal fatal: heap allocation (...) inside @realtime`를 출력하고 즉시 `abort()`한다.

---

## 27. v1.6 확정 규칙 (빌드 프로파일 · 경계 검사 · `mut` 별칭 차단 · `core.dsp`)

1. **CLI 빌드 프로파일**: `cibal run [--debug|--release] [--boundscheck] <source.cib>`
   - `--debug`(기본): `-g` (`CB_RTGuard` 및 경계 검사 활성).
   - `--release`: `-O2 -DNDEBUG` (`CB_RTGuard` 및 경계 검사 비활성, 오버헤드 0).
   - `--boundscheck`: `--release`에서도 `-DCB_BOUNDSCHECK=1`로 `Array`/`Vec` 인덱스 경계 검사 유지.
2. **호출 지점 `mut` 인자 별칭 차단 (`E3005`)**:
   - `OwnershipChecker::check_call_aliasing()`이 함수/메서드(`self`/`mut self` 포함) 호출 시 인자 경로를 비교해, `mut`–`mut` 또는 `mut`–`brw`의 경로가 겹치면(`a` vs `a`, `a` vs `a.b`) `E3005`로 거부한다. 서로 다른 필드(`a.x` vs `a.y`)는 허용한다.
3. **`lib/core/dsp.cib`**:
   - 전 함수가 `@realtime pub fn`인 순수 DSP 모듈(`clamp_sample`, `lerp`, `smoothstep`, `db_to_lin`, `lin_to_db`, `midi_to_hz`, `hz_to_midi`, `soft_clip`). 힙 할당·STL 의존성 0개.

---

## 28. v1.7 확정 규칙 (`for` 순회 확장: `mut` · 인덱스 바인딩)

1. 문법: `for x in iter`, `for mut x in iter`, `for i, x in iter`, `for i, mut x in iter`.
2. 인덱스 변수 `i`의 타입은 `usize`(`uintptr_t`), 불변 바인딩이다.
3. `for mut x in iter`에서 `iter`가 `let` 불변 바인딩이면 `E3002`로 거부한다. `var` 컨테이너는 요소 참조를 `auto&`로 바인딩해 제자리 수정할 수 있다.
4. 범위 루프(`a..b`, `a..=b`)에는 `mut`·인덱스 바인딩을 허용하지 않는다(`E1002`).

---

## 29. v1.8 확정 규칙 (`let v = f() else err e { ... };` 에러 변환 이탈)

1. 문법: `let v = expr else err e { ... };` (`var`, 타입 어노테이션 `let v: T = ...`, 와일드카드 `else err _` 지원).
2. `expr`의 타입은 `Result<T, E>`여야 한다(그 외 `E2006`).
3. `else err e` 본문에서 `e: E`는 불변 바인딩이며, 본문은 반드시 `return`/`break`/`continue`로 이탈해야 한다(미이탈 시 `E2001`).
4. 성공 시 `v: T`가 바깥 스코프에 바인딩된다.

---

## 30. v1.9 확정 규칙 (`Span<T>` 슬라이스/뷰 타입)

1. **`Span<T>`**: 소유권이 없는 연속 메모리 뷰 `{ T* ptr; uintptr_t len_val; }`. C++ STL 의존성 0개.
2. **생성·조작**:
   - `[N]T`와 `Vec<T>` 모두 `.as_span() -> Span<T>` 제공.
   - `Span<T>` 메서드: `.len() -> usize`, `.is_empty() -> bool`, `.slice(start, end) -> Span<T>`, 인덱스 `s[i]` (`cb_bounds_check` 적용).
   - `for x in sp`, `for mut x in sp`, `for i, x in sp`, `for i, mut x in sp` 순회 지원.
3. **`@realtime` 허용**: 비소유 뷰이므로 힙 할당·암묵적 해제 없이 `@realtime` 오디오/게임 버퍼 함수에서 직접 사용 가능하다.

---

## 31. v2.0 확정 규칙 (페이로드 있는 `enum` / Tagged Union + `match` 바인딩)

1. **문법**: `enum Event { NoteOn(i32), Gain(f32), Stop, }`
2. **생성**: `Event.NoteOn(60)` → `Event::NoteOn(60)`, 단위 변형 `Event.Stop` / `.Stop` → `Event::Stop()`.
3. **`match` 바인딩**: `Event.NoteOn(n) => ...` 및 점 축약 `.NoteOn(n) => ...` 모두 지원(`match` 문장·식 공통).
4. **C++11 코드젠**: `std::variant`/STL 없이 `struct { enum class Tag { ... }; Tag _tag; union { ... }; static ... }` 태그 유니온으로 방출한다. 페이로드 없는 기존 `enum`은 `enum class`를 유지한다.

---

## 32. v2.1 확정 규칙 (함수 기본 매개변수)

1. **문법**: `fn add_scaled(a: i32, b: i32 = 10, scale: i32 = 1) -> i32`
2. **제약**: 기본값이 있는 매개변수 뒤에는 기본값이 없는 매개변수가 올 수 없다(`E1002`). 기본값 식의 타입은 매개변수 타입과 일치해야 한다.
3. **코드젠**: C++11 표준 규칙에 따라 `.h` 선언에만 ` = <default>`를 방출하고 `.cpp` 정의에서는 생략한다.

---

## 33. v2.1 확정 규칙 (내장 `test` 블록 · `cibal test`)

1. **문법**: 최상위 `test "이름" { ... }` (이름 생략 시 `"unnamed"`). 블록 내장 `assert(cond: bool)` 제공.
2. **CLI**: `cibal test [--release] [--boundscheck] <source.cib>` 실행 시 각 `test` 블록을 호출하고 `[PASS]` / `[FAIL]` 및 `N passed, M failed` 요약을 출력한다(실패 시 exit 1).
3. **제로 오버헤드**: 일반 `cibal build`/`run`에서는 `test` 블록 코드를 방출하지 않는다.

---

## 34. v2.1 확정 규칙 (튜플 · 구조분해)

1. **문법**: 타입 `(A, B)` / `(A, B, C)`, 리터럴 `(a, b)` / `(a, b, c)` (2~3개 원소; 단일 `(x)`는 일반 괄호 식).
2. **구조분해**: `let (q, r) = divmod(17, 5);` / `var (a, b) = ...;`, 와일드카드 `_` 지원. 원소 수 불일치 시 `E2001`.
3. **코드젠**: STL `std::tuple` 없이 `#ifndef CB_RT_TUPLE`(`CB_Tuple2`/`CB_Tuple3`, `cb_make_tuple`)로 방출한다.

---

## 35. v2.1 확정 규칙 (람다 · 클로저)

1. **문법**:
   - 식 본문: `let add = |a: i32, b: i32| a + b;`
   - 블록 본문: `let mul = |x: i32| -> i32 { return x * scale; };`
   - 무인자: `let zero = || 42;`
2. **타입 검증**: `Ty::Fn(params, ret)`로 인자 수·타입과 반환 타입을 정적 검증한다.
3. **코드젠**: C++11 람다 `[&](...) [-> T] { ... }` 및 `const auto` 바인딩으로 방출한다 (STL `std::function` 미사용).
4. **블록 제어문(v2.2)**: 람다 블록 본문 내 `if`/`else`, `for`(`..`/`..=`), `for..in`, `while`, `break`/`continue`, `let _`, 블록 중첩을 `emit_lambda_stmt`로 생성한다.

---

## 36. v2.2 확정 규칙 (`Span<T>` 뷰 무효화 · 탈출 분석 · 실시간 코어 · `cibal lsp`)

1. **`Span<T>` 뷰 무효화 정적 차단 (`E3008`)**:
   - `as_span()` 및 파생 `.slice()`로 생성된 뷰는 원본 `Vec`/배열에 대한 공유 빌림(`BorrowEntry::span_owner`)으로 스코프 수명 동안 추적한다.
   - 뷰가 살아 있는 동안 원본 `Vec`의 `push`, `try_push`, `clear`, `pop` 호출 및 `mov`/`=` 대입을 `E3008`로 거부한다. 스코프 종료 후에는 허용된다.
2. **`Span<T>` 탈출·라이프타임 분석 (`E3008`)**:
   - `struct` 필드 및 `enum` 페이로드에 `Span<T>`(옵셔널·배열·튜플·제네릭 중첩 포함) 저장을 금지한다.
   - 대입문으로 `Span` 뷰를 `struct` 필드에 저장하거나 내부 스코프 원본을 외부 스코프 `var`에 대입하는 탈출을 거부한다.
   - `return` 시 `brw`/`mut`/`self`/`mut self`/`Span<T>` 매개변수가 아닌 지역 변수 또는 값 소유 매개변수에서 유래한 `Span` 반환을 거부한다.
   - 함수 간 추론 체인(`fn_span_ret_params`, 다중 출처 `resolve_span_origins`): `Span<T>`를 반환하는 함수의 빌림 매개변수들을 보수적으로 모두 추적해 `get_view(v)`, `id_span(s1)`, `outer_view(v)`, `pick(v1, v2, flag)` 반환값에도 동일한 무효화/탈출 규칙을 적용한다.
   - 현재 한계: `impl` 메서드 반환 `Span` 체인 및 모듈 경계 `pub fn` 전파는 단일 모듈 자유 함수 기준으로만 검사한다.
3. **실시간/동시성 코어 확장 & 바인딩**:
   - `lib/core/atomic.cib`: 무STL `@realtime` `AtomicI32`/`AtomicU64` (`__atomic_*` / MSVC `_Interlocked*`).
   - `lib/core/ringbuf.cib`: 256슬롯 Lock-free SPSC `@realtime` `RingBufferF32`.
   - `lib/core/arena.cib`: 4096바이트 고정 버퍼 `@realtime` `ScratchArena` 범프 할당기.
   - `lib/vendor/sdl2.cib`: `@link("SDL2")` 실제 SDL2 C 바인딩 + `examples/realtime_demo.cib` 통합 데모.
4. **크로스 플랫폼 CI**:
   - `.github/workflows/ci.yml` (`ubuntu-latest`/`windows-latest`/`macos-latest`, macOS `<10.12` `-mmacosx-version-min=10.11` 컴파일 경로 포함). 실제 Windows/macOS 러너 실행은 미검증.
   - `lib/core/fs.cib`의 `unsigned long` 캐스트를 LLP64 호환 `uintptr_t`로 교정.
5. **`cibal lsp` 서버**:
   - 외부 크레이트 0개 stdio JSON-RPC 2.0 서버 (`transpiler/src/lsp.rs`): `initialize`/`shutdown`/`exit`, `didOpen`/`didChange`/`didSave`/`didClose` 실시간 진단(`help_hint` 포함), `formatting`, `hover`, `definition`, `completion`.
6. **스레드 · 뮤텍스 · 조건변수 (`lib/core/thread.cib`)**:
   - POSIX `pthread` / Win32(`#ifdef _WIN32`) 기반 무STL 래퍼(`@link("pthread")`): `ThreadHandle`(`thread_spawn_raw`/`thread_join`/`thread_is_valid`), `Mutex`(`mutex_new`/`mutex_lock`/`mutex_unlock`/`mutex_free`), `CondVar`(`cond_new`/`cond_wait`/`cond_signal`/`cond_broadcast`/`cond_free`).
   - 통합 샘플: `examples/audio_callback_demo.cib` (`SDL_OpenAudioDevice` 440Hz 사인파 콜백 + OS 스레드 조인 + `RingBufferF32` + `AtomicU64`; CLAP은 SDK 미설치로 미구현).
7. **패키지 · 의존성 관리 (`cibal.toml`, `cibal init`)**:
   - 외부 크레이트 0개 TOML 부분집합 파서 (`transpiler/src/pkg.rs`): `[package]`(`name`, `version`, `entry`) 및 `[dependencies]` 로컬 경로 의존성(`foo = { path = "../foo" }` 또는 `foo = "../foo"`) 지원.
   - `cibal init <dir>`로 `<dir>/cibal.toml` 및 `<dir>/src/main.cib` 생성. 인자 없이 `cibal check`/`build`/`run`/`test` 실행 시 현재/상위 `cibal.toml`의 `entry` 사용.
   - `src/lib.cib` 엔트리 의존성은 파일 스템(`lib`) 대신 의존성 이름으로 헤더(`#include "<dep>.h"`)를 연결한다.
8. **코드젠 모듈 구조**:
   - `transpiler/src/codegen/`을 `mod.rs`(코어·런타임·테스트), `header.rs`, `types.rs`, `stmt.rs`, `expr.rs` 5개 모듈로 분할.
   - `ExprKind::Lambda` 블록 본문은 별도 중복 함수 없이 `self.emit_stmts`를 직접 재사용한다.

---

## 37. v2.3 확정 규칙 (C FFI 확장 · `str[i]` · Named Args · Swift식 모듈)

1. **C FFI 선언문**:
   - `@header("math.h");` → `.cpp` 상단에 `#include <math.h>` 방출.
   - `extern type Name;` → 전역 스코프 `struct Name;` 전방 선언 및 `::Name*` 타입 매핑 (`nil` 비교·대입 허용, `@copy` 가능).
   - `extern struct Name { ... }` → C++ 구조체 재정의 없이 `::Name{ ... }` 집합체 초기화 방출 (`@copy` 가능).
   - `extern fn` / `@realtime extern fn`: C 함수 직접 호출(`::name(...)`). `brw`/`mut extern struct` 인자는 호출 시 자동으로 `&(...)` 포인터로 전달한다.
2. **`str` 바이트 인덱싱 & `orelse` 이동 수정**:
   - `s[i]`는 `u8` (`static_cast<uint8_t>((s)[i])`)을 반환한다.
   - `String?` / `Vec<T>?` 등 이동 전용 타입의 `orelse`는 `const &` 복사 대신 값 바인딩 + `static_cast<T&&>(_cb_o.value)`로 이동한다.
3. **선택적 이름 있는 인자 (Named Arguments)**:
   - 호출부 `f(b: 3, a: 10)` 또는 `f(10, b: 3)` 지원. 이름 있는 인자 뒤에 위치 인자는 올 수 없다(`E1002`).
   - 미정의 라벨·중복 라벨은 `E2001`로 거부하며, 코드젠에서 선언 순서대로 자동 재정렬한다.
4. **Swift 스타일 모듈 임포트 & 별칭**:
   - `import mod;`: 모든 `pub` 심볼을 현재 스코프에 바로 개방하면서 동시에 `mod.*` 네임스페이스 호출도 유지한다.
   - `import mod as alias;`: `alias.*` 별칭 네임스페이스로만 접근한다.
   - `import mod { a, b };` / `import mod { * };`: 선택 임포트 및 명시적 와일드카드 임포트 지원.
   - `import mod { orig as local };`: 심볼 단위 별칭 지원(함수는 `fn_aliases`로 `cb_mod_<leaf>::orig(...)` 직접 치환).
   - 크로스 모듈 `impl` 메서드, `pub struct` 필드 정보(`set_imported_structs`), 매개변수 라벨, `@realtime` 속성을 2패스(타입 → 함수/상수/`impl`)로 전파한다.
5. **CLI `cibal clean`**:
   - OS 임시 폴더(`env::temp_dir()`) 내 `cibal_run_*` / `cibal_test_*` 디렉터리를 일괄 삭제한다.
6. **보일러플레이트 감축 & 가독성 확장**:
   - **필드명 단축**: `Struct { x, y, w, h }`는 `Struct { x: x, y: y, w: w, h: h }`와 동일하게 파싱한다.
   - **기본값 빈 리터럴**: 모든 필드에 기본값이 있는 구조체는 `RingBufferF32 {}`, `AtomicU64 {}`, `ScratchArena {}`로 초기화할 수 있다.
   - **그룹 임포트**: `import core.{atomic, ringbuf, arena, dsp};`는 각 하위 모듈에 대한 `import core.<submod>;`로 확장한다.
   - **크로스 모듈 `impl` 메서드 반환 타입 추론**: `Codegen::method_rets`를 전파해 `var ren = win.create_renderer();`처럼 반환 타입을 자동 추론한다.
   - **크로스 모듈 `@realtime` 메서드 전파**: `RealtimeChecker::set_imported_realtime_methods`를 통해 임포트된 `@realtime` 메서드를 허용하며, 힙 소유 타입(`Vec`/`String`)이 아닌 `@realtime` 커스텀 `.push()`(`RingBufferF32::push`)를 `E5001` 예외로 허용한다.

> 아래 항목은 **v0.3 구현 범위에 포함되지 않는** 설계 후보이다 (`Dmin` 보완 작업 지시서에서 채택). 도입 시에는 먼저 설계안(문법·예시·기존 코드 영향·구현 난이도)을 작성하고 사용자 승인을 거친 뒤 본문 규칙으로 승격한다.

1. **에러 전파 축약 문법 (`let ... else`)**
   - 후보 문법: `let v = f() else err e { return err e; };`
   - 이유: `?` 연산자 없이 `Cibal`의 **명시적 `return`·모든 경로 반환** 원칙을 유지하면서 `if let err` 중첩을 줄일 수 있다.
2. **뷰 무효화 차단**
   - 조건: 향후 배열·슬라이스·문자열 뷰/동적 버퍼 타입 도입 시
   - 원칙: 뷰를 원본의 `brw` 빌림으로 추적해 원본의 변경·재대입·`mov`를 정적으로 막는다.
3. **`mut` 인자 별칭 차단**
   - 조건: 향후 참조 매개변수 또는 필드 단위 빌림 도입 시
   - 원칙: 호출 지점(`mut self` 포함)에서 `mut`–`mut`, `mut`–`brw`의 필드 경로가 겹치면 거부하고, 서로 다른 필드는 허용한다.
4. **경계 검사 정책**
   - 조건: 향후 배열·슬라이스 타입 도입 시
   - 원칙: debug/release별 범위 초과 동작을 테스트로 확인해 스펙에 명시하고, release에서 비활성화할 경우 유지 옵션을 함께 제공한다.
5. **사용성 확장 (`match`·에러 타입 변환)**
   - 값을 내는 `match` 및 가변 페이로드 바인딩
   - 서로 다른 오류 타입(`Result<T, E1>` → `Result<T, E2>`) 간의 명시적 변환 방법