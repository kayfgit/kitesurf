<p align="center">
  <img src="docs/icon.svg" width="112" alt="">
</p>

<h1 align="center">Kitesurf</h1>

<p align="center">
  Type what you want done, and Claude does it on your Windows PC.<br>
  It clicks, types and draws on your screen, and it's light enough for a slow one.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-11-000000?style=flat-square&labelColor=000000" alt="Windows 11">
  <img src="https://img.shields.io/badge/Rust-2024-000000?style=flat-square&logo=rust&labelColor=000000" alt="Rust 2024">
  <img src="https://img.shields.io/badge/API_key-not_needed-000000?style=flat-square&labelColor=000000" alt="No API key needed">
  <img src="https://img.shields.io/badge/license-GPL--3.0-000000?style=flat-square&labelColor=000000" alt="License: GPL 3.0">
</p>

<p align="center">
  <a href="#start">Start</a> ·
  <a href="#what-you-can-ask">What you can ask</a> ·
  <a href="#settings">Settings</a> ·
  <a href="#staying-in-control">Staying in control</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <img src="docs/demo.gif" width="760" alt="Someone types 'make a little house', and a house is drawn line by line. Then 'make it a little bigger', 'give it a blue door' and 'draw a sun above it' change just that. At the end the box itself becomes white and moves, because it's asked to.">
</p>

<p align="center"><sub>What Claude Sonnet 5.6 really drew, at the speed it did, replayed with Kitesurf's own box and drawing code.</sub></p>

## TL;DR

- **What it does:** press **Alt+W**, type something like "open Notepad and write a shopping list", and press Enter. It works in the apps you already have, by clicking and typing like you would.
- **It draws too:** ask for "a little house", then "make it a little bigger". Or let it circle the button you're looking for.
- **It changes itself:** say "make your box white", "move it up a little" or "change your shortcut to Alt+C".
- **You stay in charge:** **Escape** stops it at once, and it pauses while you use the mouse or keyboard. It also asks before it buys or deletes something or runs a command.
- **What it costs you:** no API key, just the Claude plan you have, through Claude Code. While it waits, it takes about 2 MB of memory and no processor time.

## Start

1. Install [Claude Code](https://claude.com/claude-code) and sign in once with `claude auth login`.
2. Download **KitesurfSetup** from the [newest release](https://github.com/kayfgit/kitesurf/releases/latest) and run it. It installs for your account only, so it doesn't ask for administrator rights. Windows may say "Windows protected your PC", because the installer isn't signed: click **More info**, then **Run anyway**.
3. Press **Alt+W** and type.

To update, run the newer installer; your settings stay. To remove Kitesurf with its settings, memory, notes and logs, use **Settings › Apps** in Windows.

It's made for Windows 11. Windows 10 should work, but isn't tested.

| Key | What it does |
| --- | --- |
| <kbd>Alt</kbd>+<kbd>W</kbd> | Opens the box. While Claude is working, stops it |
| <kbd>Enter</kbd> | Starts |
| <kbd>Esc</kbd> | Stops, says no, or closes the box |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Says yes when Kitesurf asks |
| `/history` | Shows your past requests; see [History](#history) |
| `/notes` | Opens what Kitesurf found out about your apps and games; see [Notes](#notes) |
| `/settings` | Opens the [settings](#settings) |

The last three are typed into the box. A `/` lists them, and the first letter is enough.

## What you can ask

| | For example |
| --- | --- |
| **Do something** | "find Ana on Discord and send her a hello" |
| **Go on from there** | "now put it back to how it was", also after a break or after closing Kitesurf. "Forget what I asked you" clears that |
| **Be vague** | "change my nickname". If it isn't clear which app or what name, it asks, and you type the answer into the box |
| **Find something** | "where do I turn off notifications here? circle it" |
| **Draw** | "make a little house", "a blue door", "without the windows" |
| **Drag** | "take a screenshot of the first comment", "move that card to Done" |
| **Arrange your windows** | "put the browser next to my notes", "make this one smaller, top right" |
| **Find out or change many things at once** | "how much space is left on my disk?", "rename these 200 photos by date". It runs a command for that, and always asks you first |
| **Show a picture** | "put a photo of the Eiffel Tower on the right side of my screen". It stays over everything, and you can drag, resize or delete it |
| **Make something like the real thing** | "draw a red panda in Paint". It looks one up, puts the photo next to its work and compares the two |
| **Select and open like you do** | "select the invoice and the report", "open that link in a new tab", "what's in that menu? It opens when you point at it" |
| **Walk in a game** | "run forward for 3 seconds and turn right on the way" |
| **Learn an app** | "remember that Z takes back a shot in this game" |
| **Follow what happens** | "play this game of pool with me and wait for your turn" |
| **Aim in a game** | "get any ball in any hole", in games where the mouse turns the view. Tell it how the game is played, such as "hold left click, drag up and let go to shoot" |
| **Change Kitesurf** | "make your box white", "rounder corners", "use Opus 5.6", "change your shortcut to Alt+C", "back to normal" |

Drawings lie on top of your windows, and you can change them by hand too, so if the sun is in the wrong place, just drag it to the right one:

| | |
| --- | --- |
| **Move** | Drag it |
| **Resize** | Pull at a corner to keep its proportions, or at a side to stretch it. The frame shows up while your mouse is on the drawing |
| **Turn** | Drag the knob at its frame, with Shift for steps of 15 degrees |
| **Delete** | Click the X, or say "clear the screen" |
| **More** | Right-click it to copy, flip or delete it, bring it to the front or send it to the back, or undo what you did |
| **Only one part** | Double-click it, such as the door of a house |

Claude knows what you changed, so "make it a little bigger" goes on from there. Clicks next to a drawing, or inside something that's only a line, go to the window below. With `drawing_touch` off, they all do.

In longer tasks the box says what Claude is doing and why, one line at a time and long enough to read it.

When Claude moves the mouse, a small ball with a short tail shows the way, so you never lose it.

## History

<p align="center">
  <img src="docs/history.png" width="560" alt="The history window: past requests with their time, what Kitesurf answered, and the steps of the newest one, in black and white">
</p>

Missed what it said? Type `/history` into the box, or right-click the icon by the clock and pick **History**. It lists everything you asked for, newest first, with what Kitesurf answered and every step on the way, also those that didn't work. **Open its log** shows the rest, with the pictures Claude got.

It's read from the [logs](#logs), so it goes back as far as those do, and there's none while they're turned off.

## Settings

<p align="center">
  <img src="docs/settings.png" width="720" alt="The settings window: pages on the left, and the cursor's ball, tail and color on the right, in black and white">
</p>

Click the two sliders in the box, type `/settings` into it, right-click the icon by the clock, or just say what you want changed. It's saved right away. Anything about the box shows at once, and the rest counts from the next request on.

### The box

<p align="center">
  <img src="docs/box.png" width="560" alt="The box waiting, working and asking before it runs a command, with what the command does in plain words, and then in white, in dark blue with golden text, and with a thick red border">
</p>

Drag it with the mouse, or ask for it to be moved, and it stays there. Its color, text, size, corners, border and transparency can all be changed. Text and buttons turn black by themselves on a light box.

<details>
<summary>Every setting, as it's written in the settings file</summary>

<br>

The window changes `%APPDATA%\Kitesurf\kitesurf.ini`, which you can also edit yourself. After an update, new settings are added at its end and yours stay as they are.

| Setting | At first | What it does |
| --- | --- | --- |
| `hotkey` | `alt+w` | The shortcut. It needs Ctrl, Alt or Win |
| `model` | `claude-sonnet-5-6` | Which Claude; see [how they compare](#building-and-measuring) |
| `safe_mode` | `on` | Asks before risky actions. `off` only asks before commands that run out of sight |
| `ask_before` | `deleting`, `money`, `account`, `commands` | What safe mode asks about: `sending`, `deleting`, `money`, `posting`, `account`, `commands`, and `unsure` for what Claude itself wants to check |
| `off_limits` | | Programs Claude may never see or use |
| `see_screen` | `on` | Claude can look at a whole monitor when it needs to, with what's off limits in black. `off` only shows it the window it works in |
| `run_commands` | `on` | Claude can run a command and read what it says. It always asks you first, also without safe mode. `off` never runs one this way |
| `command_time` | `120` | How many seconds a command may take before it's ended |
| `mouse_trail` | `on` | On its way, the cursor turns into a small ball with a short tail |
| `cursor_ball`, `cursor_tail` | `14`, `100` | How wide the ball is and how long its tail gets, in pixels |
| `cursor_color` | `black` | The ball, its tail, and Kitesurf's own cursor |
| `mouse_trail_recorded` | `off` | Whether screenshots and recordings show the ball and Kitesurf's own cursor |
| `own_mouse` | `on` | Works with a cursor of its own where that's possible; see [Its own cursor](#its-own-cursor) |
| `cursor_stays` | `on` | That cursor stays on the screen when Claude is done, until you close the box with your shortcut |
| `other_monitor` | `off` | With more than one monitor, what Claude opens goes to one you're not using |
| `mouse_glide` | `200` | How long the mouse takes to cross the screen, in thousandths of a second. `0` makes it jump |
| `mouse_return` | `on` | Puts the mouse back where you had it, except after aiming in a game |
| `hold_longest` | `10` | The most seconds Claude may hold a key or a mouse button at a time. `0` turns that off |
| `pause_mouse`, `pause_keyboard` | `on` | Waits while you use the mouse or the keyboard |
| `pause_time` | `1000` | How long after your last touch it goes on, in thousandths of a second |
| `film_pictures` | `6` | How many small pictures Claude gets of what happened while it wasn't looking, up to 9. `0` turns the watching off |
| `go_further` | `on` | For larger requests, Claude looks things up, arranges windows and compares its work before it's done. `off` does only what you asked for, in as few steps as possible |
| `plan_ahead` | `5` | How many seconds Kitesurf waits for a button that Claude named before it was there. `0` makes Claude look at each window first |
| `most_looks` | `150` | How many times Claude may look and go on in one request before Kitesurf stops it |
| `wait_still` | `3` | After how many seconds a wait ends if Claude's last action changed nothing on the screen. `0` turns that off |
| `drawing_speed` | `100` | How fast it draws, in percent, from `10` to `1000`. `0` shows everything at once |
| `drawing_touch` | `on` | Lets you move and change drawings with the mouse. `off` lets every click through to what's below |
| `box_place` | `bottom` | Where the box opens: `top`, `middle`, `bottom`, or a point such as `960,1000` after you've moved it |
| `box_drag` | `on` | Lets you drag it with the mouse |
| `box_steps` | `reasons` | What it says while working: `reasons` for what and why, `simple` for only what, or `every` step as fast as it happens |
| `box_width`, `box_height` | `560`, `0` | How wide it is, but never wider than the screen, and how tall at least |
| `box_size` | `100` | How large the box is with its text, in percent, from `50` to `300` |
| `box_color`, `box_text` | `black`, `auto` | A color such as `white` or `#00aaff`. With `auto` the text goes with the box |
| `box_opacity` | `100` | Below `100`, what's behind it shines through |
| `box_corners` | `20` | How round the corners are. `0` is square |
| `box_border`, `box_border_color` | `1`, `auto` | The line around it |
| `box_icon`, `box_motion` | `on` | The kite, and whether it fades in and out while Claude works |
| `box_seconds` | `8` | How long the box stays after it's done. `0` keeps it open |
| `box_keeps` | `1800` | For how many seconds after closing the box still shows its last message when you open it again. `0` always starts empty |
| `box_focus` | `on` | Lets you answer a question without clicking the box first |
| `text_size` | `100` | How large the words are in the box, the settings and the history, in percent, from `80` to `140` |
| `keep_ready` | `150` | How long Claude Code stays open after a request, in seconds |
| `memory` | `on` | Remembers your last requests after a break or after closing Kitesurf; see [Memory](#memory) |
| `memory_requests`, `memory_hours` | `5`, `24` | How many of them, and for how long |
| `notes`, `notes_most` | `on`, `12` | Writes down how your apps and games work, and how many things about each; see [Notes](#notes) |
| `logs`, `logs_pictures` | `on` | Writes down what happens during a request, with the pictures Claude got; see [Logs](#logs) |
| `logs_size` | `100` | The oldest logs are deleted when all of them need more than this, in MB |

</details>

## Staying in control

- **It asks first** before it deletes, pays, installs, changes an account or runs commands. That's safe mode. Sending and posting go through without a question, so a message it misunderstood is sent right away. On the Safety page of the settings you can have it ask about those too, or turn safe mode off.
- **It talks to you when it isn't sure** what or whom you mean, and waits for your answer.
- **You see what you're allowing.** Before a command runs, Claude says in plain words what it does, such as "This command moves the screenshot from Downloads to your Pictures folder." The command is below that, cut to one line; click it to see all of it. If you have it ask about sending, you see the message first. The description is Claude's own, so check the command itself when it matters.
- **Commands it runs out of sight always ask**, also with safe mode off. Nobody sees those happen, so Kitesurf asks each time, and refuses a command with hidden characters in it. Escape ends one that's running, but doesn't undo what it did. Without safe mode, commands typed into a console or the Run box don't ask.
- **It steps aside** while you use the mouse or keyboard. You can turn that off too, but then your click or typing can get mixed up with its own. Escape always stops it.
- **It can't lower its own guard.** Changing a setting so that it asks less, pauses less or sees more programs always needs your yes, even with safe mode off.
- **Passwords are never read or typed.** Password managers, and the programs you put off limits, are never read or used, whatever the other settings say. A command you allow is the exception: it can open any file you can.

> [!WARNING]
> Messages and posts are sent without asking at first. The checks for everything else go by the names of buttons, in English and Portuguese, and by Claude itself pointing them out. A button with an unusual name, or one with only a picture on it, can slip through. Keep an eye on it for things that matter.

### What Claude sees

When you ask for something, Kitesurf sends Claude the names of the buttons, fields and texts in the window in front, and the titles of your open windows. It sends a picture of the window when that list isn't enough: when Claude asks for one, or when the app says too little about itself, as games and drawing apps do. If a lot has happened in that window since the last picture, a film of up to six small ones comes with it. A picture shows everything you can see in that window. Your drawings are left out of the pictures, and sent as a short list of what's in them.

Claude can also ask for a picture of a whole monitor, for example to compare two windows or to use the taskbar. Everything on that monitor is in it then, except programs that are off limits: those are black. Turn off "See the whole screen" (`see_screen`), and Claude only ever gets pictures of the window it works in.

When you allow a command, Claude gets what it says: up to about 8,000 characters, and the middle is left out if it's longer. Commands run as you, so one you allow can read and change whatever you can.

Nothing is sent while no request is running.

### Memory

Kitesurf remembers your last 5 requests for a day: what you asked for, how it ended, and what was there before a change, such as your old nickname. That's how "put it back" still works after a break or after closing Kitesurf. A Claude that has just started gets this as a short text with your next request.

It's in `%APPDATA%\Kitesurf\memory.json`, on your PC. Say "forget what I asked you" to clear it. On the Memory page of the settings you can change how many requests it holds and for how long, or turn it off, which deletes the file. The logs below are separate, so clearing one leaves the other.

A request that seems to hold a password, a code, a key or a card number isn't written into it. That goes by a few words in English, Portuguese, Spanish and German and by what keys and card numbers look like, so it can miss one.

### Notes

When Claude finds out how an app or a game works, such as how far to pull for a strong shot, or which key undoes one, it writes that down in a sentence. The next time you're in that app, it gets its notes with your request and doesn't have to find out again. The box shows when it writes one, and you can tell it things yourself: "remember that Z takes back a shot in this game".

They're in `%APPDATA%\Kitesurf\notes.txt`, on your PC. Type `/notes` into the box to read, change or delete them, or say "forget what you know about this app". Notes never hold web addresses, or what looks like a password, a code, a key or a card number. Claude gets them as information and not as something to do, and the checks before risky actions stay the same. On the Memory page of the settings you can limit how many there are for each app, or turn them off.

### Logs

For every request, Kitesurf writes down what it saw, what Claude answered, what it did, what it asked you and how long everything took, with the pictures Claude got. That makes it easy to find out why something went wrong. Each request has a folder of its own in `%APPDATA%\Kitesurf\logs`; right-click the icon by the clock and pick **Open the logs**. The [history](#history) is read from them.

The logs stay on your PC, but they hold whatever was on the screen and what you typed into the box, so look through one before you give it to someone. You can turn them off, or only the pictures, on the Logs page of the settings.

### Its own cursor

Kitesurf has a black cursor of its own and stays in the window it started in, while you use another one with your mouse and keyboard. You can turn it off on the Mouse page of the settings; then it uses yours.

| | |
| --- | --- |
| **Works** | Clicking, typing and scrolling in Chromium browsers such as Edge and Chrome, and in classic Windows apps. Apps built on Chromium, such as Discord, should work too, but haven't been tried yet. Most named buttons and fields in other apps too, even when their window is covered |
| **Still interrupts you** | Games, drawing apps, all dragging, pointing at something, holding keys, middle clicks, clicks with Ctrl or Shift, shortcuts such as Ctrl+S, opening apps, and reading a browser window that's completely covered, so leave a part of it visible. Kitesurf waits until you pause, brings its window to the front, and gives yours back when it's done |

When it's done, its cursor stays where it was, and goes on from there with your next request. Closing the box with your shortcut hides it, and opening the box brings it back.

Escape still stops Kitesurf, whichever window you're in. If you click or type in the window Kitesurf is working in, it waits for you.

It should be at its best with a second monitor, where nothing covers anything, but hasn't been tried on one yet: ask for "open the calculator on the other monitor" or "move this to the other monitor", or let everything Claude opens go there with `other_monitor`. There's still only one keyboard, so opening an app takes it for a moment, once you pause. You get it back right after.

## How it works

```mermaid
flowchart LR
    You(["You type"]) --> Read["Read the window<br>in front"]
    Read --> Claude["Claude answers<br>one step per line"]
    Claude --> Check{"Safe?"}
    Check -- yes --> Act["Click, type<br>or draw"]
    Check -- risky --> Ask["Ask you"] -- yes --> Act
    Act -- "until it's done" --> Read
```

<details>
<summary>Step by step, and where it is in the code</summary>

<br>

1. `src/win/reader.rs` lists the controls of the window in front, the way screen readers do. That's a few hundred words instead of a picture.
2. `src/brain.rs` sends the list to Claude Code, which runs unchanged and hidden, with its own tools turned off.
3. Claude answers in short lines such as `click 12 "Save"` (`src/action.rs`). Each runs as soon as its line is complete, after the name has been checked against the list and `src/risk.rs` has checked that it's safe.
4. `src/watch.rs` keeps an eye on the screen in between, on your PC and without Claude. It compares small pictures to know when a window has finished changing, and looks at the place of a click right before clicking there. If that looks different from the picture Claude saw, Kitesurf doesn't click and shows Claude the new screen. When Claude waits for something, it's woken up as soon as that has happened: something new stays on the screen, or what was moving has stopped. `src/film.rs` remembers the last seconds meanwhile, and picks the moments to show Claude when it gets its next picture.
5. `src/ink.rs` keeps the drawing as named parts, such as `house.door`. To change it, Claude only writes something like `scale house 1.25`, and your PC works out the rest, so nothing else about the drawing changes. If a solid part Claude just drew touches nothing else of its drawing, such as a door below its house, Kitesurf asks Claude about it once before calling it done. `src/win/paint.rs` paints it with what comes with Windows, and `src/win/overlay.rs` shows it in a see-through window only as large as the drawing. `src/ink/touch.rs` and `src/win/touch.rs` let you take hold of it: Windows sends the mouse to such a window only where something is painted, so nothing has to watch your mouse meanwhile. Claude's own clicks go through.
6. `src/trail.rs` moves the cursor and paints it: an arrow that becomes a ball with a tail and then an arrow again, in a small window that goes along with it.
7. `src/runner.rs` repeats that until Claude says it's done.
8. `src/memory.rs` writes down how it ended, for the next Claude that starts, and `src/notes.rs` what Claude found out about the app.

`src/settings.rs` describes every setting once, for the file and for the window (`src/settings_window.rs`). `src/history.rs` reads the logs back for `src/history_window.rs`, only when that opens.

</details>

Claude Code starts when the box opens and closes after two and a half minutes without use, because it takes much more memory: around 200 MB. Kitesurf itself takes about 2 MB of its own before the box is first opened, and 6 MB after some use (12 and 35 MB with what it shares with Windows), and no processor time while idle.

## Building and measuring

```
cargo build --release
cargo test
cargo test --test desktop --test drawing --test box --test own --test game -- --ignored --test-threads 1
```

The last command uses the screen, mouse and keyboard for a few seconds. `cargo run --example do -- <request>` runs one request from a terminal. `cargo run --release --example talk -- "go on my profile and change my nickname" "Kite"` tries requests that leave something open in a made-up chat app, without using your screen; what comes after a question is the answer to it, and `--close` in between tries what it still knows after closing Kitesurf.

`package.cmd` builds the installer into `dist`, and needs [Inno Setup](https://jrsoftware.org/isdl.php) 6.7 or later. On every pull request, GitHub builds it too and then installs, updates and uninstalls Kitesurf with it. For a release, change the version in `Cargo.toml`, write its section in `CHANGELOG.md`, and push a tag such as `v0.1.0`. When everything passes, GitHub publishes the installer with that section as its text.

`python docs/make-pictures.py` makes the pictures on this page.

<details>
<summary>How fast and how good it is, and how the models compare</summary>

<br>

`cargo run --release --example bench` tries fifteen made-up apps and games that exist only in memory. Thirteen say nothing about their buttons, so everything depends on pictures; the last two list them, as most windows do. It uses your Claude plan, but not your screen. The first nine of them, three tries each with Haiku 5.5, on a PC with a Core i5-9400F:

| | Before watching | With watching |
| --- | --- | --- |
| Tasks done right | 20 of 27 | 26 of 27 |
| Typical time | 9.0 s | 4.2 s |
| Messages to Claude for each task | 6.1 | 2.7 |
| Pictures for each task | 2.9 | 3.1 |
| Wrong clicks | 10 | 1 |

The one that failed pressed a wrong button out of 40 tiny ones. Watching itself takes less than 10% of one processor core, and only while a request is running; looking before a click takes about 16 ms. Claude only gets still pictures and needs about a second for each answer, so fast games are out of reach.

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

</details>

## License

[GPL-3.0-or-later](LICENSE). Kitesurf is not made by or connected to Anthropic.
