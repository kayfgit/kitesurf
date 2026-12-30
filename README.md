<img src="docs/icon.svg" width="72" alt="">

# Kitesurf

Type what you want done, and Claude does it on your Windows PC.

**TL;DR**

- Press **Alt+W**, type something like "open Notepad and write a shopping list", and press Enter.
- It works in the apps you already have, by clicking and typing like you would.
- **Escape stops it** at once, and it pauses whenever you touch the mouse or keyboard. It asks before it sends, buys or deletes something.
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

Right-click the icon by the clock for the settings file, starting with Windows, and closing Kitesurf. In the settings file you can change the shortcut, choose a smarter model, and list programs Claude may never see.

## What Claude sees

When you ask for something, Kitesurf sends Claude the names of the buttons, fields and texts in the window in front, and the titles of your open windows. It sends a picture of the window only when that list isn't enough. Nothing is sent while no request is running, and Kitesurf keeps no history.

Password boxes are never read or typed in. Password managers, and the programs you list, are never read or used.

## What it can't promise

The checks before risky actions go by the names of buttons, in English and Portuguese, and by Claude itself pointing them out. A button with an unusual name, or one with only a picture on it, can slip through. Keep an eye on it for things that matter.

## How it works

1. `src/win/reader.rs` lists the controls of the window in front, the way screen readers do. That's a few hundred words instead of a picture.
2. `src/brain.rs` sends the list to Claude Code, which runs unchanged and hidden, with its own tools turned off.
3. Claude answers in short lines such as `click 12 "Save"` (`src/action.rs`). Each runs as soon as its line is complete, after the name has been checked against the list and `src/risk.rs` has checked that it's safe.
4. `src/runner.rs` repeats that until Claude says it's done.

Claude Code starts when the box opens and closes after two and a half minutes without use, because it takes much more memory: around 200 MB. Kitesurf itself takes about 2 MB of its own before the box is first opened, and 6 MB after some use (12 and 35 MB with what it shares with Windows), and no processor time while idle.

## Building

```
cargo build --release
cargo test
cargo test --test desktop -- --ignored
```

The last one uses the mouse and keyboard for a few seconds. `cargo run --example do -- <request>` runs one request from a terminal.

## License

GPL-3.0-or-later. Kitesurf is not made by or connected to Anthropic.
