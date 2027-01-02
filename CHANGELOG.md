# Changelog

## 0.3.0 (2027-01-02)

**TL;DR**

- It works more like a person would: it puts windows side by side, looks at the whole screen, looks things up, and keeps a real photo next to its work.
- It can run a command and read the result, such as to rename 200 files at once. It always asks you first.
- It's faster, because it plans several steps ahead instead of looking again after each one.
- Its own cursor is on for new users, so you can keep using your mouse meanwhile.
- Clicks and keys now work in games, and Kitesurf no longer makes Paint freeze.
- New users are asked before it deletes, pays, installs or runs a command, but not before it sends or posts. If you update, your settings stay as they are.

### New

- Claude can arrange your windows: side by side, in a corner, maximized, minimized, or anywhere with any size
- It can look at the whole screen, to compare windows. What's off limits is black, and `see_screen` turns this off
- On that picture it can also use the desktop and the taskbar, and drag from one window into another
- It can put real pictures on the screen: cut out of what it sees, from a file, or copied. You can drag, resize and delete them like drawings
- Claude can run a command and read what it says, such as to find a file or rename many at once. You see the command and what it does first, and say yes or no each time, also without safe mode. `run_commands` turns this off, and `command_time` is how long one may take
- Kitesurf's own cursor is on at first, so you can keep using your mouse and keyboard in another window while it works. Games, dragging and some apps still need yours for a moment. It hasn't been tried with a second monitor yet. `own_mouse` turns it off. If you already have a settings file, yours stays as it is
- For larger requests it looks things up, puts windows side by side and compares its work before it's done. `go_further` turns this off

### Faster

- Claude can plan past a new window. It names a button that isn't there yet, and Kitesurf presses it as soon as it comes up, instead of asking Claude again after each window. If there's no such button, or more than one, nothing is pressed and Claude looks again. "Plan ahead" on the General page sets how long Kitesurf waits for it, or turns this off
- Claude can wait for a text, such as "Results", and goes on as soon as the window says it
- When Claude's last action changed nothing on the screen, waiting for more ends after 3 seconds instead of up to 60, and Claude is told why. "Cut waits short" on the General page changes that or turns it off
- Claude can open a page of the Windows settings directly, such as the one for the display, instead of going there page by page
- Opening an app that's already open no longer takes up to 6 seconds, and Kitesurf goes on in its window. Before, it could go on looking at another one

### Safety

- Safe mode asks about less at first: deleting, money, commands, and changing accounts or installing. Sending and posting go through without a question, and where Claude isn't sure what you want, it talks to you instead. `ask_before` on the Safety page changes that. If you already have a settings file, yours stays as it is
- With safe mode on, it no longer asks about a drag only because Claude wasn't sure, such as for a shot in a game. Dropping something in the recycle bin or on a button such as Send still asks

### Fixed

- Clicks and keys now work in games. They were shorter than a game can notice, and some games only got a message they ignore
- On a screen that always moves, one click held back for nothing is enough, and looking at a slow game takes a second less
- Text typed right after clicking a field no longer gets lost in some apps
- With its own cursor, a choice from a dropdown in a slow web page no longer gets lost
- Claude can do many steps in one answer again when it picks things by name in between, such as a color for each shape
- Kitesurf no longer freezes along with an app that stops responding, and tells Claude about it
- A request can take up to 150 looks at the screen instead of 40. `most_looks` changes that
- Looking at Paint's color window made Paint freeze for good. Other apps built with the same Microsoft controls could freeze too
- Claude can open an app by the name of its program, such as mspaint
- Clicks and drags were sometimes held back although nothing had changed: a picture of the screen can come out with black rows across it. Kitesurf notices that now and takes it again, so Claude doesn't get such pictures either
- After pointing at a place, Kitesurf goes on from there even if that changed how it looks, such as a game that draws a line to the mouse
- It looks again before it holds a click or drag back, so a flicker on the screen no longer gets in the way

### Games and apps

- Claude works out for itself how a game or an app is controlled, instead of being told how some of them work. It was told to always pull a cue straight down, which is right in one game and did nothing in another
- What Claude is told about drawing is shorter too: no more rules about houses, doors and animals

## 0.2.0 (2026-12-31)

**TL;DR**

- Kitesurf can play along: it aims, shoots, walks and holds keys in games, and sees what happened on the screen while Claude was thinking.
- It remembers. Claude still knows your last requests after a break, and writes down how your apps and games work. You can read it, delete it or turn it off.
- Type `/` into the box for your past requests, its notes and the settings.
- New to try, and off by default: a cursor of its own, so that you can keep using your mouse meanwhile.

### Games and apps

- Claude can aim in games where the mouse turns the view, and hold a button meanwhile, such as to pull back a cue and shoot. Before, it could only go to places on the screen, which turned the aim every time. The mouse also isn't put back afterwards there
- Claude uses the mouse and keyboard more like a person: it holds keys down, such as to walk in a game while it looks around, points at something to open what only shows up under the mouse, clicks with the middle button, and clicks, drags and scrolls with Ctrl, Shift or Alt held. "Hold keys for up to" on the Mouse page limits how long it may hold something, or turns that off. It lets go at once when you press Escape, click or type, or when another window comes up
- Kitesurf keeps its eyes open. It watches the window all the time, also while Claude thinks, and shows Claude a small film of what happened in between, such as where a ball went. That takes the place of a large picture, so it costs no more of your plan. "Keep watching" on the General page sets how many pictures the film has, or turns it off
- Claude no longer waits until its time is up in games and other windows where something always moves. It's woken up as soon as what was moving has stopped, or something new stays on the screen
- Tiny things count too, such as balls on a table seen from above, so Claude isn't woken up while they still roll
- "Walk until something is in the way" works: a held key is let go when nothing moves anymore
- Knows the keys of the number pad, and those for the volume and for music and videos

### Memory

- Kitesurf learns how your apps and games work. Claude writes down what it found out, such as how far to pull for a strong shot, and gets its notes the next time you're in that app. `/notes` in the box opens them, so that you can read, change or delete them. "Learn how apps work" on the Memory page turns this off
- Remembers your last 5 requests for a day, with how each one ended and what was there before a change. They're in a small file on your PC, which is only read when Claude starts, so it takes no memory while Kitesurf waits
- A new Memory page in the settings: on or off, how many requests, and for how long. Turning it off deletes the file right away
- "Forget what I asked you" clears it
- A question from Claude can still be answered after closing Kitesurf
- Requests that seem to hold a password, a code, a key or a card number aren't written into it
- Uninstalling deletes the requests and the notes too
- `/history` in the box shows your past requests, newest first, with what Kitesurf said and did. It's also in the menu of the icon by the clock. It's read from the logs only when you open it, so it takes nothing while Kitesurf waits

### Your own mouse, and more than one monitor

- An experiment, off by default: Kitesurf can work with a cursor of its own, so you can use your mouse and keyboard in another window meanwhile. Games, dragging and some apps still need your mouse. It's "Its own cursor" on the Mouse page of the settings
- Kitesurf's own cursor stays on the screen when it's done. Closing the box with the shortcut hides it, and opening the box brings it back. "Keep it on the screen" on the Mouse page turns that off
- With its own cursor, Kitesurf scrolls what that cursor is over, and no longer always the middle of the window
- With more than one monitor, Kitesurf knows what's on which, and can open something on a certain one or move a window there. "Open apps on the other monitor", also on the Mouse page and off by default, does that with everything it opens

### The box, drawings and looks

- Larger and brighter text in the box, the settings and the history. "Text size" on the General page makes it larger or smaller still
- The box still shows its last message when you close and open it again, for 30 minutes or until Kitesurf restarts. "Keep the last message" on the Box page makes that longer, shorter, or turns it off
- The menu of the icon by the clock is black, with round corners, like the rest of Kitesurf
- The strong streak behind the mouse is gone. The cursor now turns into a small ball with a short tail on its way, and back into a cursor when it gets there. Its size, tail and color are on the Mouse page. They replace the settings of the streak, whose lines in the settings file become notes
- Drawings can be changed by hand: drag one to move it, pull at its frame to resize or turn it, and right-click it to copy, flip, delete or undo. A double click takes only one part of it, such as the door of a house. Claude knows what you changed. "Change drawings by hand" on the General page turns this off, and clicks go through drawings again
- The X of a drawing only shows while the mouse is on the drawing itself, no longer anywhere near it
- `/settings` in the box opens the settings. A `/` lists everything you can type there, and the first letter is enough

## 0.1.0 (2026-12-30)

**TL;DR**

- The first version: press Alt+W, type what you want, and Claude does it in your apps.
- Escape stops it, and it asks before sending, buying or deleting.

### Features

- An installer, in black like the app. It needs no administrator rights, keeps your settings when you update, and cleans up after itself when you uninstall
- A clean black box with the kite on it, which opens with a shortcut and shows what's happening
- Says what it's doing in calm words that stay long enough to read, and in longer tasks also why. Showing every single step is a setting
- The box can be dragged anywhere and stays there
- The box can have any color, border, roundness, height and transparency. The text turns black by itself on a light box
- Changes itself when asked: "make your box white", "move it up a little", "use Opus 5.6", "change your shortcut to Alt+C". Whatever would make it ask or pause less always needs a yes first
- Drags with the mouse: selects part of the screen for a screenshot, moves cards and files, and uses sliders. Dropping something in the recycle bin asks first
- Before a command runs, says in plain words what it does and shows it, cut to one line until you click it. Before a message is sent, shows the message
- Keeps logs of every request on your PC, with the pictures Claude got, so that problems are easy to find. They can be turned off, and the oldest are deleted by themselves
- Reads the window in front as a list of its controls, with a picture only when that isn't enough
- Clicks, types, scrolls, presses shortcuts, opens apps and web addresses, and switches windows
- Uses the Claude plan you have, through Claude Code
- Pauses while you use the mouse or keyboard; you can choose which of them, and for how long
- Never reads or types passwords, and stays out of password managers and the programs you list
- An icon by the clock, with the settings and starting with Windows
- Checks every click by name as well as number, so a mixed-up number doesn't press the wrong thing
- Works in apps that don't say what's in their windows, such as games, drawing apps and many others: Claude gets a picture of them every time, without having to ask
- Watches the screen while it works. If the place it was about to click has changed, it looks again before clicking; if something is moving, Claude gets two pictures to see where to; and it can wait until something new comes up
- Draws and writes on the screen, over everything: drawings, circles and arrows at buttons, and short answers. Drawings can be changed in plain words, such as "make it a little bigger", and everything else about them stays the same
- Leaves minimized windows alone when you start from the desktop, and keeps the box open while your mouse is on it
- Shows where the mouse goes: it glides to its place and leaves a soft streak that fades
- Safe mode can be turned off, or limited to what you want to be asked about, such as deleting but not sending
- The box can be wider, larger or smaller, and drawings can be drawn faster, slower or all at once
- A settings window for all of it, where a new shortcut is set by pressing it and works right away. The settings file is still there; new settings are added to it after an update
- Asks when a request isn't clear, lets you type the answer right away, and still knows its question if you take a while
- Puts text into Windows 11's Notepad in one piece, because it garbles fast typing
- The benchmark and the drawing try-out show how many tokens they used and what that would cost with an API key
- The shortcuts that record the screen, such as Win+Shift+R, no longer ask as if they ran commands
- A command typed into the Run box no longer runs without a yes. Until now it only asked before opening the Run box, when there was no command to see yet
- The box stays out of screenshots that Claude takes with Windows' own shortcuts
