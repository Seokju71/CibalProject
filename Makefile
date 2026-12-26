# Cibal Makefile — Build, test, verify, and install the Cibal transpiler & libraries.
#
# Examples:
#   make build
#   make test
#   make check-core
#   make install PREFIX=/opt/cibal
#   make install PREFIX=~/.local ADD_PATH=1 PATH_FILE=~/.bashrc
#   make uninstall PREFIX=/opt/cibal

.DEFAULT_GOAL := help

PREFIX    ?= $(HOME)/.local
BINDIR    ?= $(PREFIX)/bin
LIBDIR    ?= $(PREFIX)/lib/cibal
DESTDIR   ?=
ADD_PATH  ?= 0
UNAME_S   := $(shell uname -s)
ifeq ($(UNAME_S),Darwin)
MACOS_MAJOR := $(shell sw_vers -productVersion 2>/dev/null | cut -d. -f1)
MACOS_MINOR := $(shell sw_vers -productVersion 2>/dev/null | cut -d. -f2)
MACOS_ZSH   := $(shell [ "$(or $(MACOS_MAJOR),0)" -gt 10 ] 2>/dev/null || { [ "$(or $(MACOS_MAJOR),0)" -eq 10 ] && [ "$(or $(MACOS_MINOR),0)" -ge 15 ]; } 2>/dev/null && echo 1 || echo 0)
ifeq ($(MACOS_ZSH),1)
PATH_FILE ?= $(HOME)/.zshrc
else
PATH_FILE ?= $(HOME)/.bash_profile
endif
else
PATH_FILE ?= $(HOME)/.profile
endif

CARGO     ?= cargo
CXX       ?= $(shell command -v clang++ 2>/dev/null || command -v g++ 2>/dev/null || echo c++)

MANIFEST  := transpiler/Cargo.toml
BIN_SRC   := transpiler/target/release/cibal
BIN_LOCAL := bin/cibal
CORE_MODS := fs path proc time thread atomic ringbuf arena dsp math rand io strutil map set

.PHONY: help build test check-core demos install uninstall clean clean-all

help:
	@echo "Cibal Makefile targets:"
	@echo "  make build       Build release transpiler and update $(BIN_LOCAL)"
	@echo "  make test        Run cargo test suite"
	@echo "  make check-core  Check & C++11-compile standalone lib/core modules"
	@echo "  make demos       Run cibal check on examples/*.cib and run realtime_demo"
	@echo "  make install     Install cibal binary and lib/ under PREFIX (default: $(PREFIX))"
	@echo "  make uninstall   Remove installed cibal binary and lib/ under PREFIX"
	@echo "  make clean       Clean temporary cibal run/test folders"
	@echo "  make clean-all   Run clean and cargo clean"
	@echo ""
	@echo "Install variables:"
	@echo "  PREFIX=<dir>     Install root (default: $(PREFIX))"
	@echo "  BINDIR=<dir>     Binary dir (default: \$$(PREFIX)/bin)"
	@echo "  LIBDIR=<dir>     Library dir (default: \$$(PREFIX)/lib/cibal)"
	@echo "  DESTDIR=<dir>    Staging root prefix for packaging (default: empty)"
	@echo "  ADD_PATH=1       Append BINDIR to PATH in PATH_FILE if missing"
	@echo "  PATH_FILE=<file> Shell rc/profile file (default: $(PATH_FILE))"

build:
	$(CARGO) build --release --manifest-path $(MANIFEST)
	@mkdir -p bin
	@cp $(BIN_SRC) $(BIN_LOCAL).new
	@mv -f $(BIN_LOCAL).new $(BIN_LOCAL)
	@echo "Built $(BIN_LOCAL)"

test:
	$(CARGO) test --manifest-path $(MANIFEST)

check-core: build
	@mkdir -p /tmp/cibal_make_core
	@for mod in $(CORE_MODS); do \
		echo "=== core.$$mod ==="; \
		./$(BIN_LOCAL) check "lib/core/$$mod.cib" || exit 1; \
		./$(BIN_LOCAL) build "lib/core/$$mod.cib" || exit 1; \
		$(CXX) -std=c++11 -Wall -Wextra -Werror -c "lib/core/$$mod.cpp" -o "/tmp/cibal_make_core/$$mod.o" || exit 1; \
		rm -f "lib/core/$$mod.h" "lib/core/$$mod.cpp"; \
	done
	@rm -rf /tmp/cibal_make_core
	@echo "All $(words $(CORE_MODS)) standalone core modules passed."

demos: build
	@for f in examples/*.cib; do \
		./$(BIN_LOCAL) check "$$f" || exit 1; \
	done
	./$(BIN_LOCAL) run examples/realtime_demo.cib

install: build
	@install -d "$(DESTDIR)$(BINDIR)"
	@install -m 755 "$(BIN_LOCAL)" "$(DESTDIR)$(BINDIR)/cibal"
	@rm -rf "$(DESTDIR)$(LIBDIR)"
	@install -d "$(DESTDIR)$(LIBDIR)"
	@cp -R lib/. "$(DESTDIR)$(LIBDIR)/"
	@echo "Installed binary : $(DESTDIR)$(BINDIR)/cibal"
	@echo "Installed stdlib : $(DESTDIR)$(LIBDIR)"
	@if [ "$(ADD_PATH)" = "1" ]; then \
		LINE='export PATH="$(BINDIR):$$PATH"'; \
		touch "$(PATH_FILE)"; \
		if grep -Fqx "$$LINE" "$(PATH_FILE)"; then \
			echo "PATH already configured in $(PATH_FILE)"; \
		else \
			printf '\n# Added by Cibal Makefile\n%s\n' "$$LINE" >> "$(PATH_FILE)"; \
			echo "Added $(BINDIR) to PATH in $(PATH_FILE)"; \
			echo "Reload with: . \"$(PATH_FILE)\""; \
		fi; \
	else \
		echo ""; \
		echo "To add cibal to PATH manually:"; \
		echo "  export PATH=\"$(BINDIR):\$$PATH\""; \
		echo "Or re-run with:"; \
		echo "  make install PREFIX=\"$(PREFIX)\" ADD_PATH=1 PATH_FILE=~/.bashrc"; \
	fi

uninstall:
	@rm -f "$(DESTDIR)$(BINDIR)/cibal"
	@rm -rf "$(DESTDIR)$(LIBDIR)"
	@echo "Removed $(DESTDIR)$(BINDIR)/cibal and $(DESTDIR)$(LIBDIR)"

clean:
	@if [ -x "$(BIN_LOCAL)" ]; then ./$(BIN_LOCAL) clean; fi
	@rm -rf /tmp/cibal_make_core

clean-all: clean
	$(CARGO) clean --manifest-path $(MANIFEST)
