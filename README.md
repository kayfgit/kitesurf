<img src="docs/icon.svg" width="72" alt="">

# Kitesurf

Type what you want done, and Claude does it on your Windows PC.

**TL;DR**

- Press **Alt+W**, type something like "open Notepad and write a shopping list", and press Enter.
- It works in the apps you already have, by clicking and typing like you would.
- It can draw and write on the screen itself: ask for "a little house", then "make it a little bigger".
- **Escape stops it** at once, and it pauses whenever you touch the mouse or keyboard, unless you turn that off. It asks before it sends, buys or deletes something, and you can choose what it asks about.
- It uses your own Claude plan through Claude Code, so there's no API key. It's built to be light on slow PCs.

## What you need

- Windows 11 (Windows 10 should work, but isn't tested)
- [Claude Code](https://claude.com/claude-code), installed and signed in: run `claude auth login` once

## Keys

| Key | What it does |
| --- | --- |
| Alt+W | Opens the box. While Claude is working, stops it |
| Enter | Starts |
| Escape | Stops, says no, or closes the box |
| Ctrl+Enter | Says yes when Kitesurf asks |

Right-click the icon by the clock for the settings file, starting with Windows, and closing Kitesurf.

If something about a request isn't clear, such as which app you mean, Kitesurf asks and you type the answer into the box. That also works if you take your time.

## Settings

The settings file explains each setting, and changes count from the next request on (the shortcut needs Kitesurf closed and opened again). After an update, new settings are added at its end and yours stay as they are.

| Setting | At first | What it does |
| --- | --- | --- |
| `hotkey` | `alt+w` | The shortcut |
| `model` | `claude-sonnet-5-6` | Which Claude; see [Measuring](#measuring) |
| `safe_mode` | `on` | Asks before risky actions. `off` never asks |
| `ask_before` | everything | What safe mode asks about: `sending`, `deleting`, `money`, `posting`, `account`, `commands`, and `unsure` for what Claude itself wants to check |
| `off_limits` | | Programs Claude may never see or use |
| `mouse_trail` | `on` | The soft streak that shows where the mouse went |
| `mouse_trail_color`, `mouse_trail_size`, `mouse_trail_fade` | `white`, `16`, `600` | How it looks, and how long it takes to disappear in thousandths of a second |
| `mouse_trail_recorded` | `off` | Whether screenshots and recordings show it |
| `mouse_glide` | `200` | How long the mouse takes to cross the screen, in thousandths of a second. `0` makes it jump |
| `mouse_return` | `on` | Puts the mouse back where you had it |
| `pause_mouse`, `pause_keyboard` | `on` | Waits while you use the mouse or the keyboard |
| `pause_time` | `1000` | How long after your last touch it goes on, in thousandths of a second |
| `drawing_speed` | `100` | How fast it draws, in percent, from `10` to `1000`. `0` shows everything at once |
| `box_place` | `bottom` | Where the box opens: `top`, `middle` or `bottom` |
| `box_width` | `560` | How wide the box is, from `320` to `2000`, but never wider than the screen |
| `box_size` | `100` | How large the box is with its text, in percent, from `50` to `300` |
| `box_seconds` | `8` | How long the box stays after it's done. `0` keeps it open |
| `box_focus` | `on` | Lets you answer a question without clicking the box first |
| `keep_ready` | `150` | How long Claude Code stays open after a request, in seconds |

With `safe_mode = off`, whatever Claude misunderstands is sent or deleted right away. Taking only `sending` out of `ask_before` is the gentler way to stop being asked about messages. Passwords and the programs you listed stay out of reach in any case.

With `pause_mouse = off` or `pause_keyboard = off`, Claude goes on while you use the PC, so your click or typing can get mixed up with its own. Escape still stops it.

## Drawing on the screen

Ask for a drawing, for something to be pointed out, or for an answer written on the screen. It appears line by line, on top of your windows, and clicks go through it. Then change it in your own words: bigger, to the left, a blue door, without the windows.

To remove a drawing, move the mouse over it and click the X in its corner, or say "clear the screen".

## What Claude sees

When you ask for something, Kitesurf sends Claude the names of the buttons, fields and texts in the window in front, and the titles of your open windows. It sends a picture of the window when that list isn't enough: when Claude asks for one, or when the app says too little about itself, as games and drawing apps do. A picture shows everything you can see in that window. Your drawings are left out of the pictures, and sent as a short list of what's in them. Nothing is sent while no request is running, and Kitesurf keeps no history.

Password boxes are never read or typed in. Password managers, and the programs you list, are never read or used.

## What it can't promise

The checks before risky actions, while safe mode is on, go by the names of buttons, in English and Portuguese, and by Claude itself pointing them out. A button with an unusual name, or one with only a picture on it, can slip through. Keep an eye on it for things that matter.

## How it works

1. `src/win/reader.rs` lists the controls of the window in front, the way screen readers do. That's a few hundred words instead of a picture.
2. `src/brain.rs` sends the list to Claude Code, which runs unchanged and hidden, with its own tools turned off.
3. Claude answers in short lines such as `click 12 "Save"` (`src/action.rs`). Each runs as soon as its line is complete, after the name has been checked against the list and `src/risk.rs` has checked that it's safe.
4. `src/watch.rs` keeps an eye on the screen in between, on your PC and without Claude. It compares small pictures to know when a window has finished changing, and looks at the place of a click right before clicking there. If that looks different from the picture Claude saw, Kitesurf doesn't click and shows Claude the new screen.
5. `src/ink.rs` keeps the drawing as named parts, such as `house.door`. To change it, Claude only writes something like `scale house 1.25`, and your PC works out the rest, so nothing else about the drawing changes. If a solid part Claude just drew touches nothing else of its drawing, such as a door below its house, Kitesurf asks Claude about it once before calling it done. `src/win/paint.rs` paints it with what comes with Windows, and `src/win/overlay.rs` shows it in a see-through window only as large as the drawing.
6. `src/trail.rs` moves the mouse and paints the streak behind it, each part once when the mouse gets there, and Windows does the fading. Crossing the whole screen takes about 50 ms of processor time.
7. `src/runner.rs` repeats that until Claude says it's done.

Claude Code starts when the box opens and closes after two and a half minutes without use (`keep_ready`), because it takes much more memory: around 200 MB. Kitesurf itself takes about 2 MB of its own before the box is first opened, and 6 MB after some use (12 and 35 MB with what it shares with Windows), and no processor time while idle.

## Building

```
cargo build --release
cargo test
cargo test --test desktop --test drawing -- --ignored
```

The last one uses the screen, mouse and keyboard for a few seconds. `cargo run --example do -- <request>` runs one request from a terminal. `cargo run --release --example talk -- "go on my profile and change my nickname" "Kite"` tries requests that leave something open in a made-up chat app, without using your screen; what comes after a question is the answer to it.

## Measuring

`cargo run --release --example bench` tries nine made-up apps that exist only in memory and say nothing about their buttons, so everything depends on pictures. It uses your Claude plan, but not your screen. Three tries each with Haiku 5.5, on a PC with a Core i5-9400F:

| | Before watching | With watching |
| --- | --- | --- |
| Tasks done right | 20 of 27 | 26 of 27 |
| Typical time | 9.0 s | 4.2 s |
| Messages to Claude for each task | 6.1 | 2.7 |
| Pictures for each task | 2.9 | 3.1 |
| Wrong clicks | 10 | 1 |

The one that failed pressed a wrong button out of 40 tiny ones. Watching itself takes about 3% of one processor core, and only while a request is running; looking before a click takes about 16 ms. Claude only gets still pictures and needs about a second for each answer, so fast games are out of reach.

Kitesurf uses Sonnet 5.6 unless the settings file says otherwise. How the models compare, from a few later rounds of the same nine tasks (two with Haiku, four with Sonnet, two with Opus), so only a rough guide:

| | Haiku 5.5 | Sonnet 5.6 | Opus 5.6 |
| --- | --- | --- | --- |
| Tasks done right | 17 of 18 | 36 of 36 | 18 of 18 |
| Typical time | 5.4 to 8.2 s | 5.7 to 7.6 s | 7.1 to 8.7 s |
| Wrong clicks | 3 | 0 | 0 |
| Tokens for all nine tasks | 119,000 | 132,000 to 134,000 | 125,000 |
| The same at API prices | $0.01 | $0.12 to $0.14 | $0.26 |
| Drawings | basic | good | a little nicer, but often slower |

On a Claude plan nobody pays those prices, but they show roughly how much heavier one model is than another. Both `bench` and `draw` end with the tokens they used, as counted by Claude Code. `KITESURF_MODEL` picks another model for them.

`cargo run --release --example draw -- "make a little house" "make it a little bigger"` lets Claude draw on a made-up screen and saves how it looks after each request in `target/draw`. In one try of each on the same PC, the first line of a simple drawing came after 1 to 3.4 seconds (5.6 for a whole scene), and eight changes in a row to a house were all right, each done in 0.7 to 1.4 seconds. While something moves, it's painted about 60 times a second with 17 to 19% of one processor core; a drawing at rest takes no processor time worth measuring.

## License

GPL-3.0-or-later. Kitesurf is not made by or connected to Anthropic.
