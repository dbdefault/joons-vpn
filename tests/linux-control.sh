#!/usr/bin/env bash
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export tmp
mkdir "$tmp/bin" "$tmp/runtime"
# Allow only local data-processing tools. A missing mock fails closed.
for tool in bash tr awk jq sha256sum flock; do
  ln -s "$(command -v "$tool")" "$tmp/bin/$tool"
done
sed -e 's|^RUNTIME=.*|RUNTIME="$tmp/runtime"|' -e 's|^LOCK=.*|LOCK="$tmp/lock"|' \
  "$here/linux/control.sh" > "$tmp/control.sh"
for name in mihomo geoip.dat geosite.dat config.yaml; do
  printf 'fixture\n' > "$tmp/runtime/$name"
done
hash=$(sha256sum "$tmp/runtime/mihomo" | awk '{print $1}')
jq -n --arg h "$hash" '{files:{"mihomo":$h,"geoip.dat":$h,"geosite.dat":$h,"config.yaml":$h}}' \
  > "$tmp/runtime/manifest.json"

systemctl() {
  case "$1" in
    is-active) [[ $(<"$tmp/active") == 1 ]] ;;
    start) printf 1 > "$tmp/active"; [[ $start_result == ok ]] ;;
    stop)
      [[ $stop_result != fail ]] || return 1
      if [[ $stop_result == down ]]; then printf 0 > "$tmp/active"; fi
      ;;
    *) return 1 ;;
  esac
}
ip() { [[ $(<"$tmp/active") == 1 ]]; }
curl() {
  case "${!#}" in
    http://127.0.0.1:19091/proxies/EXIT) printf '{"now":"SEATTLE"}' ;;
    https://api.ipify.org|https://ipv4.icanhazip.com) printf '%s' "$observed" ;;
    *) return 1 ;;
  esac
}
sleep() { :; }
export -f systemctl ip curl sleep

failures=0
check() {
  local label=$1 action=$2 expected=$4 want_mode=$8 rc=0 reply
  printf '%s' "$3" > "$tmp/active"
  printf '%s' "$expected" > "$tmp/runtime/expected.txt"
  export observed=$5 start_result=$6 stop_result=$7
  reply=$(PATH="$tmp/bin" bash "$tmp/control.sh" "$action") || rc=$?
  if [[ $rc == "$9" ]] && jq -e --arg mode "$want_mode" \
     '.mode == $mode and (.connected == ($mode == "seattle")) and (.ok == ($mode == "seattle"))' \
     <<< "$reply" >/dev/null; then
    printf 'PASS %s\n' "$label"
  else
    printf 'FAIL %s: exit=%s %s\n' "$label" "$rc" "$reply"
    failures=$((failures + 1))
  fi
}
check startup-failed-stop-failed on 0 203.0.113.7 '' fail fail unknown 1
check startup-failed-wait-timeout on 0 203.0.113.7 '' fail stuck unknown 1
check startup-failed-stopped on 0 203.0.113.7 '' fail down off 1
check mismatch-stop-failed on 1 203.0.113.7 203.0.113.8 ok fail unknown 1
check mismatch-wait-timeout on 1 203.0.113.7 203.0.113.8 ok stuck unknown 1
check mismatch-stopped on 1 203.0.113.7 203.0.113.8 ok down off 1
check empty-status status 1 '' '' ok down unverified 1
check missing-observed status 1 203.0.113.7 '' ok down unverified 1
check missing-expected status 1 '' 203.0.113.7 ok down unverified 1
check empty-on on 1 '' '' ok down off 1
check valid-status status 1 203.0.113.7 203.0.113.7 ok down seattle 0
check valid-on on 1 203.0.113.7 203.0.113.7 ok down seattle 0
exit "$failures"
