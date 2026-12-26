#!/usr/bin/env bash
set -Eeuo pipefail
trap 'result=$?; if (( result != 0 )); then echo RYNIT_GAMING_TEST_FAILED exit=$result line=$LINENO; fi' EXIT
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
ulimit -c 0
root=/sys/fs/cgroup
export XDG_STATE_HOME=/run/rynit-gaming-lab
install -d -o ryngame -g ryngame -m700 "$XDG_STATE_HOME"
install -d -m755 "$XDG_STATE_HOME/bin"
export RYNIT_FRAME_PATH="$XDG_STATE_HOME/frame-cgroup"
export RYNIT_FRAME_START="$XDG_STATE_HOME/frame-start"
export RYNIT_FRAME_PAIRS=30
export RYNIT_FRAME_SAMPLES=120
idle_pairs=30
frame_mode=kvm-benchmark
if grep -qw 'lab.gaming_tcg=1' /proc/cmdline; then
    frame_mode=tcg-functional
    # Validate command and cgroup behavior only; TCG has no GPU and cannot
    # produce useful frame-performance measurements.
    RYNIT_FRAME_PAIRS=0
    RYNIT_FRAME_SAMPLES=4
    idle_pairs=2
fi
cat > "$XDG_STATE_HOME/bin/gamemoderun" <<'WRAPPER'
#!/usr/bin/env bash
set -Eeuo pipefail
printf 'wrapper-invoked\n' >> "$RYNIT_GAMEMODE_TRACE"
exec "$@"
WRAPPER
chmod 755 "$XDG_STATE_HOME/bin/gamemoderun"
export PATH="$XDG_STATE_HOME/bin:$PATH"
export RYNIT_GAMEMODE_TRACE="$XDG_STATE_HOME/gamemode.trace"
mkfifo "$XDG_STATE_HOME"/{release,ready}
exec 8<>"$XDG_STATE_HOME/release" 9<>"$XDG_STATE_HOME/ready"

game() (
    trap - ERR
    local baseline
    baseline=$(</proc/self/cgroup)
    exec runuser -u ryngame -- env RYNIT_TEST_BASELINE="$baseline" XDG_STATE_HOME="$XDG_STATE_HOME" PATH="$PATH" RYNIT_GAMEMODE_TRACE="$RYNIT_GAMEMODE_TRACE" RYNIT_FRAME_PATH="$RYNIT_FRAME_PATH" RYNIT_FRAME_START="$RYNIT_FRAME_START" RYNIT_FRAME_SAMPLES="$RYNIT_FRAME_SAMPLES" rynctl gaming "$@"
)

empty() {
    local -a groups
    for _ in {1..100}; do
        groups=("$root"/rynit/gaming-[0-9]*)
        if [[ ! -d ${groups[0]} ]]; then
            broker_idle
            return
        fi
        sleep .05
    done
    return 1
}

broker_idle() {
    local proc comm
    for _ in {1..100}; do
        for proc in /proc/[0-9]*; do
            [[ -r $proc/comm ]] || continue
            IFS= read -r comm < "$proc/comm" || continue
            if [[ $comm == rynit-gaming ]]; then
                sleep .05
                continue 2
            fi
        done
        return 0
    done
    echo RYNIT_GAMING_BROKER_REMAINED_AFTER_IDLE
    pgrep -a -x rynit-gaming || true
    return 1
}

set_socket_state() {
    case $1 in
        off)
            rynctl --system stop gaming-control.socket
            if rynctl --system is-active --quiet gaming-control.socket; then
                echo RYNIT_GAMING_IDLE_SOCKET_DID_NOT_STOP
                return 1
            fi
            ;;
        on)
            rynctl --system start gaming-control.socket
            rynctl --system is-active --quiet gaming-control.socket
            ;;
        *) return 2 ;;
    esac
    if rynctl --system is-active --quiet gaming-control.service; then
        echo RYNIT_GAMING_IDLE_BROKER_WAS_ACTIVE
        return 1
    fi
    empty
}

idle_probe() {
    local socket_state=$1 pair=$2
    python3 - "$socket_state" "$pair" "$XDG_STATE_HOME/pid1-idle.jsonl" <<'PY'
import json
from pathlib import Path
import sys
import time

label, pair, destination = sys.argv[1:]

def read_sample():
    status = Path('/proc/1/status').read_text()
    counters = {}
    for line in status.splitlines():
        if line.startswith(('voluntary_ctxt_switches:', 'nonvoluntary_ctxt_switches:')):
            key, value = line.split(':', 1)
            counters[key] = int(value.strip())
    schedstat = [int(value) for value in Path('/proc/1/schedstat').read_text().split()]
    if len(schedstat) < 3 or len(counters) != 2:
        raise RuntimeError('PID 1 scheduling counters are unavailable')
    return {
        'runtime_ns': schedstat[0],
        'voluntary': counters['voluntary_ctxt_switches'],
        'involuntary': counters['nonvoluntary_ctxt_switches'],
        'wchan': Path('/proc/1/wchan').read_text().strip(),
    }

before = read_sample()
started = time.monotonic_ns()
time.sleep(1.0)
elapsed = time.monotonic_ns() - started
after = read_sample()
row = {
    'pair': int(pair),
    'socket': label,
    'elapsed_ns': elapsed,
    'pid1_runtime_ns': after['runtime_ns'] - before['runtime_ns'],
    'pid1_voluntary_switches': after['voluntary'] - before['voluntary'],
    'pid1_involuntary_switches': after['involuntary'] - before['involuntary'],
    'wchan_before': before['wchan'],
    'wchan_after': after['wchan'],
}
with open(destination, 'a', encoding='utf-8') as stream:
    stream.write(json.dumps(row, sort_keys=True) + '\n')
print('RYNIT_GAMING_PID1_IDLE_SAMPLE ' + json.dumps(row, sort_keys=True))
PY
}

set_socket_state on
# A broker crash must preserve a running delegated workload, then reap
# its subtree without another socket request.
game on
game run -- bash -c 'echo "$$" > "$XDG_STATE_HOME/survivor"; exec sleep 30' || exit $? &
survivor_runner=$!
timeout 5 bash -c 'until [[ -s $XDG_STATE_HOME/survivor ]]; do sleep .01; done'
survivor=$(<"$XDG_STATE_HOME/survivor")
[[ $survivor =~ ^[1-9][0-9]+$ ]]
original_group=$(<"/proc/$survivor/cgroup")
[[ $original_group == 0::/rynit/gaming-* ]]
broker_main() {
    rynctl --system show gaming-control.service | sed -n 's/^MainPID=//p'
}
old_broker=$(broker_main)
[[ $old_broker =~ ^[1-9][0-9]+$ && $(readlink "/proc/$old_broker/exe") == /usr/lib/rynit/rynit-gaming ]]
kill -KILL "$old_broker"
for _ in {1..100}; do
    new_broker=$(broker_main)
    if [[ $new_broker =~ ^[1-9][0-9]+$ && $new_broker != "$old_broker" ]]; then break; fi
    sleep .05
done
[[ $new_broker =~ ^[1-9][0-9]+$ && $new_broker != "$old_broker" ]]
[[ $(<"/proc/$survivor/cgroup") == "$original_group" ]]
kill -TERM "$survivor"
survivor_code=0
wait "$survivor_runner" || survivor_code=$?
[[ $survivor_code == 143 ]]
empty
echo "RYNIT_BROKER_RECOVERED old=$old_broker new=$new_broker workload=$survivor cleanup=1"
game off

# Measure PID 1 runtime and context-switch deltas in paired one-second idle
# windows. The broker must remain absent in both states; only its socket is
# switched. These samples are descriptive, not a game-performance benchmark.
: > "$XDG_STATE_HOME/pid1-idle.jsonl"
for ((pair = 0; pair < idle_pairs; pair++)); do
    if (( pair % 2 == 0 )); then first=off; second=on; else first=on; second=off; fi
    set_socket_state "$first"
    idle_probe "$first" "$pair"
    set_socket_state "$second"
    idle_probe "$second" "$pair"
done
set_socket_state on
python3 - "$XDG_STATE_HOME/pid1-idle.jsonl" "$idle_pairs" <<'PY'
import json
import statistics
import sys

with open(sys.argv[1], encoding='utf-8') as stream:
    rows = [json.loads(line) for line in stream]
expected_pairs = int(sys.argv[2])
by_pair = {}
for row in rows:
    by_pair.setdefault(row['pair'], {})[row['socket']] = row
for key in ('pid1_runtime_ns', 'pid1_voluntary_switches', 'pid1_involuntary_switches'):
    differences = [pair['on'][key] - pair['off'][key] for pair in by_pair.values()]
    print(f'RYNIT_GAMING_PID1_IDLE_SUMMARY metric={key} pairs={len(differences)} '
          f'median_socket_on_minus_off={statistics.median(differences)} '
          f'on_higher={sum(value > 0 for value in differences)}')
if (len(rows) != expected_pairs * 2 or len(by_pair) != expected_pairs
        or any(set(pair) != {'on', 'off'} for pair in by_pair.values())):
    raise SystemExit('incomplete paired PID 1 idle sample set')
PY
echo RYNIT_GAMING_PID1_IDLE_MEASUREMENT_COMPLETE

weight_probe='
    group=$(< /proc/self/cgroup)
    group=/sys/fs/cgroup${group#0::}
    cpu=$(<"$group/cpu.weight")
    memory=$(<"$group/memory.low")
    hard=$(<"$group/memory.max")
    io=$(<"$group/io.weight")
    expected_hard=${4:-max}
    printf "RYNIT_GAMING_OBSERVED group=%s cpu=%s io=%s memory.low=%s memory.max=%s expected=%s,%s,%s,%s\n" "$group" "$cpu" "$io" "$memory" "$hard" "$1" "$2" "$3" "$expected_hard"
    [[ $group == "$RYNIT_GAMING_CGROUP"/rynit-game-* ]]
    [[ $cpu == "$1" ]]
    if [[ -f $group/io.weight ]]; then [[ $io == "default $2" ]]; fi
    [[ $memory == "$3" ]]
    [[ $hard == "$expected_hard" ]]
    printf "RYNIT_GAMING_WEIGHT cpu=%s io=%s\n" "$1" "$([[ ! -f $group/io.weight ]] || echo "$2")"
'

# Measure only the broker while its supervised workload sleeps.
game on
game run -- bash -c 'touch "$XDG_STATE_HOME/idle-ready"; sleep 3' &
idle_runner=$!
timeout 5 bash -c 'until [[ -e $XDG_STATE_HOME/idle-ready ]]; do sleep .01; done'
broker_pid=$(rynctl --system show gaming-control.service | sed -n 's/^MainPID=//p')
[[ $broker_pid =~ ^[1-9][0-9]*$ ]]
python3 - "$broker_pid" <<'PYPROBE'
import sys,time
from pathlib import Path
stat = Path("/proc") / sys.argv[1] / "schedstat"
def sample():
    return tuple(map(int,stat.read_text().split()))
before = sample()
start = time.monotonic_ns()
time.sleep(1)
after = sample()
elapsed = time.monotonic_ns()-start
print(f"RYNIT_BROKER_IDLE elapsed_ns={elapsed} cpu_ns={after[0]-before[0]} slices={after[2]-before[2]}")
if after[0] - before[0] > elapsed // 100:
    raise SystemExit("broker consumed over 1% of one CPU while workload slept")
PYPROBE
wait "$idle_runner"
empty
game off

# Hold one partially written connection open past the complete-request timeout.
# A simultaneous valid launch must still be admitted promptly by the same broker.
slow_ready="/tmp/rynit-gaming-slow-client-$$"
slow_client_log="$XDG_STATE_HOME/slow-client.log"
rm -f "$slow_ready"
game on
game run -- /usr/bin/python3 -c 'import socket,sys,time; client=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM); client.connect("/run/rynit/sockets/gaming-control"); client.sendall(b"R1\nent"); open(sys.argv[1],"w").close(); time.sleep(1); assert client.recv(128) == b""; client.close()' "$slow_ready" >"$slow_client_log" 2>&1 &
slow_client_pid=$!
for _ in {1..500}; do
    [[ -e $slow_ready ]] && break
    sleep .01
done
if [[ ! -e $slow_ready ]]; then
    cat "$slow_client_log"
    echo RYNIT_GAMING_SLOW_CLIENT_DID_NOT_START
    exit 1
fi
for _ in {1..100}; do
    broker_state=$(rynctl --system show gaming-control.service)
    if grep -Eq '^MainPID=[1-9][0-9]*$' <<<"$broker_state"; then break; fi
    sleep .01
done
grep -Eq '^MainPID=[1-9][0-9]*$' <<<"$broker_state"
launch_started=$(date +%s%3N)
game run -- /usr/bin/true
launch_ms=$(( $(date +%s%3N) - launch_started ))
slow_client_limit_ms=400
if [[ $frame_mode == tcg-functional ]]; then slow_client_limit_ms=1500; fi
if (( launch_ms >= slow_client_limit_ms )); then
    echo "RYNIT_GAMING_SLOW_CLIENT_BLOCKED_LAUNCH ms=$launch_ms"
    exit 1
fi
wait "$slow_client_pid"
rm -f "$slow_ready"
empty
if rynctl --system is-failed gaming-control.service; then
    echo RYNIT_GAMING_INCOMPLETE_REQUEST_FAILED_BROKER
    exit 1
fi
echo "RYNIT_GAMING_SLOW_CLIENT_NONBLOCKING ms=$launch_ms"
echo RYNIT_GAMING_INCOMPLETE_REQUEST_RECOVERED
game off
rynctl --system is-active --quiet gaming-control.socket
empty
echo RYNIT_GAMING_IDLE_BROKER_ABSENT

# Disabled mode directly executes the command in its original cgroup.
game run -- bash -ec '[[ $(</proc/self/cgroup) == "$RYNIT_TEST_BASELINE" ]]'
empty
game on
game profile balanced
game run -- bash -ec "$weight_probe" probe 100 100 0
empty
game run -- bash -ec '
    path=$(sed -n "s/^0:://p" /proc/self/cgroup)
    [[ ! -e "/sys/fs/cgroup$path/cpuset.cpus" ]]
    echo RYNIT_GAMING_CPUSET_UNREQUESTED_DISABLED
'
empty
game profile performance --memory-max=1G
game profile latency --game steam-123 --memory-max=640M
if game profile latency --game ../invalid; then exit 1; fi
memory_kib=$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo)
page_size=$(getconf PAGESIZE)
performance_low=$((memory_kib * 1024 / 32))
((performance_low <= 256 * 1024 * 1024)) || performance_low=$((256 * 1024 * 1024))
performance_low=$((performance_low / page_size * page_size))
latency_low=$((memory_kib * 1024 / 16))
((latency_low <= 512 * 1024 * 1024)) || latency_low=$((512 * 1024 * 1024))
latency_low=$((latency_low / page_size * page_size))
game run --game steam-123 -- bash -ec "$weight_probe" probe 600 300 "$latency_low" 671088640
empty
allowed_cpus=$(awk '/^Cpus_allowed_list:/ { print $2 }' /proc/self/status)
selected_cpu=${allowed_cpus%%[-,]*}
game profile balanced --game cpu-affinity --cpus "$selected_cpu"
game run --game cpu-affinity -- bash -ec '
    expected=$1
    actual=$(awk "/^Cpus_allowed_list:/ { print \$2 }" /proc/self/status)
    printf "RYNIT_GAMING_CPU_AFFINITY expected=%s actual=%s\\n" "$expected" "$actual"
    [[ $actual == "$expected" ]]
    cgroup=$(sed -n "s/^0:://p" /proc/self/cgroup)
    [[ $(<"/sys/fs/cgroup$cgroup/cpuset.cpus") == "$expected" ]]
    [[ $(<"/sys/fs/cgroup$cgroup/cpuset.cpus.effective") == "$expected" ]]
    python3 -c '\''import os,sys; os.sched_setaffinity(0, set(range(4))); actual=os.sched_getaffinity(0); expected={int(sys.argv[1])}; print(f"RYNIT_GAMING_CPUSET_CONFINED_AFTER_AFFINITY_CHANGE actual={sorted(actual)}"); assert actual == expected'\'' "$expected"
' _ "$selected_cpu"
empty
echo RYNIT_GAMING_CPU_AFFINITY_COMPLETE
game profile balanced --game physical-core-policy --cpus physical-cores
game run --game physical-core-policy -- bash -ec '
    leaf=$(sed -n "s/^0:://p" /proc/self/cgroup)
    python3 - "$leaf" <<'\''PY'\''
import pathlib, sys

def cpus(value):
    result = set()
    for part in value.strip().split(","):
        bounds = part.split("-", 1)
        first = int(bounds[0])
        last = int(bounds[1]) if len(bounds) == 2 else first
        result.update(range(first, last + 1))
    return result

root = pathlib.Path("/sys/fs/cgroup")
leaf = root / sys.argv[1].lstrip("/")
allowed = cpus((leaf.parent / "cpuset.cpus.effective").read_text())
expected = set()
seen = set()
for cpu in sorted(allowed):
    siblings = frozenset(cpus(pathlib.Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list").read_text()))
    if siblings not in seen:
        seen.add(siblings)
        expected.add(min(allowed & siblings))
actual = cpus((leaf / "cpuset.cpus.effective").read_text())
print(f"RYNIT_GAMING_PHYSICAL_CORE_MASK allowed={sorted(allowed)} selected={sorted(actual)} expected={sorted(expected)}")
assert actual == expected
PY
'
empty
echo RYNIT_GAMING_PHYSICAL_CORE_POLICY_COMPLETE
game profile balanced --game unavailable-cpu --cpus=1023
if game run --game unavailable-cpu -- /usr/bin/true; then exit 1; fi
empty
echo RYNIT_GAMING_UNAVAILABLE_CPU_FAIL_CLOSED
game run --game unknown -- bash -ec "$weight_probe" probe 300 200 "$performance_low" 1073741824
empty
game run -- bash -ec "$weight_probe" probe 300 200 "$performance_low" 1073741824
empty
game profile performance --memory-max=none
game run -- bash -ec "$weight_probe" probe 300 200 "$performance_low"
empty

# Explicit GameMode composition wraps the command, forwards its argv, and
# keeps the selected Rynit cgroup policy around the real workload.
: > "$RYNIT_GAMEMODE_TRACE"
chown ryngame:ryngame "$RYNIT_GAMEMODE_TRACE"
game run --gamemode -- bash -ec "$weight_probe" probe 300 200 "$performance_low"
grep -Fxq wrapper-invoked "$RYNIT_GAMEMODE_TRACE"
empty
echo RYNIT_GAMEMODE_CGROUP_COMPOSITION_COMPLETE
missing_gamemode_log="$XDG_STATE_HOME/gamemode-missing.log"
if runuser -u ryngame -- env PATH=/usr/bin:/bin HOME=/home/ryngame \
    XDG_STATE_HOME="$XDG_STATE_HOME" rynctl gaming run --gamemode -- /usr/bin/true \
    >"$missing_gamemode_log" 2>&1; then
    exit 1
fi
grep -Fq -- "--gamemode requires Feral GameMode's gamemoderun in PATH" "$missing_gamemode_log"
empty
echo RYNIT_GAMEMODE_MISSING_FAIL_CLOSED

# A strict limit must contain an OOM inside the launch subtree and clean it up.
game profile balanced --memory-max=64M
oom_probe='
    group=$(</proc/self/cgroup)
    group=/sys/fs/cgroup${group#0::}
    python3 -c "blocks=[]; exec(\"while True:\\n blocks.append(bytearray(4194304))\")" &
    child=$!
    set +e
    wait "$child"
    code=$?
    set -e
    kills=0
    while read -r key value; do
        [[ $key == oom_kill ]] && kills=$value
    done < "$group/memory.events"
    printf "RYNIT_GAMING_OOM exit=%s oom_kill=%s memory.max=%s\\n" "$code" "$kills" "$(<"$group/memory.max")"
    [[ $code == 137 && $kills -ge 1 ]]
'
game run -- bash -ec "$oom_probe"
empty
game profile balanced --memory-max=none
echo RYNIT_GAMING_MEMORY_OOM_COMPLETE

# Exec failure and a signal-killed game both release their group.
if game run -- /no/such/rynit-game; then exit 1; fi
empty
code=0
game run -- bash -c 'kill -KILL "$$"' || code=$?
[[ $code == 137 ]]
empty
echo RYNIT_GAMING_CRASH_CLEANUP_COMPLETE

# The leader exits with status 42 while an independent session keeps running.
# The detached process will only exit once the test has checked the group.
game run -- bash -c '
    setsid bash -c '"'"'echo "$$ $(</proc/self/cgroup)" >&9; read -r -t 15 <&8'"'"' &
    exit 42
' || exit $? &
runner=$!
read -r -t 10 descendant leaf <&9
[[ $leaf == 0::/rynit/gaming-*/rynit-game-* ]]
[[ -d $root${leaf#0::} && -d /proc/$descendant ]]
kill -0 "$runner"
echo release >&8
code=0
wait "$runner" || code=$?
[[ $code == 42 && ! -d /proc/$descendant ]]
empty
echo RYNIT_GAMING_DETACHED_CLEANUP_COMPLETE

# Cancel the actual launcher, leaving a sibling run alive in its own group.
game run -- bash -c '
    cgroup=$(</proc/self/cgroup)
    group=/sys/fs/cgroup${cgroup#0::}
    mkdir "$group/child"
    echo "$$" > "$group/child/cgroup.procs"
    echo "$PPID $$ $(</proc/self/cgroup)" >&9
    exec /usr/bin/sleep 30
' || exit $? &
runner=$!
read -r -t 10 launcher leader leaf <&9
game run -- bash -c 'echo "$$ $(</proc/self/cgroup)" >&9; read -r -t 15 <&8' &
sibling_runner=$!
read -r -t 10 sibling sibling_leaf <&9
[[ $leaf != "$sibling_leaf" ]]
kill -TERM "$launcher"
code=0
wait "$runner" || code=$?
[[ $code == 137 && ! -d /proc/$leader && ! -d $root${leaf#0::} ]]
[[ -d /proc/$sibling && -d $root${sibling_leaf#0::} ]]
echo release >&8
wait "$sibling_runner"
empty
echo RYNIT_GAMING_CANCEL_CLEANUP_COMPLETE

# SIGQUIT must also cancel the complete game process tree.
game run -- bash -c 'echo "$PPID $$ $(</proc/self/cgroup)" >&9; exec /usr/bin/sleep 30' || exit $? &
runner=$!
read -r -t 10 launcher leader leaf <&9
kill -QUIT "$launcher"
code=0
wait "$runner" || code=$?
[[ $code == 137 && ! -d /proc/$leader && ! -d $root${leaf#0::} ]]
empty
echo RYNIT_GAMING_QUIT_CLEANUP_COMPLETE

# A parent-death guardian must clean the cgroup if the launcher is SIGKILLed.
game run -- bash -c '
    cgroup=$(</proc/self/cgroup)
    group=/sys/fs/cgroup${cgroup#0::}
    mkdir "$group/child"
    echo "$$" > "$group/child/cgroup.procs"
    echo "$PPID $$ $(</proc/self/cgroup)" >&9
    exec /usr/bin/sleep 30
' || exit $? &
runner=$!
read -r -t 10 launcher leader leaf <&9
kill -KILL "$launcher"
code=0
wait "$runner" || code=$?
[[ $code == 137 ]]
for _ in {1..100}; do
    [[ ! -d /proc/$leader && ! -d $root${leaf#0::} ]] && break
    sleep .05
done
[[ ! -d /proc/$leader && ! -d $root${leaf#0::} ]]
empty
echo RYNIT_GAMING_KILL_CLEANUP_COMPLETE

game off
game run --game steam-123 -- bash -ec '[[ $(</proc/self/cgroup) == "$RYNIT_TEST_BASELINE" ]]'
game run --gamemode -- bash -ec '[[ $(</proc/self/cgroup) == "$RYNIT_TEST_BASELINE" ]]'
[[ $(grep -c '^wrapper-invoked$' "$RYNIT_GAMEMODE_TRACE") == 2 ]]
empty
echo RYNIT_GAMEMODE_DISABLED_FORWARD_COMPLETE
runuser -u ryngame -- env XDG_STATE_HOME="$XDG_STATE_HOME" python3 - <<'PY'
import json, os, statistics, subprocess, time

environment = os.environ.copy()
direct = ["/usr/bin/true"]
managed = ["/usr/bin/rynctl", "gaming", "run", "--", "/usr/bin/true"]

def sample(command):
    start = time.perf_counter_ns()
    subprocess.run(command, env=environment, check=True, stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL)
    return time.perf_counter_ns() - start

for _ in range(10):
    sample(direct)
    sample(managed)
pairs = []
for index in range(120):
    if index % 2:
        managed_ns, direct_ns = sample(managed), sample(direct)
    else:
        direct_ns, managed_ns = sample(direct), sample(managed)
    pairs.append(managed_ns - direct_ns)
ordered = sorted(pairs)
p95 = ordered[(len(ordered) * 95 + 99) // 100 - 1]
print(json.dumps({
    "pairs": len(pairs),
    "median_extra_ns": int(statistics.median(pairs)),
    "mean_extra_ns": int(statistics.mean(pairs)),
    "p95_extra_ns": p95,
}, sort_keys=True))
leftovers = []
for entry in os.scandir("/proc"):
    if entry.name.isdecimal():
        try:
            with open(f"/proc/{entry.name}/comm", encoding="utf-8") as comm:
                if comm.read().strip() == "rynit-gaming":
                    leftovers.append(int(entry.name))
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            pass
if leftovers:
    raise SystemExit(f"gaming launcher processes remained after disabled runs: {leftovers}")
PY
empty

# Compare CPU scheduling weight under a sibling cgroup load. The C workload
# models CPU-bound frame work but has no renderer or GPU.
echo "RYNIT_GAMING_FRAME_MODE type=$frame_mode pairs=$RYNIT_FRAME_PAIRS samples=$RYNIT_FRAME_SAMPLES"
if (( RYNIT_FRAME_PAIRS == 0 )); then
    echo RYNIT_GAMING_FRAME_TEST_SKIPPED reason=tcg-performance-not-representative
else
    frame_samples="$XDG_STATE_HOME/frame-samples.jsonl"
    : > "$frame_samples"
    game on
    game profile balanced --game frame-probe
    for ((pair = 1; pair <= RYNIT_FRAME_PAIRS; pair++)); do
    if (( pair % 2 )); then profiles=(balanced performance); else profiles=(performance balanced); fi
    for profile in "${profiles[@]}"; do
        game profile "$profile" --game frame-probe
        rm -f "$RYNIT_FRAME_PATH" "$RYNIT_FRAME_START"
        sample="$XDG_STATE_HOME/frame-$pair-$profile.json"
        : > "$sample"
        game run --game frame-probe -- bash -ec '
            leaf=$(sed -n "s/^0:://p" /proc/self/cgroup)
            [[ $leaf == /rynit/gaming-*/rynit-game-* ]]
            printf "%s\n" "$leaf" > "$RYNIT_FRAME_PATH"
            for _ in {1..200}; do [[ -e $RYNIT_FRAME_START ]] && break; sleep .005; done
            [[ -e $RYNIT_FRAME_START ]]
            exec /usr/lib/rynit/gaming-frame-probe "$RYNIT_FRAME_PATH" "$RYNIT_FRAME_START"
        ' > "$sample" &
        runner=$!
        for _ in {1..500}; do [[ -s $RYNIT_FRAME_PATH ]] && break; sleep .01; done
        if [[ ! -s $RYNIT_FRAME_PATH ]]; then
            echo "RYNIT_GAMING_FRAME_CGROUP_TIMEOUT profile=$profile"
            cat "$sample" || true
            kill -TERM "$runner" 2>/dev/null || true
            wait "$runner" 2>/dev/null || true
            exit 1
        fi
        leaf=$(<"$RYNIT_FRAME_PATH")
        game_group="$root$leaf"
        parent=${game_group%/*}
        background="$parent/rynit-frame-benchmark-background"
        mkdir "$background"
        echo 100 > "$background/cpu.weight"
        yes > /dev/null &
        background_pid=$!
        echo "$background_pid" > "$background/cgroup.procs"
        for _ in {1..100}; do
            current=$(sed -n "s/^0:://p" "/proc/$background_pid/cgroup" 2>/dev/null || true)
            [[ $current == "${background#"$root"}" ]] && break
            sleep .005
        done
        current=$(sed -n "s/^0:://p" "/proc/$background_pid/cgroup")
        [[ $current == "${background#"$root"}" ]]
        touch "$RYNIT_FRAME_START"
        wait "$runner"
        kill "$background_pid"
        wait "$background_pid" 2>/dev/null || true
        if [[ -d $background ]]; then
            rmdir "$background" 2>/dev/null || [[ ! -e $background ]]
        fi
        empty
        row=$(python3 - "$pair" "$profile" "$sample" <<'PY'
import json
import sys

pair, profile, path = int(sys.argv[1]), sys.argv[2], sys.argv[3]
with open(path, encoding="utf-8") as stream:
    result = json.load(stream)
row = {"pair": pair, "profile": profile, **{
    key: result[key] for key in ("p50_ns", "p95_ns", "p99_ns", "checksum")
}}
print(json.dumps(row, sort_keys=True))
PY
        )
        printf '%s\n' "$row" >> "$frame_samples"
    done
    done
    python3 - "$frame_samples" "$RYNIT_FRAME_PAIRS" <<'PY'
import json
import statistics
import sys

with open(sys.argv[1], encoding="utf-8") as stream:
    rows = [json.loads(line) for line in stream]
expected_pairs = int(sys.argv[2])
pairs = {}
for row in rows:
    pairs.setdefault(row["pair"], {})[row["profile"]] = row
if len(rows) != expected_pairs * 2 or set(pairs) != set(range(1, expected_pairs + 1)):
    raise SystemExit("incomplete gaming CPU frame benchmark")
differences = [pairs[pair]["performance"]["p99_ns"] - pairs[pair]["balanced"]["p99_ns"]
              for pair in range(1, expected_pairs + 1)]
print("RYNIT_GAMING_FRAME_RAW_BEGIN")
for row in rows:
    print("RYNIT_GAMING_FRAME_SAMPLE " + json.dumps(row, sort_keys=True))
print("RYNIT_GAMING_FRAME_RAW_END")
print("RYNIT_GAMING_FRAME_SUMMARY "
      f"pairs={len(differences)} "
      f"performance_minus_balanced_p99_median_ns={statistics.median(differences)} "
      f"performance_p99_lower={sum(value < 0 for value in differences)} "
      f"equal={sum(value == 0 for value in differences)} "
      f"higher={sum(value > 0 for value in differences)}")
PY
    echo RYNIT_GAMING_FRAME_BENCHMARK_COMPLETE
fi
game off
empty
echo RYNIT_GAMING_TEST_COMPLETE
rynctl poweroff
