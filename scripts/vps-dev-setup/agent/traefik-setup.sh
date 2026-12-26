#!/usr/bin/env bash
# Phase 4 of the Spillway VPS setup: Traefik as the HTTPS entry point for the
# workspaces, https://<slug>.dev.<domain>, reachable from the Tailnet only.
#
#   - rootless container under the agent user, managed by Quadlet (systemd --user);
#   - wildcard Let's Encrypt certificate via OVH DNS-01 (one cert for all workspaces);
#   - routes are YAML files in ~/.config/spillway/traefik/routes/ (file provider):
#     no Podman socket is exposed to Traefik;
#   - listens on 8443; nftables (bootstrap.sh) redirects Tailnet 443 to it.
#
# Run as spillway-agent, NOT root, with a TTY (it prompts for the OVH keys once), through
# `spillway-env setup`, or alone before the tooling is installed:
#   scp traefik-setup.sh ../bin/spillway-settings.sh dev-server-1: && \
#     ssh -t dev-server-1 SPILLWAY_DEV_DOMAIN=dev.<domain> \
#       SPILLWAY_DNS_RESOLVERS="'<server>:53 <server>:53'" bash traefik-setup.sh
set -euo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_DEV_DOMAIN SPILLWAY_OVH_ENDPOINT SPILLWAY_TRAEFIK_IMAGE SPILLWAY_ACME_EMAIL \
  SPILLWAY_ACME_STAGING SPILLWAY_DNS_RESOLVERS

SPILLWAY_DEV_DOMAIN="${SPILLWAY_DEV_DOMAIN:?set SPILLWAY_DEV_DOMAIN to the dev domain, e.g. dev.example.com}"
SPILLWAY_OVH_ENDPOINT="${SPILLWAY_OVH_ENDPOINT:-ovh-eu}"
SPILLWAY_TRAEFIK_IMAGE="${SPILLWAY_TRAEFIK_IMAGE:-docker.io/library/traefik:v3}"
SPILLWAY_ACME_EMAIL="${SPILLWAY_ACME_EMAIL:-}"          # optional
SPILLWAY_ACME_STAGING="${SPILLWAY_ACME_STAGING:-no}"    # yes = Let's Encrypt staging (untrusted certs)
# DNS servers used to find the zone and check the TXT record: the zone's own authoritative
# servers (`dig +short NS <domain>`), since public resolvers may answer REFUSED from a server.
SPILLWAY_DNS_RESOLVERS="${SPILLWAY_DNS_RESOLVERS:?set SPILLWAY_DNS_RESOLVERS to the DNS servers of the zone (dig +short NS <domain>), e.g. "ns1.example.com:53 ns2.example.com:53"}"

CONF_DIR="$HOME/.config/spillway/traefik"
ROUTES_DIR="$CONF_DIR/routes"
QUADLET_DIR="$HOME/.config/containers/systemd"
OVH_SECRETS=(ovh_application_key ovh_application_secret ovh_consumer_key)

log() { printf '\n==> %s\n' "$*"; }
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# --- Preconditions ---------------------------------------------------------
[[ $EUID -ne 0 ]] || die "run as the agent user, not root"
[[ "$SPILLWAY_ACME_STAGING" =~ ^(yes|no)$ ]] || die "SPILLWAY_ACME_STAGING must be yes or no"
[[ "$SPILLWAY_DEV_DOMAIN" =~ ^[a-z0-9.-]+$ ]] || die "invalid SPILLWAY_DEV_DOMAIN: $SPILLWAY_DEV_DOMAIN"
for resolver in $SPILLWAY_DNS_RESOLVERS; do
  [[ "$resolver" =~ ^[A-Za-z0-9.-]+:[0-9]+$ ]] || die "invalid SPILLWAY_DNS_RESOLVERS, <host>:<port> expected: $resolver"
done
[[ "$(podman info --format '{{.Host.Security.Rootless}}')" == "true" ]] || die "podman is not rootless"
systemctl --user show-environment &>/dev/null || die "no systemd user session (is linger enabled?)"

# --- OVH API keys as Podman secrets ----------------------------------------
# Stored by Podman under the agent's home: any process of this user can read
# them. The key is limited to POST/DELETE on one DNS zone to bound the damage.
log "OVH secrets"
for name in "${OVH_SECRETS[@]}"; do
  if podman secret exists "$name"; then
    echo "$name: already present (podman secret rm $name to replace it)"
    continue
  fi
  [[ -t 0 ]] || die "secret $name missing and no TTY to prompt (use ssh -t)"
  read -rsp "$name: " value; echo
  [[ -n "$value" ]] || die "empty value for $name"
  printf '%s' "$value" | podman secret create "$name" - >/dev/null
  unset value
done

# --- Image, pinned by digest -----------------------------------------------
log "Traefik image"
podman pull -q "$SPILLWAY_TRAEFIK_IMAGE" >/dev/null
digest="$(podman image inspect --format '{{.Digest}}' "$SPILLWAY_TRAEFIK_IMAGE")"
[[ "$digest" == sha256:* ]] || die "could not resolve image digest"
pinned_image="${SPILLWAY_TRAEFIK_IMAGE%:*}@$digest"
echo "Pinned: $pinned_image"

# --- Static configuration --------------------------------------------------
log "Configuration ($CONF_DIR)"
install -d -m 700 "$CONF_DIR" "$ROUTES_DIR" "$QUADLET_DIR"

{
  cat <<EOF
# Managed by traefik-setup.sh - do not edit by hand.
global:
  checkNewVersion: false
  sendAnonymousUsage: false
log:
  level: INFO
accessLog: {}
entryPoints:
  websecure:
    address: ":8443"
    http:
      middlewares:
        - dev-headers@file
      tls:
        certResolver: ovh
        domains:
          - main: "*.${SPILLWAY_DEV_DOMAIN}"
providers:
  file:
    directory: /etc/traefik/routes
    watch: true
certificatesResolvers:
  ovh:
    acme:
      storage: /data/acme.json
EOF
  [[ -n "$SPILLWAY_ACME_EMAIL" ]] && echo "      email: \"$SPILLWAY_ACME_EMAIL\""
  [[ "$SPILLWAY_ACME_STAGING" == "yes" ]] && echo "      caServer: https://acme-staging-v02.api.letsencrypt.org/directory"
  cat <<'EOF'
      dnsChallenge:
        provider: ovh
        resolvers:
EOF
  for resolver in $SPILLWAY_DNS_RESOLVERS; do
    echo "          - \"$resolver\""
  done
} > "$CONF_DIR/traefik.yml"

# Shared middleware; route files only add routers and services.
cat > "$ROUTES_DIR/_defaults.yml" <<'EOF'
# Managed by traefik-setup.sh - do not edit by hand.
http:
  middlewares:
    dev-headers:
      headers:
        customResponseHeaders:
          X-Robots-Tag: "noindex, nofollow"
        contentTypeNosniff: true
        referrerPolicy: "no-referrer"
EOF

# --- Quadlet units ---------------------------------------------------------
log "Quadlet units ($QUADLET_DIR)"
cat > "$QUADLET_DIR/edge.network" <<'EOF'
# Managed by traefik-setup.sh. Shared by Traefik and the web container of each workspace.
[Network]
NetworkName=edge
EOF

{
  cat <<EOF
# Managed by traefik-setup.sh - re-run it to update the image.
[Unit]
Description=Traefik, HTTPS entry point for the Spillway workspaces

[Container]
ContainerName=traefik
Image=$pinned_image
Network=edge.network
# Firewall only allows 8443 on tailscale0 (443 on the Tailnet is redirected here).
PublishPort=8443:8443
Volume=$CONF_DIR/traefik.yml:/etc/traefik/traefik.yml:ro
Volume=$ROUTES_DIR:/etc/traefik/routes:ro
Volume=traefik-acme:/data
Environment=OVH_ENDPOINT=$SPILLWAY_OVH_ENDPOINT
EOF
  for name in "${OVH_SECRETS[@]}"; do
    upper="${name^^}"
    echo "Secret=$name,type=mount,target=/run/secrets/$name,mode=0400"
    echo "Environment=${upper}_FILE=/run/secrets/$name"
  done
  cat <<'EOF'
ReadOnly=true
Tmpfs=/tmp
DropCapability=ALL
NoNewPrivileges=true
PodmanArgs=--memory=256m --cpus=1 --pids-limit=256

[Service]
Restart=always
RestartSec=5

[Install]
WantedBy=default.target
EOF
} > "$QUADLET_DIR/traefik.container"

# --- Start -----------------------------------------------------------------
log "Start"
systemctl --user daemon-reload
systemctl --user restart traefik.service
sleep 3
systemctl --user is-active --quiet traefik.service || {
  journalctl --user -u traefik.service -n 30 --no-pager
  die "traefik.service is not running"
}

log "Done. Traefik is running; the wildcard certificate is requested in the background."
echo "Follow it with: journalctl --user -u traefik.service -f"
echo "Then run verify-http.sh from your machine."
