# Forge frame contract in a Zenith pane: five real apps
date: 2026-11-25 · for: the next session on the Forge bridge (task 1435)

What was checked: a running Forge app opened in a Zenith pane (zenith-shell, sandboxed
frame) and went through Forge's frame contract: the app says ready, Zenith sends its theme
(made from Zenith's tokens, `packages/zenith-shell/src/logic/frame.js`), the app applies it
and says painted. data-frame="painted" on the pane's frame box means the whole round trip
happened. Nothing was started: these five apps were already running in Forge.

How (verified, run twice, the second time after the critic fixes): zenithd from this repo
on a scratch home, port 47871, reading the real Forge read-only, then for each app
`node packages/zenith-ui/build/shot.mjs "http://127.0.0.1:47871/ui/zenith-shell/?app=NAME" --dom`
and the frame box's data-frame read from the DOM.

| App | Forge frame line | Result |
|---|---|---|
| calendar | tabs | painted |
| focus | tabs | painted |
| habitnet | none (auto strip) | painted |
| devices | true | painted |
| power | tabs | painted |

Also seen in the Calendar shot: the app took Zenith's dark surfaces but kept its own lime
accent (Neon's review 2 asks for Zenith's accent; see that review). Not checked: the other
136 apps, and apps that are stopped (Start in Forge would raise Forge's window, so it was
tested against a fake Forge socket only).
