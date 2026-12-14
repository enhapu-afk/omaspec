Omaspec for Windows 11 (portable)
=================================

Omaspec ships as a self-contained native Windows app (`omaspec.exe`) together
with a tiny CLI companion (`omaspec.com`):
- No administrator rights required.
- No Java, Node.js, browser, or internet access required.
- Settings, window positions, and recent sessions are stored in
  `%LOCALAPPDATA%\omaspec`.

Quick start
-----------
1. Extract this ZIP into any folder you own, for example:
   `%USERPROFILE%\Apps\Omaspec`
2. Double-click `omaspec.exe` to open the editor (no terminal window opens).
   Opening another `.puml` or `.mmd` file while Omaspec is running opens it as
   a tab in the existing window and brings it to the front.
3. Run CLI commands from Windows Terminal / PowerShell / cmd.exe:
   `.\omaspec --version`
   `.\omaspec render diagram.puml -o diagram.svg`
   `.\omaspec lint diagram.puml`
   `.\omaspec play diagram.puml -o diagram.gif`
   (Windows automatically resolves `omaspec` to `omaspec.com` in terminals for
   live stdout/stderr output and exit codes, while `omaspec.exe` stays a pure
   GUI binary.)

Optional: user-level install (Start Menu, PATH & file associations)
-------------------------------------------------------------------
Right-click -> "Run with PowerShell" or run in Windows Terminal (no admin
rights needed):
  powershell -ExecutionPolicy Bypass -File .\install-windows.ps1

This installs Omaspec into `%LOCALAPPDATA%\Programs\Omaspec`, adds it to your
user PATH, creates a Start Menu entry, and associates `.puml`, `.plantuml`,
`.wsd`, `.mmd`, and `.mermaid` files with Omaspec. Pass `-InPlace` to register
the current folder without copying, or run `uninstall-windows.ps1` to remove
everything cleanly.

Windows SmartScreen / corporate policies
----------------------------------------
Because `omaspec.exe` is not Authenticode-signed yet, Windows Defender
SmartScreen may show a "Windows protected your PC" prompt on first run
(choose "More info" -> "Run anyway"). You can verify the archive against
its `.sha256` file from the GitHub release page first:
  Get-FileHash .\omaspec-*-x86_64-windows.zip -Algorithm SHA256

Themes & fonts on Windows 11
----------------------------
Omaspec follows Windows 11 Light/Dark mode automatically (Tokyo Night Day /
Tokyo Night) and includes built-in themes selectable in Settings (`Ctrl+,`).
It uses Cascadia Mono if installed, falling back to Consolas.

Graphics backend
----------------
On Windows, Omaspec uses DirectX 12 by default (preferring tear-free Mailbox
presentation for smooth dual-window / multi-monitor rendering, and falling back
to the built-in CPU renderer if no DirectX 12 adapter is available) so Vulkan
and OpenGL drivers are never probed together. You can override this with
environment variables if needed:
  WGPU_BACKEND=vulkan      (or dx12, gl)
  ICED_PRESENT_MODE=vsync  (or mailbox, no_vsync)
  ICED_BACKEND=tiny-skia   (force CPU renderer)
