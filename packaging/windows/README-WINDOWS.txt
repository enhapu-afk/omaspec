Omaspec for Windows 11 (portable)
=================================

Omaspec ships as a single self-contained binary (`omaspec.exe`):
- No installer, no administrator rights, no registry changes.
- No Java, Node.js, browser, or internet access required.
- Settings and recent sessions are stored in `%LOCALAPPDATA%\omaspec`.

Quick start
-----------
1. Extract this ZIP into any folder you own, for example:
   `%USERPROFILE%\Apps\Omaspec`
2. Double-click `omaspec.exe` to open the editor, or run it from Windows
   Terminal / PowerShell:
   `.\omaspec.exe diagram.puml`
   `.\omaspec.exe render diagram.puml -o diagram.svg`
   `.\omaspec.exe lint diagram.puml`
   `.\omaspec.exe play diagram.puml -o diagram.gif`

Optional: add to your user PATH (no admin rights needed)
--------------------------------------------------------
In PowerShell:
  $dir = "$env:USERPROFILE\Apps\Omaspec"
  $cur = [Environment]::GetEnvironmentVariable("Path", "User")
  if ($cur -notlike "*$dir*") {
    [Environment]::SetEnvironmentVariable("Path", "$cur;$dir", "User")
  }
Reopen Windows Terminal, then `omaspec` works from any folder.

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
Tokyo Night) and includes five built-in themes selectable in Settings
(Ctrl+,). It uses Cascadia Mono if installed, falling back to Consolas.

Graphics backend
----------------
On Windows, Omaspec uses DirectX 12 by default (falling back to the built-in
CPU renderer if no DirectX 12 adapter is available) so Vulkan and OpenGL
drivers are never probed together. You can override this with environment
variables if needed:
  WGPU_BACKEND=vulkan      (or dx12, gl)
  ICED_BACKEND=tiny-skia   (force CPU renderer)
