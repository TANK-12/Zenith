# ADR-009: One local core service with strict change rules
date: 2026-11-24

## Status
accepted (task 1394, Phase 1; designed in and checked after the plan critic)

## Context
The faces are web pages (ADR-005) and the core is Rust (ADR-006). Something
must serve the pages and keep settings, undo and records where a restart
cannot lose them. Other pages run on this machine too: every Forge app is a
local web page on 127.0.0.1, and browsers count those as the same site as
zenithd (sites ignore ports), so cookies cannot tell them apart.

## Decision
- `crates/zenithd` is the one core service: http on 127.0.0.1 only, port
  47860, standard library only. Faces, the recovery page and the API all
  come from it; the window host only shows its pages.
- Every request must name zenithd in its Host header (no DNS rebinding).
- Every change needs this start's token: the header `X-Zenith-Token` (a page
  reads it from /api/session, which only zenithd's own origin can read), or
  a hidden field on the recovery page's forms. When the browser sends
  `Origin` or `Sec-Fetch-Site`, they must say zenithd's own page.
- No cookies, no CORS headers, `frame-ancestors 'self'`. Forge apps shown in
  panes come from other ports, so they can neither read the token nor pass
  these checks.
- The recovery page is plain HTML with forms and no JavaScript, and still
  works when the store will not open.

## Consequences
- Locks in: one address for every face; the same pages work in the window,
  a browser and (Phase 3) a phone.
- Cost: a hand-written http server must stay strict; its tests and a breaker
  critic hold it.
- To undo: the faces only use `packages/zenith-shell/src/api.js`; a custom protocol in the window
  could stand in for http with no change to the faces.
- Revisit when: Zenith serves other machines (Phase 2 pairing needs real
  authentication), or a face needs streaming updates.
