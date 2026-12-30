PROFILE?=debug
RUST_LIB=target/$(PROFILE)/libio.a
RUST_SOURCES=$(shell find src crates plugins -name '*.rs' -type f)
RUST_MANIFESTS=Cargo.toml $(wildcard crates/*/Cargo.toml plugins/*/Cargo.toml)
PLUGIN_PACKAGES=io-encounter io-village io-playground $(patsubst plugins/%/Cargo.toml,%,$(wildcard plugins/*/Cargo.toml))
BUILD_DIR=build$(if $(filter release,$(PROFILE)),/release)
APP=$(BUILD_DIR)/io
EDITOR=$(BUILD_DIR)/io-editor
CC=cc
CFLAGS=-std=c11 -Wall -Wextra -Werror $(if $(filter release,$(PROFILE)),-O2,-g) -Iinclude -I/opt/homebrew/include -DGL_SILENCE_DEPRECATION
LDFLAGS=-L/opt/homebrew/lib -Wl,-rpath,/opt/homebrew/lib -lSDL2 -framework OpenGL -Wl,-sectcreate,__TEXT,__info_plist,csrc/Info.plist
RENDER_SOURCES=csrc/renderer.c csrc/render_ledger.c csrc/dynamic_buffer.c csrc/hud.c csrc/editor_ui.c csrc/workbench_ui.c csrc/attention_ui.c
RENDER_HEADERS=csrc/renderer.h csrc/render_ledger.h csrc/dynamic_buffer.h csrc/hud.h csrc/editor_ui.h csrc/workbench_ui.h csrc/attention_ui.h

.PHONY: all run plugin-clippy plugin-contracts test gpu-test release smoke clean

all: $(APP) $(EDITOR)

$(RUST_LIB): $(RUST_MANIFESTS) $(RUST_SOURCES)
	cargo build -p io --lib $(if $(filter release,$(PROFILE)),--release)

$(APP): $(RUST_LIB) csrc/main.c csrc/gameplay_input.m csrc/frame_pacing.h csrc/benchmark.c csrc/benchmark.h csrc/input.c csrc/input.h $(RENDER_SOURCES) $(RENDER_HEADERS) csrc/Info.plist include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) csrc/main.c csrc/gameplay_input.m csrc/benchmark.c csrc/input.c $(RENDER_SOURCES) $(RUST_LIB) -o $(APP) $(LDFLAGS) -framework AppKit

$(EDITOR): $(RUST_LIB) src/bin/io-editor.rs Makefile
	mkdir -p $(BUILD_DIR)
	cargo build -p io --bin io-editor $(if $(filter release,$(PROFILE)),--release)
	cp target/$(PROFILE)/io-editor $(EDITOR)

run: $(APP)
	./$(APP)

$(BUILD_DIR)/input-test: $(RUST_LIB) tests/input_test.c csrc/input.c csrc/input.h include/io.h csrc/Info.plist Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) -Werror tests/input_test.c csrc/input.c $(RUST_LIB) -o $@ $(LDFLAGS)

$(BUILD_DIR)/hud-test: tests/hud_test.c csrc/hud.c csrc/hud.h include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) tests/hud_test.c csrc/hud.c -o $@ -framework OpenGL

$(BUILD_DIR)/game-test: $(RUST_LIB) tests/game_test.c csrc/input.c csrc/input.h include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) tests/game_test.c csrc/input.c $(RUST_LIB) -o $@ $(LDFLAGS)

$(BUILD_DIR)/village-test: $(RUST_LIB) tests/village_test.c csrc/input.c csrc/input.h include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) tests/village_test.c csrc/input.c $(RUST_LIB) -o $@ $(LDFLAGS)

$(BUILD_DIR)/village-life-test: $(RUST_LIB) tests/village_life_test.c include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) tests/village_life_test.c $(RUST_LIB) -o $@

$(BUILD_DIR)/buried-hall-test: $(RUST_LIB) tests/buried_hall_test.c include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) tests/buried_hall_test.c $(RUST_LIB) -o $@

plugin-clippy:
	cargo clippy --jobs 1 --no-deps --all-targets $(addprefix -p ,$(PLUGIN_PACKAGES)) -- -D warnings

plugin-contracts: plugin-clippy
	cargo test --jobs 1 -p io-game -p io-lighting --test plugin_boundaries --test plugin_contract --test presets -- --test-threads=1

test: plugin-clippy $(BUILD_DIR)/input-test $(BUILD_DIR)/hud-test $(BUILD_DIR)/game-test $(BUILD_DIR)/village-test $(BUILD_DIR)/village-life-test $(BUILD_DIR)/buried-hall-test
	cargo test --workspace
	./$(BUILD_DIR)/input-test
	./$(BUILD_DIR)/hud-test
	./$(BUILD_DIR)/game-test
	./$(BUILD_DIR)/village-test
	./$(BUILD_DIR)/village-life-test
	./$(BUILD_DIR)/buried-hall-test
	python3 -m unittest discover -s tests -p 'test_*.py'

release:
	$(MAKE) PROFILE=release all

$(BUILD_DIR)/renderer-buffer-test: $(RUST_LIB) tests/renderer_buffer_test.c $(RENDER_SOURCES) $(RENDER_HEADERS) include/io.h Makefile
	mkdir -p $(BUILD_DIR)
	$(CC) $(CFLAGS) tests/renderer_buffer_test.c $(RENDER_SOURCES) $(RUST_LIB) -o $@ $(LDFLAGS)

gpu-test: $(BUILD_DIR)/renderer-buffer-test
	./$(BUILD_DIR)/renderer-buffer-test
	./$(BUILD_DIR)/renderer-buffer-test --textures
	./$(BUILD_DIR)/renderer-buffer-test --lighting
	./$(BUILD_DIR)/renderer-buffer-test --grass
	./$(BUILD_DIR)/renderer-buffer-test --variants
	./$(BUILD_DIR)/renderer-buffer-test --game
	./$(BUILD_DIR)/renderer-buffer-test --camera
	./$(BUILD_DIR)/renderer-buffer-test --dungeon
	./$(BUILD_DIR)/renderer-buffer-test --editor
	./$(BUILD_DIR)/renderer-buffer-test --attention
	./$(BUILD_DIR)/renderer-buffer-test --pursuit
	./$(BUILD_DIR)/renderer-buffer-test --reactions
	./$(BUILD_DIR)/renderer-buffer-test --combat

smoke: $(APP)
	./$(APP) --smoke-test

clean:
	cargo clean
	rm -rf build
