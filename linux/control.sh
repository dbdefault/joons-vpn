#!/usr/bin/env bash
set -euo pipefail

ACTION="${1:-}"
case "$ACTION" in
  status|on|off|exit) ;;
  *)
    printf '{"ok":false,"connected":false,"mode":"unknown","ip":"","message":"expected status|on|off|exit"}\n'
    exit 1
    ;;
esac
if [ "$ACTION" = "exit" ]; then ACTION="status"; fi

RUNTIME="/opt/joons-vpn-3/runtime"
SERVICE="joons3-vpn-engine.service"
LOCK="/run/joons3-vpn.lock"
EXPECTED="$(tr -d ' \r\n' < "$RUNTIME/expected.txt")"

emit() {
  local ok="$1" conn="$2" mode="$3" ip="$4" msg="$5"
  jq -cn --argjson ok "$ok" --argjson connected "$conn" --arg mode "$mode" --arg ip "$ip" --arg message "$msg" \
    '{ok:$ok,connected:$connected,mode:$mode,ip:$ip,message:$message}'
}

check_integrity() {
  for f in mihomo geoip.dat geosite.dat config.yaml; do
    local want got
    want="$(jq -r --arg f "$f" '.files[$f] // empty' "$RUNTIME/manifest.json" | tr '[:lower:]' '[:upper:]')"
    got="$(sha256sum "$RUNTIME/$f" | awk '{print toupper($1)}')"
    if [ -z "$want" ] || [ "$want" != "$got" ]; then
      return 1
    fi
  done
  return 0
}

tun_up() {
  ip link show dev JOONS-TUN >/dev/null 2>&1
}

selected_seattle() {
  systemctl is-active --quiet "$SERVICE" || return 1
  tun_up || return 1
  local secret now
  secret="$(awk -F"'" '/^secret:/ {print $2; exit}' "$RUNTIME/config.yaml")"
  now="$(curl -fs --noproxy '*' --max-time 3 -H "Authorization: Bearer $secret" http://127.0.0.1:19091/proxies/EXIT 2>/dev/null | jq -r '.now // empty' || true)"
  [ "$now" = "SEATTLE" ]
}

probe_ip() {
  selected_seattle || return 0
  local url ip
  for url in https://api.ipify.org https://ipv4.icanhazip.com; do
    ip="$(curl -4 -fs --noproxy '*' --max-time 7 "$url" 2>/dev/null | tr -d ' \r\n' || true)"
    if [[ "$ip" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]]; then
      printf '%s' "$ip"
      return 0
    fi
  done
}

wait_down() {
  local i=0
  while [ $i -lt 30 ]; do
    if ! systemctl is-active --quiet "$SERVICE" && ! tun_up; then
      return 0
    fi
    sleep 0.3
    i=$((i + 1))
  done
  return 1
}

rollback() {
  local reason="$1"
  if ! systemctl stop "$SERVICE" >/dev/null 2>&1; then
    emit false false unknown "" "$reason; engine stop failed"
  elif ! wait_down; then
    emit false false unknown "" "$reason; tunnel shutdown not confirmed"
  else
    emit false false off "" "$reason; rolled back"
  fi
  exit 1
}

exec 9>"$LOCK"
if ! flock -w 20 9; then
  emit false false unknown "" "Another operation is running"
  exit 1
fi

if [ "$ACTION" = "off" ]; then
  systemctl stop "$SERVICE" >/dev/null 2>&1 || true
  if ! wait_down; then
    emit false false unknown "" "Tunnel shutdown not confirmed"
    exit 1
  fi
  emit true false off "" "JOONS VPN off"
  exit 0
fi

if [ "$ACTION" = "on" ]; then
  if ! systemctl is-active --quiet "$SERVICE"; then
    if ! check_integrity; then
      emit false false off "" "Runtime integrity check failed"
      exit 1
    fi
    if ! systemctl start "$SERVICE" >/dev/null 2>&1; then
      rollback "Engine startup failed"
    fi
    i=0
    while [ $i -lt 70 ]; do
      if selected_seattle; then break; fi
      if ! systemctl is-active --quiet "$SERVICE"; then break; fi
      sleep 0.5
      i=$((i + 1))
    done
  fi
  ip="$(probe_ip)"
  if [ -n "$ip" ] && [ "$ip" = "$EXPECTED" ] && selected_seattle; then
    emit true true seattle "$ip" "Seattle verified"
    exit 0
  else
    rollback "Seattle exit not verified"
  fi
fi

# status
if ! systemctl is-active --quiet "$SERVICE" && ! tun_up; then
  emit true false off "" "JOONS VPN off"
  exit 0
fi

ip="$(probe_ip)"
if [ -n "$ip" ] && [ "$ip" = "$EXPECTED" ] && selected_seattle; then
  emit true true seattle "$ip" "Seattle verified"
  exit 0
fi

emit false false unverified "$ip" "Seattle exit not verified"
exit 1
