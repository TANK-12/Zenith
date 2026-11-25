# ADR-010: Paired device reach on a second, opt-in port
date: 2026-11-25

## Status
proposed (Slice 4A built and tested it; off by default until Emerson confirms)

## Context
ADR-009 keeps zenithd on 127.0.0.1:47860 with no cookies: only this machine
can talk to it, and the per-start token guards every change. Emerson wants
his phone, and another browser on his home network or Tailscale, to use
Zenith too. Opening the main port to the network would undo ADR-009's
guarantees, and a phone cannot read a token from a page it cannot load.

## Decision
- 127.0.0.1:47860 stays loopback-only and cookie-free, exactly as ADR-009.
- The setting `reach.lan` ("Phone and browser reach", in
  `packages/zenith-shell/src/settings.json`) is off by default. While it is
  on, `crates/zenithd` opens a separate listener on 0.0.0.0:47861
  (`ZENITH_REACH_PORT`; default the main port plus one). Turning it off, by
  a change, undo or redo, closes the port before the answer is sent.
- Pairing: this machine asks for a six-digit code (`POST /api/devices/code`),
  drawn without bias from /dev/urandom, single use, valid 300 seconds. The
  new device opens /pair (plain HTML, no scripts) and sends the code and a
  name. Five wrong codes in 60 seconds make pairing wait (429); a fresh code
  clears that count. Pairing by a loopback name is refused, because cookies
  ignore ports and one set for 127.0.0.1 would reach every local app.
- A paired device gets a 256-bit credential in the cookie `Zenith-Device`
  (`HttpOnly; SameSite=Strict`, 180 days). zenithd keeps only its SHA-256,
  with the device's id, name and times, in records/devices.json under its
  home (written atomically, mode 0600). Revoking removes the entry and the
  cookie stops working on the next request.
- Every reach request must name this machine at the reach port in `Host`:
  a loopback name, a home-network or Tailscale address (10/8, 172.16/12,
  192.168/16, 100.64/10) or an address the machine has. Other names (DNS
  rebinding) get 400. Every POST must carry `Origin` equal to
  `http://<Host>`, and `Sec-Fetch-Site: same-origin` when sent.
- Connections from any peer outside loopback, the home-network ranges and
  Tailscale are closed unanswered. Public addresses are never offered nor
  accepted in `Host`; the default-route address is offered first, so the QR
  code points at the Wi-Fi or wired network, not a Docker or VM bridge.
- Any `Zenith-Device` cookie that matches counts (a stale one of the same
  name can sit in front). No /dev/urandom means no code and no pairing (no
  weaker fallback). A devices file that exists but cannot be read is never
  written over: pairing and removing wait until it can be.
- GET /api/devices says `reach` only while the port really is open, with
  `reachWanted` and `reachError` when the setting is on but the port is not
  (Creed 5); GET /api/session says `remote`, so the shell hides Recovery and
  shows Forge apps as on the main machine on another device.
- Only /api/health (trimmed) and /pair answer an unpaired device; other
  pages redirect to /pair and the API answers 401. A paired device reads the
  token from /api/session and passes the usual `X-Zenith-Token` guard.
- Loopback only, even for a paired device: /recovery, making codes, revoking,
  starting Forge apps, and changing `reach.lan` or `music.folders` (also by
  undo or redo). That list lives in `crates/zenithd/src/server.rs`, not the
  settings registry, so rolling the registry back cannot loosen it.

## Consequences
- Locks in: one service with two listeners; the faces need no change to be
  used from a phone; the shell's Devices and reach dialog
  (`packages/zenith-shell/src/devices.js`) turns reach on and pairs.
- Cost: zenithd now has a network-facing surface. Plain http on the home
  network means someone on that network who can watch traffic could copy a
  cookie; Tailscale encrypts, a home Wi-Fi only as far as its password does.
  The pairing rate limit is global, so a neighbour could make pairing wait,
  never succeed by guessing (about 25 tries per code's life).
- To undo: turn `reach.lan` off (the port closes at once) or delete the
  devices file; removing the listener code leaves ADR-009 untouched.
- Revisit when: Zenith needs TLS for reach (a certificate per machine), or
  paired devices need narrower rights than this machine's own pages.
