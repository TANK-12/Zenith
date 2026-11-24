# Zenith: three plans and my pick

date: 2026-11-24 · for: Emerson · Relay task 1394

Three planners (Claude Opus 5.5, high effort, each in its own fresh session, none reading the others) each wrote a full Zenith plan around your idea: the last program people need, defined by AI and always getting better. Each one measured Forge before writing. The full plans are in `~/Forge/docs/plans/` (the 2026-11-24 files, about 250 to 330 lines each).

## My pick: plan B, Living Core

Why: it makes the part that keeps Zenith improving (tests, staged updates, instant undo) the core, and it starts on tools we already run every day, so Zenith can change fastest at the start without locking anything in.

I would also borrow two ideas: plan A's "Change this" button on every screen (that is how people ask B for changes) and plan C's typing help everywhere (as a later phase).

## Plan A: Refined Studio

- One window of small, fast tools over your animated backgrounds, with one bar and one search.
- New idea: every screen has a "Change this" button. You say what you want, an AI builds it in a safe copy and shows it beside the old one. Keep it, bin it or share it.
- Zenith itself grows the same way: your AI crew turns everyone's requests and crash reports into small checked changes every day.
- Built with Tauri (a small Rust core) and web screens. Rust is slower to build on the laptop and needs about 4 to 7 GB of disk (estimated).
- Best for: the most polished, product-like result.

## Plan B: Living Core

- A small, stable core whose only job is to run, test, ship and undo the parts. Everything you see, even the main screen, is a swappable part.
- Anyone (you, an AI, another user) wishes for a change; AI writes it; tests, light and dark screenshots, a second AI critic and a slow rollout decide whether it ships. A bad change is undone in a second.
- AI keeps defining Zenith after launch, proposing new parts and redesigns, while you and the checks decide what stays.
- Built with plain Python and web screens, like Forge's own tools, so no big downloads. A Rust core waits until measurements say it is worth it.
- Best for: changing fast and safely, which is your "improve a lot at the start".

## Plan C: Everywhere

- Zenith is a helper living on each of your devices; the window is only one way in. The phone, the browser, the keyboard, the wallpaper and your other PCs are others.
- Your typing help, AI, backgrounds, projects and jobs follow you everywhere, even with no Zenith window open (a real keyboard on Linux and Android).
- It improves in three rings: it learns your habits, turns requests into updates, and the community remixes modules.
- Built with Rust for the core and the typing engine. Most ambitious, and the most work and risk for one person with AI helpers.
- Best for: "the benefits even when you leave Zenith".

## Does Zenith take in Forge?

All three plans say yes, and so do I. Zenith takes Forge in and Forge stops being a separate product, because two products would split every session's work in two.

- Until then, Forge keeps running as your daily tool, and every Forge app opens inside Zenith through a bridge.
- Each Forge app moves over once its Zenith version has worked cleanly, without a fixed date.
- Forge releases carry on with fixes and small updates until Zenith's first public release. After that, one last Forge release points people to Zenith's importer.

## What starts now, whatever you pick

All three plans share this groundwork, so it is going ahead:

- the new Zenith project with short rules every AI reads first, an index made by the tool, and short README files;
- the dev tool that maps and checks the project;
- the look: colours for light, dark and wallpaper-tinted modes (all three plans use web screens), the top bar and the side panels, with screenshots.

Nothing from the core of any plan gets built until you choose.

## What only you can decide

1. Which plan: A, B or C (or B with A's button, my pick).
2. Prices, payments and checkout, the licence, the creator share and payouts. None of the plans picks these, and nothing in the early phases depends on them. My recommendations are in the final report.
