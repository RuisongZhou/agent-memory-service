CARGO ?= cargo
SCRIPTS_PYTHON ?= python3
JFLAG = $(if $(JOBS),-j $(JOBS))

.PHONY: build apk test-workspace test-scripts fmt check-public ui test-web
# Compile the Android Rust core for host-side checks.
build:
	$(CARGO) build --locked --workspace $(JFLAG)
apk:
	cd web && npm ci
	MANAGER=1 bash android/build.sh
test-workspace:
	$(CARGO) test --locked --workspace $(JFLAG)
test-scripts:
	$(SCRIPTS_PYTHON) -m unittest discover -s scripts
	@for file in android/*.sh benchmarks/android-optimization/*.sh; do bash -n "$$file" || exit 1; done
fmt:
	$(CARGO) fmt --all -- --check
check-public:
	$(SCRIPTS_PYTHON) scripts/check_public.py
ui:
	cd web && npm ci && npm run build
test-web:
	cd web && npm ci && npm test
