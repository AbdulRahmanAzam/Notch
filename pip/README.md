# Notch for Windows

A small black notch at the top of every screen that keeps you on one task at a time, with Claude Code one click away.
One 0.9 MB program written in Rust. Closed, it uses about 2 MB of memory and no measurable CPU.

    pip install winnotch
    notch

Windows 10 (2004) or later, 64-bit.

| Do this | To |
|---|---|
| Hover over the notch, or press **Alt + Space** | open it |
| Press **Ctrl + Alt + Space** | take it off every screen, or bring it back |
| Type and press **Enter** | add a task |
| End with `20m`, `1h` or `1h30m` | give it a time that counts down |
| Click the ring, or press **Ctrl + Enter** | finish the current task |
| Click the star | chat with Claude Code, or hold **Space** there to talk |
| Click the flag | keep hackathons and their links |
| Click the gear | change size, border, color, shortcut, model and more |

- The Claude page uses the Claude Code that is installed and signed in on your PC. Without it, everything else still works.
- Reading a hackathon's dates from its page needs an extra Claude Code mod that is not included. Names and links are saved without it.
- `notch` copies the program to `%LOCALAPPDATA%\Programs\Notch` and starts it. From then on it starts with Windows; the gear has a switch for that.
- Your tasks stay on your PC, in `%LOCALAPPDATA%\Notch`.

Update: `pip install -U winnotch`, then `notch`.
Remove: `notch --uninstall`, then `pip uninstall winnotch`. Your tasks are kept.
