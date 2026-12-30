# make up-core && make health && make smoke
SHELL := /bin/sh
CORE  := docker compose --profile core
ALL   := docker compose --profile '*'
FULL  := docker compose --profile core --profile frigate --profile obs
OPA   := openpolicyagent/opa:1.23.3-static@sha256:897ef5d4b6620fdefbf24cc2bcb82d1fddc66d0f89235f4ca723710b722323a2
RUST  := rust:1.100.1-bookworm@sha256:ee8a3230f0354f37138a93947f3e75893448215e160623e125340aa2da114b1d
# Uses cargo from this computer, or a container when there is none.
CARGO := $(shell command -v cargo || echo docker run --rm -v "$(CURDIR)":/src -v arivien-cargo:/usr/local/cargo/registry -v arivien-target:/target -e CARGO_TARGET_DIR=/target -w /src $(RUST) cargo)
# The files in ./semantics, not what the settings page made of them
FILES := -v "$(CURDIR)/semantics":/files:ro -e SEMANTICS_DIR=/files
export ARIVIEN_COMMIT := $(shell git rev-parse --short HEAD 2>/dev/null || echo unknown)

.PHONY: install phone phone-test user audit security secrets fmt up-core up-full down logs health smoke acceptance settings-test backup-test test test-golden backup restore policy-check semantics-validate shacl-check kg-infer trace quarantine rag-index rag-eval rag-eval-report lint dependency-audit ci

secrets:
	sh scripts/init-secrets.sh
# Phone alerts through ntfy with a new random topic. Telegram: docs/04-local-setup.md
phone: secrets
	sh scripts/connect-phone.sh
phone-test:
	$(CORE) exec -T arivien-notifier /usr/local/bin/arivien-notifier --test
# make user LOGIN=asha ROLE=guard      a new login or a new password. admin, guard or viewer
user: secrets
	sh scripts/add-user.sh "$(LOGIN)" "$(ROLE)"
# Finds answers that were changed in the database
audit:
	$(CORE) exec -T arivien-console /usr/local/bin/arivien-console --audit
up-core: secrets
	$(CORE) up -d --build
up-full: secrets
	OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318 $(FULL) up -d --build
down:
	$(ALL) down
# make logs S=notifier      one service, the short name is enough
logs:
	sh scripts/logs.sh $(S)
health:
	sh scripts/health.sh
smoke:
	sh scripts/smoke-test.sh
# How safe is this installation? docs/08-security-rubric.md
security:
	sh scripts/security-rubric.sh
acceptance:
	sh scripts/acceptance-test.sh
# make install NETWORK=1    also for phones and other computers in the network
install:
	sh scripts/install.sh $(if $(NETWORK),--network)
# Settings, users and Home Assistant
settings-test:
	sh scripts/settings-test.sh
# Encrypted? Can it be put back? Services stop for a moment
backup-test:
	sh scripts/backup-test.sh
test:
	$(CARGO) test --release --locked
test-golden:
	$(CARGO) test --release --locked -p harness --test golden -- --nocapture
backup:
	$(CORE) exec -T arivien-store sh /scripts/backup.sh now
# make restore                      shows the backups
# make restore FROM=20261222-230000  puts one back; the services start again in any case
restore:
ifndef FROM
	$(CORE) exec -T arivien-store sh /scripts/backup.sh list
else
	$(CORE) stop arivien-normalizer arivien-guardrails arivien-harness arivien-console arivien-rag arivien-rag-indexer arivien-settings arivien-store
	$(CORE) run --rm -T --no-deps arivien-store sh /scripts/backup.sh restore $(FROM); result=$$?; $(CORE) up -d; exit $$result
endif
policy-check:
	docker run --rm --network none -v "$(CURDIR)/policies":/policies:ro $(OPA) check --strict /policies
	docker run --rm --network none -v "$(CURDIR)/policies":/policies:ro $(OPA) test /policies -v
semantics-validate:
	$(CORE) run --rm -T --no-deps $(FILES) arivien-normalizer /usr/local/bin/arivien-normalizer --check-semantics
# The last camera messages that nobody could read, with the reason
quarantine:
	$(CORE) exec -T arivien-normalizer /usr/local/bin/arivien-normalizer --quarantine
# Ontology, site graph and shapes load, agree with zones.yaml, and judge the cases in tests/golden-set right
shacl-check:
	$(CORE) run --rm -T --no-deps $(FILES) -v "$(CURDIR)/tests":/tests:ro arivien-semantic-validator /usr/local/bin/arivien-semantic-validator --check /tests/golden-set/semantics.jsonl
# Writes semantics/kg.inferred.ttl again after a change of ontology or site graph
kg-infer:
	$(CORE) run --rm -T --no-deps $(FILES) arivien-semantic-validator /usr/local/bin/arivien-semantic-validator --infer > semantics/kg.inferred.part && mv semantics/kg.inferred.part semantics/kg.inferred.ttl
# make trace EVENT=1766400000.1-abc      word, class, graph, checks, agent, answer
trace:
	$(CORE) exec -T arivien-console /usr/local/bin/arivien-console --trace "$(EVENT)"
# Builds the index for questions anew
rag-index:
	sh scripts/rag-index.sh
# Labelled questions: fails below the limits
rag-eval:
	sh scripts/rag-eval.sh
# The same, and the numbers go to Prometheus
rag-eval-report:
	sh scripts/rag-eval.sh --publish
fmt:
	$(CARGO) fmt --all
lint:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --release --locked --all-targets -- -D warnings
# Known security problems in libraries. Needs: cargo install cargo-audit
dependency-audit:
	$(CARGO) audit
# Everything that needs no running stack. The rest: up-core health smoke acceptance
ci: test policy-check
	docker compose --profile '*' config -q
	$(CORE) build
	$(MAKE) semantics-validate shacl-check rag-eval
