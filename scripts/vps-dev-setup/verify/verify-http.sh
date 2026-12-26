#!/usr/bin/env bash
# Verify the HTTPS entry point of the Spillway VPS. Run from a client machine on
# the Tailnet. Deploys a throwaway "whoami" container, checks it, then removes it.
#
#   export SPILLWAY_HOST=dev-server-1 SPILLWAY_DEV_DOMAIN=dev.example.com
#   SPILLWAY_PUBLIC_IP=203.0.113.10 SPILLWAY_PUBLIC_IP6=2001:db8::10 ./verify-http.sh
set -uo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_HOST SPILLWAY_DEV_DOMAIN SPILLWAY_PUBLIC_IP SPILLWAY_PUBLIC_IP6 \
  SPILLWAY_WHOAMI_IMAGE SPILLWAY_CERT_WAIT_SECONDS

HOST="${SPILLWAY_HOST:?set SPILLWAY_HOST to the SSH host of the environment, e.g. dev-server-1}"
SPILLWAY_DEV_DOMAIN="${SPILLWAY_DEV_DOMAIN:?set SPILLWAY_DEV_DOMAIN to the dev domain, e.g. dev.example.com}"
SPILLWAY_PUBLIC_IP="${SPILLWAY_PUBLIC_IP:-}"
SPILLWAY_PUBLIC_IP6="${SPILLWAY_PUBLIC_IP6:-}"   # IPv6 checks need IPv6 connectivity on this machine
DEMO="spillway-http-check"
DEMO_URL="https://$DEMO.$SPILLWAY_DEV_DOMAIN"
SPILLWAY_WHOAMI_IMAGE="${SPILLWAY_WHOAMI_IMAGE:-docker.io/traefik/whoami:latest}"
SPILLWAY_CERT_WAIT_SECONDS="${SPILLWAY_CERT_WAIT_SECONDS:-180}"

fails=0
check() {
  local desc=$1; shift
  if "$@" &>/dev/null; then printf 'PASS  %s\n' "$desc"
  else printf 'FAIL  %s\n' "$desc"; fails=$((fails + 1)); fi
}
not() { ! "$@"; }
remote() { ssh -o BatchMode=yes -o ConnectTimeout=10 "$HOST" "$@"; }

resolves_to_tailscale_ip() { # 4|6
  local expected resolved db
  [[ "$1" == 4 ]] && db=ahostsv4 || db=ahostsv6
  expected="$(tailscale ip "-$1" "$HOST" 2>/dev/null | head -n1)"
  resolved="$(getent "$db" "random-check.$SPILLWAY_DEV_DOMAIN" | awk 'NR == 1 { print $1 }')"
  [[ -n "$expected" && "$resolved" == "$expected" ]]
}
demo_answers_over() { curl "-$1" -fsS --max-time 10 "$DEMO_URL" | grep -q '^Hostname:'; }
wildcard_cert_served() {
  echo | openssl s_client -connect "$DEMO.$SPILLWAY_DEV_DOMAIN:443" -servername "$DEMO.$SPILLWAY_DEV_DOMAIN" 2>/dev/null \
    | openssl x509 -noout -ext subjectAltName 2>/dev/null | grep -qF "*.$SPILLWAY_DEV_DOMAIN"
}
demo_answers() { curl -fsS --max-time 10 "$DEMO_URL" | grep -q '^Hostname:'; }
status_is() { [[ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 "$1")" == "$2" ]]; }
noindex_header() { curl -fsS -o /dev/null -D - --max-time 10 "$DEMO_URL" | grep -qi '^x-robots-tag: noindex'; }

cleanup() {
  remote "rm -f ~/.config/spillway/traefik/routes/$DEMO.yml; podman rm -f $DEMO" &>/dev/null
}
trap cleanup EXIT

echo "== DNS"
check "A    *.${SPILLWAY_DEV_DOMAIN} -> Tailscale IPv4 of $HOST" resolves_to_tailscale_ip 4
check "AAAA *.${SPILLWAY_DEV_DOMAIN} -> Tailscale IPv6 of $HOST" resolves_to_tailscale_ip 6

echo "== Traefik"
check "traefik.service active"              remote 'systemctl --user is-active --quiet traefik.service'
check "no Podman API socket exposed"        not remote 'systemctl --user is-active --quiet podman.socket'
check "dashboard/API port 8080 not open"    not remote 'ss -ltnH | grep -q ":8080 "'

route_yaml() {
  cat <<EOF
http:
  routers:
    $DEMO:
      rule: "Host(\`$DEMO.$SPILLWAY_DEV_DOMAIN\`)"
      entryPoints: [websecure]
      service: $DEMO
  services:
    $DEMO:
      loadBalancer:
        servers:
          - url: "http://$DEMO:80"
EOF
}

echo "== Demo workspace ($DEMO_URL)"
remote "podman rm -f $DEMO >/dev/null 2>&1; podman run -d --name $DEMO --network edge --cpus 1 --memory 64m --memory-swap 64m --pids-limit 64 --cap-drop=ALL --cap-add=NET_BIND_SERVICE --security-opt=no-new-privileges $SPILLWAY_WHOAMI_IMAGE >/dev/null" \
  || echo "WARN  demo container failed to start"
# Write to a temp file then rename, so Traefik never reads a half-written route.
route_yaml | remote "cat > ~/.config/spillway/traefik/routes/$DEMO.yml.tmp && mv ~/.config/spillway/traefik/routes/$DEMO.yml.tmp ~/.config/spillway/traefik/routes/$DEMO.yml" \
  || echo "WARN  demo route could not be written"

# The first certificate can take a minute or two (DNS-01 propagation).
printf 'Waiting for a valid certificate (up to %ss)' "$SPILLWAY_CERT_WAIT_SECONDS"
for ((i = 0; i < SPILLWAY_CERT_WAIT_SECONDS; i += 5)); do
  demo_answers 2>/dev/null && break
  printf '.'; sleep 5
done
echo

check "demo answers over HTTPS with a trusted certificate" demo_answers
check "demo answers over IPv4"                            demo_answers_over 4
check "demo answers over IPv6"                            demo_answers_over 6
check "served certificate is the wildcard *.${SPILLWAY_DEV_DOMAIN}"  wildcard_cert_served
check "X-Robots-Tag: noindex header present"              noindex_header
check "unknown subdomain returns 404"                     status_is "https://no-such-workspace-$RANDOM.$SPILLWAY_DEV_DOMAIN" 404

cleanup
sleep 3
check "removed route returns 404"                         status_is "$DEMO_URL" 404

for ip in $SPILLWAY_PUBLIC_IP $SPILLWAY_PUBLIC_IP6; do
  echo "== Public exposure ($ip)"
  for port in 443 8443; do
    check "port $port closed on $ip"         not timeout 5 bash -c "exec 3<>/dev/tcp/$ip/$port"
  done
done

echo
if (( fails > 0 )); then echo "$fails check(s) failed"; exit 1; fi
echo "All checks passed"
