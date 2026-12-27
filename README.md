# Notch

A small black notch at the top of every screen that keeps you on one task at a time, with Claude Code and your hackathons one click away. Windows 10 (2004) or later. One 0.9 MB program written in Rust. The Claude pages use the Claude Code that is already installed on the PC.

## Use

| Do this | To |
|---|---|
| Hover over the notch, or press **Alt + Space** | open it |
| Press **Alt + Space** again | close it |
| Press **Ctrl + Alt + Space** | take the notch off every screen, or bring it back |
| Type and press **Enter** | add a task |
| End with `20m`, `1h` or `1h30m` | give it a time that counts down |
| Paste a link with the task | get an OPEN button |
| Click the ring, or press **Ctrl + Enter** | finish the current task |
| Click a title | edit it (empty deletes it) |
| Hover a waiting task | start it (▶) or delete it (✕) |
| Drag a waiting task | change the order |
| Press **Esc**, or move the mouse away | close |
| Press **Tab** | go from tasks to Claude to hackathons |
| Click the gear, then **Size** | make it SMALL, MEDIUM, LARGE or XL, on every screen at once |
| Click the gear, then **Border** | show or hide the line around the notch; it has the chosen color |

Pausing, locking the PC or letting it sleep is a break: the clock stops.
The sizes are 100, 125, 150 and 200 % of what Windows' own scaling gives. On a small screen the notch gets no larger than fits above the taskbar.
Tasks live only on this PC, in `%LOCALAPPDATA%\Notch\state.json`, and are not sent anywhere.

### Claude

The star opens a chat with the installed Claude Code: the same agent, tools, settings and sign-in as in the terminal. It uses the subscription, never an `ANTHROPIC_API_KEY` that happens to be set.

- **Enter** sends, **Shift + Enter** starts a new line, the wheel or **Page Up / Page Down** scrolls.
- Hold **Space** to talk, wait for “Listening”, speak, and let go. The microphone and **Ctrl + Space** do the same without holding: press once to start and once to end. The words appear in the message box while you speak and wait there for Enter; Esc drops them.
- It is Claude Code's own voice dictation (`/voice`): a second, unmodified Claude Code runs in a hidden terminal, the notch holds its Space key and reads the words. It is started for one dictation and gone about two seconds after it. The microphone also goes off when the notch closes, the PC is locked, or nothing is said for a minute. Needs a folder that Claude Code already trusts. Speech goes to Anthropic to be written down, as with `/voice`; the language is the one set in Claude Code (`language` in its settings), otherwise English. It reads that terminal's screen, so a future Claude Code that looks different may need a change in `voice.rs`.
- Urdu, English and emoji can be mixed. Urdu lines run from right to left. Emoji are drawn in the notch's one color.
- When Claude wants to do something that needs leave, the whole request is shown with ALLOW and DENY. Typing an answer instead tells it what to do differently. If it asks several things at once, they come one after the other.
- STOP ends what Claude is doing: the answer, the command that is running, and anything it left running in the background. Words that Claude has not read yet go back into the message box.
- The notch can be closed meanwhile. It says "Claude answered" or "Claude needs your OK".
- Settings has the model, effort, permission (ask first, edits OK, auto, plan), folder and account. Changes count from the next message.
- Claude stays loaded between messages and is closed after one quiet minute, or 15 seconds after you leave the chat. If it still runs something in the background, it gets an hour. The chat goes on after that. Quitting Notch starts a new one; the old one is still in `claude --resume`.
- No Claude goes on unseen. When Notch ends, even by a crash, so does a Claude that is working, with all it runs. A window it opened for you, such as a browser, stays. Its empty folders and the output of its background commands are removed from Temp when the chat is over.

### Hackathons

The flag opens the list. Type a name and paste its link: it is saved at once, and then Claude Haiku reads the page for dates, prize, team size and theme. Your name for it stays. If a site turns programs away, open the page, copy all of it, and press USE COPIED. Everything the reading needs, sometimes a hidden browser for a few seconds, is closed and deleted after it.
The list is `%USERPROFILE%\.hackclock\hackathons.json`, shared with Boba and the hack-clock mod for Claude Code, which also does the reading.

## Build

Needs Rust (the `x86_64-pc-windows-gnu` toolchain) and MinGW. Nothing is downloaded.

    .\install.ps1                 build, install, start, and remove the build files
    .\install.ps1 -Uninstall      remove (tasks are kept)
    .\pip\build.ps1               make the package for `pip install winnotch`, in pip\dist
    cd rust; cargo test           rules: parsing, clock, queue, saving

`Notch.exe --data <folder>` runs a separate copy with its own tasks and hackathons.
Should Notch ever crash, it writes why to `error.log` next to the tasks, and Windows starts it again if it had been running for a minute.
In a debug build, `NOTCH_SCALE=1.5` tries out another screen scaling, `NOTCH_CLAUDE=<program>` a stand-in for Claude Code, and message 0x8100 to the hidden `NotchHost` window puts a pretended mouse at the point given with it.
`NOTCH_PICTURES=<folder> cargo test pictures -- --ignored` paints every page at every size into files, as raw pixels.

## Layout

- `rust/src/parse.rs`, `model.rs`, `store.rs`: typed lines, tasks and clock, saving. No UI.
- `rust/src/app.rs`: what there is one of (clock, shortcut, saving, screens, tray icon).
- `rust/src/notch.rs`: one notch on one screen: rows, pages, animation.
- `rust/src/pages.rs`: the Claude and hackathons pages, and the Claude settings.
- `rust/src/claude.rs`: runs Claude Code and keeps the conversation.
- `rust/src/voice.rs`: the hidden terminal for voice dictation.
- `rust/src/hacks.rs`: the hackathons file, deadlines and page reading.
- `rust/src/json.rs`: reading and writing JSON.
- `rust/src/gfx.rs`: drawing, with the pixel font, icons and ring.
- `rust/src/access.rs`: names the buttons for screen readers, only when one asks.
- `rust/src/sys.rs`: the Windows functions used.
- `rust/src/main.rs`: start-up, messages and the main loop, which sleeps whenever nothing moves.

- `pip/`: the package on PyPI, which brings the finished program and a `notch` command.

`src/`, `tests/` and `install-dotnet.ps1` are the first version, in C#/.NET. It reads and writes the same tasks file.
