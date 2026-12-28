# Dock

A small floating launcher for Windows 10. It sits on the left edge of the screen, holds only the apps you add, and takes its look from the KDE floating panel and WhiteSur glass. "xdock" is a working name.

## 1. Overview

| Item | Decision |
|---|---|
| Platform | Windows 10 (64-bit) |
| User | Personal use |
| Position | Left edge, vertically centered, floating |
| Taskbar | Runs alongside it; the taskbar is not changed |
| Screen space | Not reserved |

**Out of scope for version 1:** Start button, clock, system tray, Microsoft Store apps, folders, files, websites, magnification, window previews, settings window.

## 2. Features

Priority: **P0** is needed for a usable dock, **P1** completes version 1.

### F1. Dock window (P0)
- Borderless, transparent window with a translucent pill drawn inside it.
- Stays above normal windows.
- Clicking it does not take keyboard focus from the current app.
- Grows and shrinks with the number of apps and stays centered.

**Done when:** corners are smooth on any wallpaper, and clicking outside the pill reaches the window behind it.

### F2. App list and config (P0)
- Apps and settings are read from a JSON file.
- Order in the file is the order on screen.
- If the file is missing, it is created with defaults.
- If the file is invalid, the dock shows an error, keeps the last good list and does not overwrite the file.

**Done when:** editing the file and restarting the dock shows the change.

### F3. Launch (P0)
- Supports `.exe` and `.lnk`.
- A click starts the app, using the shortcut's arguments and working folder.
- A missing target shows a dimmed tile. Clicking it explains what is missing.

**Done when:** both file types launch, and a broken path does not crash the dock.

### F4. Icons and tile colors (P0)
- Each tile shows the app's own icon at high resolution.
- The tile is tinted with the icon's main color.
- The color is calculated once and cached. It is recalculated when the file changes.
- A generic icon and a neutral tile are used if extraction fails.

Color method:
1. Scale the icon down to 32×32.
2. Skip pixels that are mostly transparent, near white, near black or gray.
3. Group the rest by hue and take the largest group's average.
4. If nothing is left, use the neutral tile color.

**Done when:** the second start reads colors from the cache.

### F5. Running state (P1)
- A dot marks each app that has an open window.
- Clicking a running app brings its most recently used window forward.
- Clicking the focused app minimizes that window.
- A minimized window is restored.

**Done when:** the dot updates within 1 second of an app opening or closing.

### F6. Auto-hide (P1)
- Hides while the top window on the dock's monitor is maximized or full screen.
- Stays hidden when the mouse touches the screen edge.
- Returns when that window is restored, minimized or closed.
- The desktop itself does not count as a full-screen window.

**Done when:** maximize, full-screen video and full-screen games hide it, and windows on other monitors do not.

### F7. Editing (P1)
- Drag an `.exe` or `.lnk` onto the dock to add it.
- Drag a tile to reorder.
- Right-click a tile for **Open**, **Open file location** and **Remove**.
- Changes are saved immediately. Adding a duplicate does nothing.

**Done when:** all changes survive a restart.

### F8. Startup and monitor (P1)
- Starts at login (off by default).
- Appears on the primary monitor by default.
- Both can be changed in the config file.
- Falls back to the primary monitor if the chosen one is disconnected.
- Only one copy of the dock runs at a time.

### F9. System Tray Icon (tray-icon by tauri)
- Use icons at './assets/tray-icons'
- Menu: Exit, Settings

### F10. Settings Screen
- Make the config file configurable:
  - Monitor
  - Auto Startup toggle
  - Reveal trigger zone

## 3. Data

Config: `config.json`
Next to the app

```json
{
  "version": 1,
  "monitor": "primary",
  "startAtLogin": true,
  "apps": [
    { "name": "Firefox", "path": "C:\\Program Files\\Mozilla Firefox\\firefox.exe" },
    { "name": "Editor", "path": "C:\\Users\\me\\Desktop\\Editor.lnk" }
  ]
}
```

`monitor` is `"primary"` or a number starting at 1.

Cache: `colors.json`, keyed by file path and last-modified time. It is safe to delete.
Next to the app

## 4. Technical notes

These are starting points to confirm while building.

| Need | Approach |
|---|---|
| UI |  with the version pinned at project setup |
| Transparency | transparent window background |
| Shortcuts | `IShellLink` to resolve the target |
| Launch | `ShellExecuteW` |
Tooltips and context menus extend past the pill, so they will likely need their own small windows.

## 6. Milestones

| Step | Result | Features |
|---|---|---|
| M1 | Transparent test window with smooth pill | F1 |
| M2 | Apps from JSON, launching | F2, F3 |
| M3 | Icons and tile colors | F4 |
| M4 | Running dot, focus, minimize | F5 |
| M5 | Hiding, editing, startup | F6, F7, F8 |
| M6 | Setting screen and tray icon | F9, F10 |