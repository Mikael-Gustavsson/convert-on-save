#!/bin/sh
# release-check.sh: kontroller före en release av docmirror (PRD avsnitt 10, WP9).
#
# Kör stegen i ordning och stannar vid första fel med ett tydligt meddelande. Till sist
# skrivs en sammanfattningstabell, även till <tmp>/release-check-summary.md (sökvägen
# skrivs ut). Kräver bara docker (BuildKit), docker compose v2 och git; fungerar i
# Git Bash på Windows och i sh på Linux.
#
#   a  git          ren arbetskopia (--allow-dirty: bara varning), Cargo.lock incheckad
#   b  compose      docker compose --profile <p> config -q för alla profiler
#   c  build        --target lint, test, runtime (docmirror:release), mock-openai;
#                   runtime-avbilden saknar skal, --version/--help/healthcheck fungerar.
#                   Med --prebuilt byggs inget: avbilderna måste redan finnas
#                   (GitHub-arbetsflödet bygger alla fyra målen med cache, beslut 0125)
#   d  itest        docling_live (profil dev) och vlm/svg_mock_live (profil mock)
#   e  e2e-cpu      korpusen i profilen cpu: evaluate --fail-under 1.0, andra körningen
#                   konverterar 0, --force skriver om allt, `docmirror check`
#   f  e2e-mock     MOCK_SVG=ok: evaluate --fail-under 0.9 och vektorassets;
#                   MOCK_SVG=broken: convert, invarianter, dokumenten partial
#   g  svg-worker   (--with-svg-worker) bygg docker/svg-worker.Dockerfile (cirka 35 GB)
#   h  gpu          (--gpu) #[ignore]-testerna gpu_live_granite, gpu_live_svg och
#                   gpu_live_sleep (tjänsterna startas med MODEL_GATE=vllm-sleep);
#                   utan NVIDIA-GPU: "skipped (no GPU)"
#   i  cpu-models   (--cpu-models) profilen cpu-vlm med riktig Granite 500M på CPU
#                   (granite-cpu): pytest-steget och avbilden, evaluate på korpusen där
#                   alla frågor utom VLM-dokumentets måste träffa (1.0), page=1/page=2 i
#                   skannat-avtal.pdf.md (route vlm), invarianter. Långsamt (~5 min),
#                   kräver volymen docmirror_models (fetch-models)
#   j  watch        (--watch) profilen mock: docmirror-watch-live (watch på en namngiven
#                   volym) och testet watch_mock_live (itest-watch) som skapar, ändrar och
#                   tar bort filer från en annan container: inotify (DST inom 10 s) och
#                   polling med 5 s intervall (inom 15 s); SIGTERM ger slutkod 0
#   k  deploy       den fristående användarstacken: deploy/compose.yaml och env.example
#                   i en tom katalog (avbilden från steg c), taggarna = versionen,
#                   config för alla lägen, up -d blir frisk, check, sökning, andra
#                   körningen 0
#
# Allt körs i ett eget compose-projekt (docmirror-rc-<pid>) med temporära kataloger;
# containrar, nätverk, volymer och arbetskataloger tas bort vid avslut (trap). Kvar
# blir bara <tmp>/ med sammanfattning, loggar och de genererade rapporterna, och de
# delade cachevolymerna docmirror_cargo-registry/-target (som profilen dev använder).
#
# Användning:
#   scripts/release-check.sh [--allow-dirty] [--with-svg-worker] [--gpu]
#                            [--cpu-models] [--watch] [--prebuilt] [--update-reports]
#                            [--keep] [--verbose]
#
#   --allow-dirty      ändrad arbetskopia ger varning i stället för fel
#   --with-svg-worker  bygg även svg-worker-avbilden (långsamt, stort)
#   --gpu              kör GPU-testerna (hoppas över med "skipped (no GPU)" utan GPU)
#   --cpu-models       kör steg i (Granite på CPU, profilen cpu-vlm; långsamt)
#   --watch            kör steg j (levande test av docmirror watch i profilen mock)
#   --prebuilt         steg c bygger inget utan kontrollerar docmirror:release och
#                      docmirror-mock-openai:release som redan finns; den som anropar
#                      ansvarar för att lint och test har byggts för samma commit
#   --update-reports   kopiera de genererade rapporterna (cpu, mock, cpu-vlm) till reports/
#   --keep             behåll arbetskatalogen (SRC/DST/state) för felsökning
#   --verbose          visa stegens utdata direkt (annars bara i loggfilerna)

set -u

# Git Bash: inga automatiska sökvägsomvandlingar (/src, /dst är containersökvägar).
# Värdsökvägar till docker omvandlas uttryckligen med host_path.
MSYS_NO_PATHCONV=1
MSYS2_ARG_CONV_EXCL='*'
export MSYS_NO_PATHCONV MSYS2_ARG_CONV_EXCL

allow_dirty=0
with_svg_worker=0
want_gpu=0
want_cpu_models=0
want_watch=0
prebuilt=0
update_reports=0
keep=0
verbose=0

usage() {
    sed -n '2,/^$/s/^# \{0,1\}//p' "$0"
}

for arg in "$@"; do
    case "$arg" in
        --allow-dirty) allow_dirty=1 ;;
        --with-svg-worker) with_svg_worker=1 ;;
        --gpu) want_gpu=1 ;;
        --cpu-models) want_cpu_models=1 ;;
        --watch) want_watch=1 ;;
        --prebuilt) prebuilt=1 ;;
        --update-reports) update_reports=1 ;;
        --keep) keep=1 ;;
        --verbose) verbose=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "release-check: unknown argument: $arg" >&2; usage >&2; exit 64 ;;
    esac
done

for tool in docker git; do
    command -v "$tool" >/dev/null 2>&1 || { echo "release-check: $tool is required" >&2; exit 69; }
done
docker compose version >/dev/null 2>&1 || { echo "release-check: docker compose v2 is required" >&2; exit 69; }

repo_root=$(git rev-parse --show-toplevel 2>/dev/null) || { echo "release-check: not in a git repository" >&2; exit 69; }
cd "$repo_root" || exit 69

# ---------------------------------------------------------------------------
# Hjälpfunktioner

# Värdsökväg för docker (Windows: C:/… via cygpath; annars oförändrad).
host_path() {
    if command -v cygpath >/dev/null 2>&1; then
        cygpath -m "$1"
    else
        printf '%s\n' "$1"
    fi
}

is_windows() {
    case "$(uname -s 2>/dev/null)" in
        MINGW*|MSYS*|CYGWIN*) return 0 ;;
        *) return 1 ;;
    esac
}

now() { date +%s; }

# Skriver ett felmeddelande; anroparen gör `return 1`.
err() { echo "release-check: FAIL: $*" >&2; }
info() { echo "release-check: $*"; }

# Anteckning för sammanfattningen (sista anropet per steg gäller).
note() { printf '%s' "$*" > "$tmp/.note"; }

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || { echo "release-check: cannot read workspace.package.version from Cargo.toml" >&2; exit 69; }

tmp_base=${TMPDIR:-/tmp}
tmp=$(mktemp -d "$tmp_base/docmirror-release.XXXXXX") || exit 70
work="$tmp/work"
logs="$tmp/logs"
mkdir -p "$work" "$logs" "$tmp/reports"
: > "$tmp/.results"
summary_file="$tmp/release-check-summary.md"

project="docmirror-rc-$$"
override="$tmp/compose.release.yaml"
created_containers=""
compose_used=0

if is_windows; then
    # Docker Desktop: bind-monteringar är skrivbara för containerns användare.
    run_user="65532:65532"
else
    # Linux: kör som den anropande användaren så att utdata i de temporära katalogerna
    # går att ta bort utan root.
    run_user="$(id -u):$(id -g)"
fi

# Compose-överlägg: egna taggar för avbilderna från steg c, temporära kataloger för
# /state och rapporterna, delade cachevolymer för dev-tjänsterna och (med --gpu)
# den befintliga modellvolymen.
write_override() {
    cat > "$override" <<EOF
# Genererad av scripts/release-check.sh (tas bort vid avslut).
x-rc: &rc
  image: docmirror:release
  pull_policy: never
  user: "$run_user"
  volumes:
    - type: bind
      source: \${RC_STATE:-./.unset-rc-state}
      target: /state
    - type: bind
      source: \${RC_REPORTS:-./.unset-rc-reports}
      target: /reports
    - type: bind
      source: $(host_path "$repo_root/tests/fixtures/questions.jsonl")
      target: /config/questions.jsonl
      read_only: true
services:
  docmirror-cpu: *rc
  docmirror-mock: *rc
  docmirror-cpu-vlm: *rc
  granite-cpu:
    image: docmirror-granite-cpu:release
    pull_policy: never
  mock-granite:
    image: docmirror-mock-openai:release
    pull_policy: never
  mock-svg:
    image: docmirror-mock-openai:release
    pull_policy: never
  docmirror-watch-live:
    image: docmirror:release
    pull_policy: never
volumes:
  cargo-registry:
    external: true
    name: docmirror_cargo-registry
  cargo-target:
    external: true
    name: docmirror_cargo-target
EOF
    if [ "$want_gpu" -eq 1 ] || [ "$want_cpu_models" -eq 1 ]; then
        cat >> "$override" <<'EOF'
  models:
    external: true
    name: docmirror_models
EOF
    fi
}

dc() {
    compose_used=1
    docker compose -p "$project" -f compose.yaml -f "$(host_path "$override")" "$@"
}

cleanup() {
    status=$?
    trap - EXIT INT TERM
    if [ "$compose_used" -eq 1 ]; then
        info "cleaning up compose project $project"
        docker compose -p "$project" -f compose.yaml -f "$(host_path "$override")" \
            --profile dev --profile mock --profile cpu --profile gpu --profile cpu-vlm \
            down -v --remove-orphans >/dev/null 2>&1 || true
    fi
    if [ -n "$deploy_dir" ] && [ -f "$deploy_dir/compose.yaml" ]; then
        dcd down -v --remove-orphans >/dev/null 2>&1 || true
    fi
    for c in $created_containers; do
        docker rm -f "$c" >/dev/null 2>&1 || true
    done
    if [ "$keep" -eq 0 ]; then
        rm -rf "$work" "$override" "$tmp/.note" 2>/dev/null || true
    else
        info "kept work directory $work"
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Läser fältet "<key>" (heltal) ur sammanfattningsraden {"summary":…} i en fil.
summary_field() {
    grep '^{"summary"' "$1" | tail -n 1 | sed -n "s/.*\"$2\":\([0-9][0-9]*\).*/\1/p"
}

# Kör `docmirror` i en compose-tjänst med en scenariokatalog (src, dst, state, reports).
# $1 = profil, $2 = tjänst, $3 = scenariokatalog, resten = argument till docmirror.
run_docmirror() {
    profile=$1 service=$2 scen=$3
    shift 3
    SRC_PATH=$(host_path "$scen/src") \
    DST_PATH=$(host_path "$scen/dst") \
    RC_STATE=$(host_path "$scen/state") \
    RC_REPORTS=$(host_path "$scen/reports") \
        dc --profile "$profile" run --rm -T "$service" "$@"
}

# Ny scenariokatalog med en kopia av korpusen.
new_scenario() {
    scen="$work/$1"
    mkdir -p "$scen/dst" "$scen/state" "$scen/reports" || return 1
    cp -R tests/fixtures/corpus "$scen/src" || return 1
    chmod -R a+rX "$scen/src" 2>/dev/null || true
    printf '%s\n' "$scen"
}

# ---------------------------------------------------------------------------
# Steg

step_git() {
    dirty=$(git status --porcelain)
    if [ -n "$dirty" ]; then
        echo "$dirty"
        if [ "$allow_dirty" -eq 1 ]; then
            echo "WARNING: working tree is not clean (--allow-dirty)"
            note "WARN: working tree dirty ($(printf '%s\n' "$dirty" | wc -l | tr -d ' ') paths, --allow-dirty)"
        else
            err "working tree is not clean (commit or use --allow-dirty)"
            return 1
        fi
    else
        note "clean, HEAD $(git rev-parse --short HEAD)"
    fi
    git ls-files --error-unmatch Cargo.lock >/dev/null 2>&1 || { err "Cargo.lock is not committed"; return 1; }
    if ! git diff --quiet HEAD -- Cargo.lock; then
        if [ "$allow_dirty" -eq 1 ]; then
            echo "WARNING: Cargo.lock differs from HEAD"
        else
            err "Cargo.lock has uncommitted changes"
            return 1
        fi
    fi
    if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then
        echo "NOTE: tag v$version already exists"
    fi
    echo "version $version"
}

step_compose() {
    for p in gpu cpu mock docling-py fetch-models dev cpu-vlm cpu-svg cpu-vlm-vllm remote; do
        echo "docker compose --profile $p config -q"
        docker compose --profile "$p" config -q || { err "compose config invalid for profile $p"; return 1; }
    done
    for combo in "cpu-vlm cpu-svg" "cpu-vlm-vllm cpu-svg"; do
        set -- $combo
        echo "docker compose --profile $1 --profile $2 config -q"
        docker compose --profile "$1" --profile "$2" config -q || { err "compose config invalid for profiles $combo"; return 1; }
    done
    note "10 profiles + 2 combinations valid"
}

step_build() {
    if [ "$prebuilt" -eq 1 ]; then
        for img in docmirror:release docmirror-mock-openai:release; do
            docker image inspect "$img" >/dev/null 2>&1 || { err "--prebuilt: image $img is missing"; return 1; }
        done
        echo "--prebuilt: no docker build; lint and test were built by the caller"
    else
        build_images || return 1
    fi
    check_runtime_image
}

build_images() {
    for target in lint test; do
        echo "docker build --target $target"
        docker build -f docker/docmirror.Dockerfile --target "$target" . || { err "docker build --target $target failed"; return 1; }
    done
    echo "docker build --target runtime -t docmirror:release"
    docker build -f docker/docmirror.Dockerfile --target runtime -t docmirror:release . \
        || { err "docker build --target runtime failed"; return 1; }
    echo "docker build --target mock-openai -t docmirror-mock-openai:release"
    docker build -f docker/docmirror.Dockerfile --target mock-openai -t docmirror-mock-openai:release . \
        || { err "docker build --target mock-openai failed"; return 1; }
}

check_runtime_image() {
    # Binären: --version, --help, healthcheck.
    v=$(docker run --rm docmirror:release --version) || { err "docmirror --version failed"; return 1; }
    echo "$v"
    [ "$v" = "docmirror $version" ] || { err "--version gave '$v', expected 'docmirror $version'"; return 1; }
    docker run --rm docmirror:release --help >/dev/null || { err "docmirror --help failed"; return 1; }
    h=$(docker run --rm docmirror:release healthcheck) || { err "docmirror healthcheck failed"; return 1; }
    [ "$h" = "ok" ] || { err "healthcheck printed '$h'"; return 1; }

    # Användare och skal: FROM scratch, numerisk icke-root, inget /bin/sh.
    user=$(docker image inspect docmirror:release --format '{{.Config.User}}')
    [ "$user" = "65532:65532" ] || { err "runtime image user is '$user', expected 65532:65532"; return 1; }
    if docker run --rm --entrypoint /bin/sh docmirror:release -c true >/dev/null 2>&1; then
        err "runtime image has a working /bin/sh"
        return 1
    fi
    cid=$(docker create docmirror:release) || { err "docker create failed"; return 1; }
    created_containers="$created_containers $cid"
    docker export "$cid" | tar -tf - > "$tmp/runtime-files.txt" || { err "docker export failed"; return 1; }
    docker rm -f "$cid" >/dev/null 2>&1
    if grep -Eq '(^|/)(bin|sbin|lib|usr)/|(^|/)(sh|bash|ash|busybox)$' "$tmp/runtime-files.txt"; then
        grep -E '(^|/)(bin|sbin|lib|usr)/|(^|/)(sh|bash|ash|busybox)$' "$tmp/runtime-files.txt"
        err "runtime image contains a shell or system directories"
        return 1
    fi
    for f in docmirror config/config.toml licenses/LICENSE licenses/THIRD-PARTY-CRATES.txt licenses/THIRD-PARTY-LICENSES.txt; do
        grep -qx "$f" "$tmp/runtime-files.txt" || { err "runtime image lacks /$f"; return 1; }
    done
    size=$(docker image inspect docmirror:release --format '{{.Size}}')
    note "runtime $((size / 1000000)) MB (compressed), user 65532, no shell, $(wc -l < "$tmp/runtime-files.txt" | tr -d ' ') paths"
}

step_itest() {
    for v in docmirror_cargo-registry docmirror_cargo-target; do
        docker volume create "$v" >/dev/null || { err "cannot create volume $v"; return 1; }
    done
    echo "itest (docling_live, profile dev)"
    dc --profile dev run --rm -T itest || { err "itest (docling_live) failed"; return 1; }
    echo "itest-mock (vlm_mock_live, svg_mock_live, MOCK_SVG=ok)"
    MOCK_SVG=ok dc --profile mock up -d --wait --force-recreate mock-svg \
        || { err "mock-svg did not start"; return 1; }
    MOCK_SVG=ok dc --profile mock run --rm -T itest-mock || { err "itest-mock failed"; return 1; }
    note "docling_live + vlm_mock_live + svg_mock_live"
}

step_e2e_cpu() {
    scen=$(new_scenario cpu) || { err "cannot prepare scenario"; return 1; }
    echo "evaluate (cpu, --fail-under 1.0)"
    run_docmirror cpu docmirror-cpu "$scen" evaluate /src /dst \
        --questions /config/questions.jsonl --report-dir /reports --report-label cpu \
        --fail-under 1.0 \
        --note "Profilen cpu (scripts/release-check.sh): native-vägen med Tesseract swe, ingen VLM och ingen SVG. Tiderna gäller CPU på maskinen som körde release-kontrollen (Docker)." \
        > "$scen/evaluate.out" || { cat "$scen/evaluate.out"; err "evaluate (cpu) failed or hit rate below 1.0"; return 1; }
    grep '^{"evaluate"' "$scen/evaluate.out"

    echo "second convert must convert 0 files"
    run_docmirror cpu docmirror-cpu "$scen" convert /src /dst > "$scen/second.out" \
        || { err "second convert failed"; return 1; }
    converted=$(summary_field "$scen/second.out" converted)
    unchanged=$(summary_field "$scen/second.out" unchanged)
    echo "second run: converted=$converted unchanged=$unchanged"
    [ "$converted" = "0" ] || { err "second convert converted '$converted' files, expected 0"; return 1; }

    echo "convert --force must rewrite every document"
    run_docmirror cpu docmirror-cpu "$scen" convert /src /dst --force > "$scen/force.out" \
        || { err "convert --force failed"; return 1; }
    forced=$(summary_field "$scen/force.out" converted)
    echo "--force: converted=$forced"
    [ -n "$forced" ] && [ "$forced" -gt 0 ] && [ "$forced" = "$unchanged" ] \
        || { err "--force converted '$forced' files, expected $unchanged"; return 1; }

    echo "docmirror check /dst"
    run_docmirror cpu docmirror-cpu "$scen" check /dst || { err "DST invariants violated (cpu)"; return 1; }

    mkdir -p "$tmp/reports/cpu" && cp -R "$scen/reports/." "$tmp/reports/cpu/"
    note "hit rate 1.0, 2nd run 0 converted, --force $forced, invariants ok"
}

step_e2e_mock() {
    # MOCK_SVG=ok
    scen=$(new_scenario mock-ok) || { err "cannot prepare scenario"; return 1; }
    MOCK_SVG=ok dc --profile mock up -d --wait --force-recreate mock-svg \
        || { err "mock-svg (ok) did not start"; return 1; }
    echo "evaluate (mock, MOCK_SVG=ok, --fail-under 0.9)"
    MOCK_SVG=ok run_docmirror mock docmirror-mock "$scen" evaluate /src /dst \
        --questions /config/questions.jsonl --report-dir /reports --report-label mock \
        --fail-under 0.9 \
        --note "Profilen mock (MOCK_SVG=ok, scripts/release-check.sh): granite-vlm och svg-worker är ersatta av mock-openai eftersom ingen NVIDIA-GPU fanns. VLM-text (VLM-MOCK) och SVG:er (en fast mock-SVG) är inte modellresultat; siffrorna för VLM, SVG och bildtext som <text> är inga kvalitetsmått, bara en kontroll av flödet och rapporten." \
        > "$scen/evaluate.out" || { cat "$scen/evaluate.out"; err "evaluate (mock) failed or hit rate below 0.9"; return 1; }
    grep '^{"evaluate"' "$scen/evaluate.out"
    svgs=$(find "$scen/dst/_assets" -name '*.svg' 2>/dev/null | wc -l | tr -d ' ')
    vectors=$(grep -c '"mode":"vector"' "$scen/dst/_index.jsonl" 2>/dev/null)
    echo "vector assets: $svgs .svg files, $vectors index entries"
    [ "$svgs" -gt 0 ] && [ "$svgs" = "$vectors" ] || { err "expected vector assets (found $svgs files, $vectors index entries)"; return 1; }
    MOCK_SVG=ok run_docmirror mock docmirror-mock "$scen" check /dst || { err "DST invariants violated (mock ok)"; return 1; }
    mkdir -p "$tmp/reports/mock" && cp -R "$scen/reports/." "$tmp/reports/mock/"

    # MOCK_SVG=broken
    scen_b=$(new_scenario mock-broken) || { err "cannot prepare scenario"; return 1; }
    MOCK_SVG=broken dc --profile mock up -d --wait --force-recreate mock-svg \
        || { err "mock-svg (broken) did not start"; return 1; }
    echo "convert (mock, MOCK_SVG=broken)"
    MOCK_SVG=broken run_docmirror mock docmirror-mock "$scen_b" convert /src /dst > "$scen_b/convert.out" \
        || { cat "$scen_b/convert.out"; err "convert (MOCK_SVG=broken) failed"; return 1; }
    MOCK_SVG=broken run_docmirror mock docmirror-mock "$scen_b" check /dst \
        || { err "DST invariants violated (mock broken)"; return 1; }
    failed_svgs=$(find "$scen_b/dst/_assets" -name '*.svg' 2>/dev/null | wc -l | tr -d ' ')
    [ "$failed_svgs" = "0" ] || { err "MOCK_SVG=broken produced $failed_svgs .svg files"; return 1; }
    vf=$(grep -c '"vector_failed"' "$scen_b/dst/_index.jsonl" 2>/dev/null)
    partial=$(grep -rl --include='*.md' '^status: "partial"' "$scen_b/dst" 2>/dev/null | wc -l | tr -d ' ')
    echo "MOCK_SVG=broken: $vf vector_failed assets, $partial partial documents"
    [ "$vf" -gt 0 ] && [ "$partial" -gt 0 ] || { err "expected vector_failed assets and partial documents"; return 1; }
    MOCK_SVG=ok dc --profile mock up -d --wait --force-recreate mock-svg >/dev/null 2>&1 || true
    note "ok: $svgs SVG, invariants ok; broken: $vf vector_failed, $partial partial, invariants ok"
}

step_svg_worker() {
    docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:release docker \
        || { err "svg-worker build failed"; return 1; }
    note "docmirror-svg-worker:release built"
}

# Docker Desktop anger runtime `nvidia` även utan GPU, så det räcker inte att titta i
# `docker info`: en container måste kunna starta med --gpus all (nvidia-container-cli
# fallerar annars, t.ex. "WSL environment detected but no adapters were found"). Den
# lilla runtime-avbilden från steg c räcker för provet.
has_gpu() {
    docker info --format '{{json .Runtimes}}' 2>/dev/null | grep -q nvidia || return 1
    docker run --rm --gpus all docmirror:release --version >/dev/null 2>&1
}

step_gpu() {
    docker volume inspect docmirror_models >/dev/null 2>&1 \
        || { err "volume docmirror_models missing: run 'docker compose --profile fetch-models run --rm fetch-models' first"; return 1; }
    # gpu_live_sleep (WP11.2) kräver sömnläget; de andra testerna går med det påslaget.
    MODEL_GATE=vllm-sleep
    export MODEL_GATE
    dc --profile gpu up -d --wait docling granite-vlm svg-worker \
        || { err "gpu services did not become healthy"; return 1; }
    dc --profile dev run --rm -T --no-deps -e DOCLING_URL=http://docling:5001 \
        -e VLM_URL=http://granite-vlm:8000/v1 -e SVG_URL=http://svg-worker:8000/v1 itest \
        cargo test --locked --test vlm_live --test svg_live -- --ignored gpu_live --nocapture \
        || { err "GPU live tests failed"; return 1; }
    note "gpu_live_granite + gpu_live_svg + gpu_live_sleep"
}

# Granite Docling V2 500M på CPU (profilen cpu-vlm, WP10). Frågorna om VLM-dokumentet
# (skannat-avtal.pdf) får missa (modellkvalitet), alla andra måste träffa; VLM-dokumentet
# ska ha gått VLM-vägen med page=1 och page=2.
step_cpu_models() {
    docker volume inspect docmirror_models >/dev/null 2>&1 \
        || { err "volume docmirror_models missing: run 'docker compose --profile fetch-models run --rm fetch-models' first"; return 1; }
    echo "docker build granite-cpu --target test (pytest)"
    docker build -f docker/granite-cpu.Dockerfile --target test docker \
        || { err "granite-cpu tests failed"; return 1; }
    echo "docker build granite-cpu -t docmirror-granite-cpu:release"
    docker build -f docker/granite-cpu.Dockerfile --target runtime -t docmirror-granite-cpu:release docker \
        || { err "granite-cpu build failed"; return 1; }
    # Mockarna från steg d/f har samma nätverksalias (granite-vlm, svg-worker); annars
    # fördelar DNS anropen mellan mock och granite-cpu.
    dc --profile mock --profile dev rm -sf mock-granite mock-svg docling >/dev/null 2>&1 || true
    scen=$(new_scenario cpu-vlm) || { err "cannot prepare scenario"; return 1; }
    echo "evaluate (cpu-vlm)"
    run_docmirror cpu-vlm docmirror-cpu-vlm "$scen" evaluate /src /dst \
        --questions /config/questions.jsonl --report-dir /reports --report-label cpu-vlm \
        --note "Profilen cpu-vlm (scripts/release-check.sh --cpu-models): riktig Granite Docling V2 500M på CPU (granite-cpu, transformers 5.23.0, bf16), sida för sida via docling-rs-serve; native-vägen med Tesseract swe; ingen SVG. Tiderna gäller CPU på maskinen som körde release-kontrollen (Docker)." \
        > "$scen/evaluate.out" || { cat "$scen/evaluate.out"; err "evaluate (cpu-vlm) failed"; return 1; }
    grep '^{"evaluate"' "$scen/evaluate.out"
    report=$(ls "$scen"/reports/*.md 2>/dev/null | head -n 1)
    [ -n "$report" ] || { err "no evaluate report"; return 1; }
    rows=$(grep -E '^\| q[0-9]+ \|' "$report")
    non_vlm_misses=$(printf '%s\n' "$rows" | grep -v 'skannat-avtal.pdf' | grep -v '| träff |')
    if [ -n "$non_vlm_misses" ]; then
        printf '%s\n' "$non_vlm_misses"
        err "questions outside the VLM document missed (cpu-vlm)"
        return 1
    fi
    vlm_total=$(printf '%s\n' "$rows" | grep -c 'skannat-avtal.pdf')
    vlm_hits=$(printf '%s\n' "$rows" | grep 'skannat-avtal.pdf' | grep -c '| träff |')
    md="$scen/dst/avtal/skannat-avtal.pdf.md"
    [ -f "$md" ] || { err "missing $md"; return 1; }
    grep -q '^route: "vlm"' "$md" || { err "skannat-avtal.pdf did not go the VLM route"; return 1; }
    for p in 1 2; do
        grep -q "^<!-- docmirror:loc page=$p -->" "$md" || { err "skannat-avtal.pdf.md lacks page=$p"; return 1; }
    done
    if grep -q 'VLM-MOCK' "$md"; then err "mock answered instead of granite-cpu"; return 1; fi
    run_docmirror cpu-vlm docmirror-cpu-vlm "$scen" check /dst || { err "DST invariants violated (cpu-vlm)"; return 1; }
    mkdir -p "$tmp/reports/cpu-vlm" && cp -R "$scen/reports/." "$tmp/reports/cpu-vlm/"
    note "non-VLM questions all hit, VLM questions $vlm_hits/$vlm_total, page=1/2 in VLM doc, invariants ok"
}

# Levande test av `docmirror watch` (WP11, profilen mock): docmirror-watch-live bevakar
# en namngiven volym; itest-watch skapar, ändrar och tar bort filer från en annan
# container och mäter tiden tills DST har uppdaterats. Först med inotify, sedan med
# bara polling (5 s). Till sist SIGTERM: slutkod 0.
step_watch() {
    for v in docmirror_cargo-registry docmirror_cargo-target; do
        docker volume create "$v" >/dev/null || { err "cannot create volume $v"; return 1; }
    done
    echo "docmirror-watch-live (events auto -> inotify on the named volume)"
    dc --profile mock up -d --wait --force-recreate docmirror-watch-live \
        || { err "docmirror-watch-live did not become healthy"; return 1; }
    WATCH_EXPECT=inotify WATCH_MAX_LATENCY_SECS=10 \
        dc --profile mock run --rm -T --no-deps itest-watch > "$tmp/watch-inotify.out" 2>&1 \
        || { cat "$tmp/watch-inotify.out"; err "itest-watch (inotify) failed"; return 1; }
    ev=$(grep 'watch live' "$tmp/watch-inotify.out" | sed 's/.*: //')
    echo "inotify: $ev"
    echo "docmirror-watch-live (events off, poll 5 s)"
    WATCH_EVENTS=off WATCH_POLL_SECS=5 dc --profile mock up -d --wait --force-recreate docmirror-watch-live \
        || { err "docmirror-watch-live (polling) did not become healthy"; return 1; }
    WATCH_EXPECT=polling WATCH_MAX_LATENCY_SECS=15 \
        dc --profile mock run --rm -T --no-deps itest-watch > "$tmp/watch-polling.out" 2>&1 \
        || { cat "$tmp/watch-polling.out"; err "itest-watch (polling) failed"; return 1; }
    po=$(grep 'watch live' "$tmp/watch-polling.out" | sed 's/.*: //')
    echo "polling: $po"
    dc --profile mock stop docmirror-watch-live || { err "cannot stop docmirror-watch-live"; return 1; }
    code=$(docker inspect "$(dc --profile mock ps -a -q docmirror-watch-live)" --format '{{.State.ExitCode}}')
    [ "$code" = "0" ] || { err "docmirror-watch-live exited with $code after SIGTERM, expected 0"; return 1; }
    note "inotify: $ev; polling 5 s: $po; SIGTERM exit 0"
}

# Den fristående användarstacken (beslut 0121): deploy/compose.yaml och env.example i en
# tom katalog utan repot, så som en ny användare får dem ur releasen, med avbilden från
# steg c i stället för ghcr. Bevakningen (up -d) blir frisk och speglar demokorpusen,
# DST klarar invarianterna, en sökning träffar text ur en bild, och en andra körning
# konverterar 0 filer.
deploy_dir=""
deploy_project="docmirror-rc-deploy-$$"
dcd() {
    (cd "$deploy_dir" && docker compose -p "$deploy_project" "$@")
}

step_deploy() {
    for img in docmirror docmirror-granite-cpu docmirror-svg-cpu; do
        grep -q "ghcr.io/mikael-gustavsson/$img:$version}" deploy/compose.yaml \
            || { err "deploy/compose.yaml does not reference $img:$version"; return 1; }
    done
    deploy_dir="$work/deploy"
    mkdir -p "$deploy_dir/dst" "$deploy_dir/state" || { err "cannot create $deploy_dir"; return 1; }
    cp deploy/compose.yaml "$deploy_dir/compose.yaml" || return 1
    cp deploy/env.example "$deploy_dir/.env" || return 1
    cp -R tests/fixtures/corpus "$deploy_dir/demo" || return 1
    chmod -R a+rX "$deploy_dir/demo" 2>/dev/null || true
    {
        echo "DOCMIRROR_IMAGE=docmirror:release"
        echo "GRANITE_CPU_IMAGE=docmirror-granite-cpu:release"
        echo "SVG_CPU_IMAGE=docmirror-svg-cpu:release"
        if ! is_windows; then
            echo "DOCMIRROR_UID=$(id -u)"
            echo "DOCMIRROR_GID=$(id -g)"
        fi
    } >> "$deploy_dir/.env"

    for p in "" vlm svg "vlm,svg" fetch-models; do
        echo "deploy: COMPOSE_PROFILES='$p' config -q"
        COMPOSE_PROFILES=$p dcd config -q || { err "deploy/compose.yaml invalid for profiles '$p'"; return 1; }
    done
    # GPU-filen (beslut 0123): versionen, git-kontexten och konfigurationen för alla lägen.
    grep -q "ghcr.io/mikael-gustavsson/docmirror:$version}" deploy/compose.gpu.yaml \
        && grep -q "convert-on-save.git#v$version:docker" deploy/compose.gpu.yaml \
        && grep -q "docmirror-svg-gpu:$version}" deploy/compose.gpu.yaml \
        || { err "deploy/compose.gpu.yaml does not reference version $version"; return 1; }
    for p in "" vlm svg "vlm,svg" fetch-models; do
        echo "deploy: compose.gpu.yaml COMPOSE_PROFILES='$p' config -q"
        COMPOSE_PROFILES=$p docker compose -f deploy/compose.gpu.yaml --env-file deploy/env.gpu.example config -q \
            || { err "deploy/compose.gpu.yaml invalid for profiles '$p'"; return 1; }
    done

    echo "deploy: docker compose up -d --wait"
    dcd up -d --wait --wait-timeout 300 || { dcd logs --tail 50; err "deploy stack did not become healthy"; return 1; }
    # Demokorpusen kopierades in nyss, så första passet skjuter ofta upp alla filer
    # (settle_secs, 10 s). Vänta på ett pass som inte skjuter upp något.
    i=0
    until dcd logs docmirror 2>/dev/null | grep '"watch pass finished"' | grep -q '"deferred":0[,}]'; do
        i=$((i + 1))
        [ "$i" -le 60 ] || { dcd logs --tail 50 docmirror; err "no watch pass without deferred files within 300 s"; return 1; }
        sleep 5
    done
    dcd logs docmirror 2>/dev/null | grep '"watch pass finished"' | grep '"deferred":0[,}]' | tail -n 1
    dcd stop docmirror || { err "cannot stop the watch service"; return 1; }
    dcd run --rm -T --no-deps docmirror check /dst || { err "DST invariants violated (deploy)"; return 1; }
    hits=$(grep -rl -i 'styrgrupp' "$deploy_dir/dst" --include='*.md' | wc -l | tr -d ' ')
    [ "$hits" -ge 2 ] || { err "expected 'styrgrupp' in at least 2 documents, found $hits"; return 1; }
    dcd run --rm -T docmirror convert /src /dst > "$deploy_dir/second.out" || { err "convert (deploy) failed"; return 1; }
    converted=$(summary_field "$deploy_dir/second.out" converted)
    [ "$converted" = "0" ] || { err "convert after watch converted '$converted' files, expected 0"; return 1; }
    dcd down -v --remove-orphans >/dev/null 2>&1
    note "standalone compose: watch healthy, check ok, $hits hits, 2nd run 0"
}

# ---------------------------------------------------------------------------
# Körning och sammanfattning

record() { printf '%s|%s|%s|%s\n' "$1" "$2" "$3" "$4" >> "$tmp/.results"; }

failed_step=""

# $1 = id, $2 = namn, $3 = funktion.
run_step() {
    id=$1 name=$2 fn=$3
    log="$logs/$id.log"
    if [ -n "$failed_step" ]; then
        record "$id" "$name" "not run" "-"
        return 0
    fi
    info "[$id] $name ..."
    : > "$tmp/.note"
    start=$(now)
    if [ "$verbose" -eq 1 ]; then
        rcfile="$tmp/.rc"
        { "$fn"; echo $? > "$rcfile"; } 2>&1 | tee "$log"
        rc=$(cat "$rcfile")
    else
        "$fn" > "$log" 2>&1
        rc=$?
    fi
    secs=$(( $(now) - start ))
    n=$(cat "$tmp/.note" 2>/dev/null)
    if [ "$rc" -eq 0 ]; then
        record "$id" "$name" "PASS" "$secs|$n"
        info "[$id] PASS (${secs}s) $n"
    else
        record "$id" "$name" "FAIL" "$secs|see $log"
        failed_step="$id"
        echo "release-check: [$id] FAIL after ${secs}s; last lines of $log:" >&2
        tail -n 40 "$log" >&2
    fi
}

skip_step() { record "$1" "$2" "$3" "-|$4"; info "[$1] $3"; }

write_override
total_start=$(now)
info "version $version, project $project, temp $tmp"

run_step a "git: clean tree, Cargo.lock committed" step_git
run_step b "compose config -q (10 profiles, 2 combinations)" step_compose
if [ "$prebuilt" -eq 1 ]; then
    run_step c "prebuilt images (workflow built lint/test/runtime/mock-openai) + image checks" step_build
else
    run_step c "docker build lint/test/runtime/mock-openai + image checks" step_build
fi
run_step d "itest (docling_live) + itest-mock" step_itest
run_step e "e2e cpu: evaluate 1.0, 2nd run 0, --force, check" step_e2e_cpu
run_step f "e2e mock: MOCK_SVG=ok (0.9, SVG) + broken (partial)" step_e2e_mock
if [ "$with_svg_worker" -eq 1 ]; then
    run_step g "svg-worker image build" step_svg_worker
else
    skip_step g "svg-worker image build" "skipped" "not requested (--with-svg-worker)"
fi
if [ "$want_gpu" -eq 0 ]; then
    skip_step h "GPU live tests (gpu_live_granite, gpu_live_svg, gpu_live_sleep)" "skipped" "not requested (--gpu)"
elif [ -n "$failed_step" ]; then
    record h "GPU live tests (gpu_live_granite, gpu_live_svg, gpu_live_sleep)" "not run" "-"
elif has_gpu; then
    run_step h "GPU live tests (gpu_live_granite, gpu_live_svg, gpu_live_sleep)" step_gpu
else
    skip_step h "GPU live tests (gpu_live_granite, gpu_live_svg, gpu_live_sleep)" "skipped (no GPU)" "no NVIDIA runtime/GPU found"
fi
if [ "$want_cpu_models" -eq 1 ]; then
    run_step i "e2e cpu-vlm: Granite 500M on CPU, page markers" step_cpu_models
else
    skip_step i "e2e cpu-vlm: Granite 500M on CPU, page markers" "skipped" "not requested (--cpu-models)"
fi
if [ "$want_watch" -eq 1 ]; then
    run_step j "watch live (mock): inotify + polling latency, SIGTERM" step_watch
else
    skip_step j "watch live (mock): inotify + polling latency, SIGTERM" "skipped" "not requested (--watch)"
fi
run_step k "deploy: standalone compose (watch, check, search, 2nd run 0)" step_deploy

total=$(( $(now) - total_start ))
if [ -z "$failed_step" ]; then overall="PASS"; else overall="FAIL (step $failed_step)"; fi

if [ "$update_reports" -eq 1 ] && [ -z "$failed_step" ]; then
    # En rapport med samma namn (samma dag) ersätts helt, även bildkatalogen.
    for kind in cpu mock cpu-vlm; do
        [ -d "$tmp/reports/$kind" ] || continue
        for md in "$tmp/reports/$kind"/*.md; do
            [ -f "$md" ] || continue
            stem=$(basename "$md" .md)
            rm -rf "reports/$stem" "reports/$stem.md"
        done
        cp -R "$tmp/reports/$kind/." reports/ && info "copied $kind report to reports/"
    done
fi

{
    echo "# docmirror release-check $version"
    echo
    echo "- Resultat: **$overall**"
    echo "- Commit: \`$(git rev-parse --short HEAD)\`$( [ -n "$(git status --porcelain)" ] && echo ' (ändrad arbetskopia)')"
    echo "- Datum: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "- Total tid: ${total}s"
    echo "- Loggar: \`$logs\`"
    echo "- Rapporter: \`$tmp/reports\`"
    echo
    echo "| Steg | Kontroll | Status | Tid (s) | Anmärkning |"
    echo "|---|---|---|---|---|"
    while IFS='|' read -r id name status secs rest; do
        echo "| $id | $name | $status | $secs | $rest |"
    done < "$tmp/.results"
} > "$summary_file"

echo
cat "$summary_file"
echo
info "summary written to $summary_file"

[ -z "$failed_step" ]
