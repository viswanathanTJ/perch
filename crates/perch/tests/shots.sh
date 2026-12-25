#!/bin/sh
# Renders every state of the window under Xvfb and checks what a screenshot cannot: that
# nothing warns, and that no resource page scrolls at 1280x900 or 1366x768, however many
# threads the processor has.
#     scripts/dev.sh ubuntu crates/perch/tests/shots.sh
# The parts are independent, each with its own X server and bus, and run side by side.
# `crates/perch/tests/shots.sh dark threads` runs only those.
# Only `perchd --mock` and examples/fake_daemon.rs are used; neither signals a process.
# Images land in dist/shots/<distro>/.
set -eu
cd "$(dirname "$0")/../../.."

bin=${CARGO_TARGET_DIR:-target}/debug
out=dist/shots/$(. /etc/os-release && echo "$ID")

if [ "${1:-}" != --part ]; then
    cargo build -q -p perch -p perchd --bins --examples
    mkdir -p "$out"
    logs=$(mktemp -d)
    parts=${*:-dark light threads states churn}
    display=110
    for part in $parts; do
        display=$((display + 1))
        (
            status=0
            xvfb-run -n "$display" -s '-screen 0 1920x1080x24' dbus-run-session -- \
                sh crates/perch/tests/shots.sh --part "$part" >"$logs/$part" 2>&1 || status=$?
            echo "$status" >"$logs/$part.status"
        ) &
    done
    wait
    failures=0
    for part in $parts; do
        echo "== $part"
        cat "$logs/$part"
        [ "$(cat "$logs/$part.status")" = 0 ] || failures=$((failures + 1))
    done
    if "$bin/perch" --tab nonsense 2>/dev/null; then
        echo "FAIL: a bad --tab was accepted"
        failures=$((failures + 1))
    fi
    desktop-file-validate crates/perch/data/org.perch.Perch.desktop || failures=$((failures + 1))
    # The project has no public address yet, so a missing homepage is not a failure here.
    appstreamcli validate --no-net --override=url-homepage-missing=info \
        crates/perch/data/org.perch.Perch.metainfo.xml || failures=$((failures + 1))
    echo "$failures failed part(s) or check(s); images in $out"
    [ "$failures" -eq 0 ]
    exit
fi

part=$2
log=$(mktemp)
# No renderer variables, so the app picks its own as it does for a user.
unset GSK_RENDERER GDK_DISABLE
export GDK_BACKEND=x11 NO_AT_BRIDGE=1 GTK_A11Y=none
export ADW_DEBUG_COLOR_SCHEME=prefer-dark
[ "$part" != light ] || export ADW_DEBUG_COLOR_SCHEME=prefer-light
# Match GNOME's window buttons: close only.
export XDG_CONFIG_HOME="$(mktemp -d)"
mkdir "$XDG_CONFIG_HOME/gtk-4.0"
printf '[Settings]\ngtk-decoration-layout=appmenu:close\n' >"$XDG_CONFIG_HOME/gtk-4.0/settings.ini"
daemon_pid= app_pid= failures=0 width=1280
trap 'for p in $app_pid $daemon_pid; do kill "$p" 2>/dev/null || :; done' EXIT

fail() {
    echo "FAIL: $*"
    failures=$((failures + 1))
}
daemon() {
    stop_daemon
    case $1 in
    mock) "$bin/perchd" --mock >>"$log" 2>&1 & ;;
    *) "$bin/examples/fake_daemon" "$@" >>"$log" 2>&1 & ;;
    esac
    daemon_pid=$!
    gdbus wait --session --timeout 10 org.perch.Monitor1
}
stop_daemon() {
    [ -n "$daemon_pid" ] || return 0
    kill "$daemon_pid"
    wait "$daemon_pid" 2>/dev/null || :
    daemon_pid=
}
app() {
    "$bin/perch" "$@" >>"$log" 2>&1 &
    app_pid=$!
    gdbus wait --session --timeout 10 org.perch.Perch
    sleep 2
    # Where the pointer rests there is a tooltip; the screenshots want none.
    ! command -v xdotool >/dev/null || xdotool mousemove 1919 1079
}
# act NAME [VARIANT]
act() {
    gdbus call --session --dest org.perch.Perch --object-path /org/perch/Perch/window/1 \
        --method org.gtk.Actions.Activate "$1" "[${2:+<$2>}]" '{}' >/dev/null
    sleep 0.4
}
size() {
    width=$1
    act debug-width "int32 $1"
    sleep 0.6
}
quit() {
    act debug-close
    # With a dialog open, the first close only dismisses the dialog.
    if [ "${1:-}" = dialog ]; then act debug-close; fi
    i=0
    while kill -0 "$app_pid" 2>/dev/null; do
        i=$((i + 1))
        if [ "$i" -gt 30 ]; then
            fail "perch still runs after its window closed"
            kill "$app_pid"
            break
        fi
        sleep 0.1
    done
    app_pid=
}
# The window only, at whatever size it was last given.
shot() {
    echo "SHOT $1" >>"$log"
    sleep 0.6
    case $width in
    1280) crop=1280x900 ;;
    1366) crop=1366x768 ;;
    1920) crop=1920x1080 ;;
    *) crop=${width}x820 ;;
    esac
    import -window root -crop "$crop+0+0" "$out/$1.png"
}
state() {
    act debug-state
    grep '^page=' "$log" | tail -n 1
}
# Opens a page, which must fit the window without scrolling.
fits() {
    act page "'$1'"
    sleep 1.5
    now=$(state)
    case $now in
    "page=$1 "*" scrolls=false "*) ;;
    *) fail "$1 at $width: $now" ;;
    esac
}
resources="cpu memory gpu disk network temperature battery"

case $part in
dark | light)
    prefix=
    [ "$part" = dark ] || prefix=light-
    daemon churn
    app
    sleep 3
    for w in 1280 1366; do
        size $w
        for page in $resources; do
            fits "$page"
            shot "$prefix$w-$page"
        done
        for page in overview apps processes startup installed; do
            act page "'$page'"
            sleep 1.5
            shot "$prefix$w-$page"
        done
    done
    size 1280
    act page "'apps'"
    act debug-expand 'int32 1'
    sleep 2
    shot "${prefix}apps-open"
    act page "'cpu'"
    act apps-view "'stacked'"
    shot "${prefix}cpu-stacked"
    act range "'twelve-hours'"
    sleep 3
    shot "${prefix}cpu-twelve-hours"
    act page "'overview'"
    act edit-cards
    shot "${prefix}overview-edit"
    act debug-scroll 'int32 4000'
    shot "${prefix}overview-edit-bottom"
    act edit-cards
    act preferences
    sleep 1
    shot "${prefix}preferences"
    quit dialog
    if [ "$part" = dark ]; then
        daemon many
        app --tab processes
        sleep 4
        for w in 1280 1366; do
            size $w
            shot "processes-500-$w"
            echo "500 processes, debug build, at $w: $(state)"
        done
        act debug-expand 'int32 0'
        sleep 2
        shot processes-open
        quit
        daemon churn
        app
        echo "window RSS, debug build: $(awk '/^VmRSS/ {print $2}' "/proc/$app_pid/status") kB"
        act about
        sleep 1
        shot about
        quit dialog
        app --tab idle
        shot tab-idle
        quit
        app --tab network
        "$bin/perch" --tab gpu
        sleep 3
        shot second-instance-gpu
        quit
        daemon mock
        app
        size 1920
        for page in overview cpu memory; do
            act page "'$page'"
            sleep 2
            shot "wide-$page"
        done
        quit
    fi
    ;;
threads)
    for threads in 4 16 32; do
        daemon churn "$threads"
        app --tab cpu
        sleep 2
        for w in 1280 1366; do
            size $w
            fits cpu
            shot "cpu-${threads}threads-$w"
        done
        quit
    done
    ;;
states)
    stop_daemon
    app
    shot daemon-absent
    daemon mock
    sleep 3
    shot daemon-back
    quit

    # No battery, GPU numbers or sensors: those pages and cards are not there.
    daemon bare
    app
    size 1280
    shot bare-overview
    act page "'temperature'"
    case $(state) in
    "page=temperature "*) fail "a page for sensors the machine lacks opened" ;;
    esac
    for page in cpu memory disk network; do
        fits "$page"
        shot "bare-$page"
    done
    quit

    # A service from before GetHardware and GetHistory: the pages say so.
    daemon old
    app
    size 1280
    shot old-service-overview
    fits cpu
    shot old-service-cpu
    fits memory
    shot old-service-memory
    act page "'apps'"
    act debug-expand 'int32 0'
    shot old-service-apps
    quit

    # A long command and user name, and a protected app.
    daemon long
    app --tab apps
    size 1280
    act debug-expand 'int32 0'
    shot long-command
    size 700
    shot narrow-long-command
    quit

    # Narrow: one column, and the sidebar as icons.
    daemon mock
    app
    size 700
    shot narrow-overview
    act page "'memory'"
    shot narrow-memory
    act page "'apps'"
    shot narrow-apps
    quit
    ;;
churn)
    # Refreshes must not move the keyboard or close the open row.
    daemon churn
    app --tab apps
    size 1280
    act debug-expand 'int32 3'
    before=$(state)
    shot churn-before
    # The fake replaces an app every third refresh and changes every value.
    sleep 9
    after=$(state)
    shot churn-after
    if [ "${before#*open=}" = "${after#*open=}" ]; then
        echo "stable across refreshes: $after"
    else
        fail "the table moved
  before: $before
  after:  $after"
    fi
    quit
    ;;
*)
    fail "no part called $part"
    ;;
esac

stop_daemon
grep -E 'SHOT|WARNING' "$log" | grep -B3 -A2 'reported min height' >&2 || :
warnings=$(grep -E 'CRITICAL|WARNING|panicked|Theme parser' "$log" |
    sed 's/^(perch:[0-9]*): //; s/[0-9:.]*: / /; s/0x[0-9a-f]*//' | sort | uniq -c | head -20 || :)
if [ -n "$warnings" ]; then
    echo "$warnings"
    fail "warnings in the log"
fi
echo "$failures failure(s)"
[ "$failures" -eq 0 ]
