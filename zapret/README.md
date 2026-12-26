# Zapret binaries

This directory should contain the zapret-discord-youtube binaries and scripts from:
https://github.com/flowseal/zapret-discord-youtube

## Required files

- `bin/winws2.exe` - Main bypass executable
- `bin/WinDivert.dll` - WinDivert DLL
- `bin/WinDivert64.sys` - WinDivert driver
- `lua/` - Strategy scripts
- `list-general-user.txt` - User domain list
- `list-exclude-user.txt` - User exclude list
- `ipset-all.txt` - IP ranges
- `ipset-exclude-user.txt` - IP exclude list
- `utils/targets.txt` - Test targets

## How to populate

1. Download the latest release from:
   https://github.com/flowseal/zapret-discord-youtube/releases/latest

2. Extract the archive to this directory

3. Or clone the repository:
   ```bash
   git clone https://github.com/flowseal/zapret-discord-youtube.git temp
   cp -r temp/bin .
   cp -r temp/lua .
   cp temp/list-*.txt .
   cp temp/ipset-*.txt .
   cp -r temp/utils .
   rm -rf temp
   ```

## Note

These files are not committed to git (see `.gitignore`). They are copied to the output
directory by `build.rs` during compilation.
