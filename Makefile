# mkernel - Microkernel project build commands

BARE_DIR = crates/mkernel_bare
BARE_TARGET = x86_64-unknown-none
BARE_DEBUG = $(BARE_DIR)/target/$(BARE_TARGET)/debug/mkernel_bare
BARE_RELEASE = $(BARE_DIR)/target/$(BARE_TARGET)/release/mkernel_bare
KERNEL32 = /tmp/mkernel32.elf

QEMU = qemu-system-x86_64
QEMU_FLAGS = -serial stdio -display none -m 256M -no-reboot

.PHONY: test build bare-build bare-run bare-debug bare-release-run clean

# Run all workspace tests (excludes mkernel_bare which is no_std)
test:
	cargo test

# Build all workspace crates (excludes mkernel_bare)
build:
	cargo build

# Build the bare-metal kernel (debug)
bare-build:
	cd $(BARE_DIR) && cargo build
	objcopy -O elf32-i386 $(BARE_DEBUG) $(KERNEL32)
	@echo "Built: $(KERNEL32)"

# Build and run in QEMU (debug)
bare-run: bare-build
	$(QEMU) -kernel $(KERNEL32) $(QEMU_FLAGS)

# Build and run in QEMU with GDB server
bare-debug: bare-build
	$(QEMU) -kernel $(KERNEL32) $(QEMU_FLAGS) -s -S

# Build release and run
bare-release:
	cd $(BARE_DIR) && cargo build --release
	objcopy -O elf32-i386 $(BARE_RELEASE) $(KERNEL32)
	$(QEMU) -kernel $(KERNEL32) $(QEMU_FLAGS)

# Clean all build artifacts
clean:
	cargo clean
	cd $(BARE_DIR) && cargo clean
